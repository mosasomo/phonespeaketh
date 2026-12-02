//! Player: finds servers, connects, decodes and plays the received audio.

use crossbeam_channel::{Receiver, Sender, unbounded};
use parking_lot::Mutex;
use std::collections::VecDeque;
use std::io::BufReader;
use std::net::{Ipv4Addr, SocketAddr, TcpStream, ToSocketAddrs, UdpSocket};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::thread;
use std::time::{Duration, Instant};

use crate::audio::{self, PlayShared};
use crate::codec::Decoder;
use crate::proto::*;

/// No audio for this long means the connection is lost.
pub const STALL_SECS: f32 = 3.0;
/// Wait between reconnection attempts.
pub const RETRY_MS: u64 = 1500;
/// Loss above this share is "High packet loss"; any loss above LOSS_WARN is "Packet loss".
pub const LOSS_HIGH: f32 = 5.0;
pub const LOSS_WARN: f32 = 0.5;
/// Latency above this is "High latency".
pub const LATENCY_HIGH_MS: f32 = 150.0;
/// Missing up to this many packets in a row is concealed by the decoder.
pub const MAX_CONCEAL: u32 = 5;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum State {
    #[default]
    Idle,
    Connecting,
    Streaming,
    Retrying,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Issue {
    HighLoss,
    Loss,
    OutOfOrder,
    HighLatency,
    Underflow,
}

impl Issue {
    pub fn label(self) -> &'static str {
        match self {
            Issue::HighLoss => "High packet loss",
            Issue::Loss => "Packet loss",
            Issue::OutOfOrder => "Out of order packets",
            Issue::HighLatency => "High latency",
            Issue::Underflow => "Missed audio (underflow)",
        }
    }
}

#[derive(Clone, Default)]
pub struct PlayerStatus {
    pub state: State,
    pub address: String,
    pub server_name: String,
    pub server_os: String,
    pub error: Option<String>,
    pub output_device: String,
    pub output_error: Option<String>,
    pub rtt_avg_ms: f32,
    pub rtt_max_ms: f32,
    pub buffer_ms: f32,
    pub latency_avg_ms: f32,
    pub latency_max_ms: f32,
    pub loss_pct: f32,
    pub out_of_order: u64,
    pub underflows: u64,
    pub discarded: u64,
    pub kbps: f32,
    pub issues: Vec<Issue>,
}

pub enum PlayerCmd {
    Connect(String),
    Disconnect,
    SetOutput(Option<String>),
    SetCodec(Codec, i32),
    SetName(String),
}

pub struct Player {
    tx: Sender<PlayerCmd>,
    status: Arc<Mutex<PlayerStatus>>,
    pub shared: Arc<PlayShared>,
}

struct Cfg {
    name: String,
    output: Option<String>,
    codec: Codec,
    bitrate: i32,
}

impl Player {
    pub fn start(
        name: String,
        output: Option<String>,
        codec: Codec,
        bitrate: i32,
        shared: Arc<PlayShared>,
        repaint: impl Fn() + Send + Sync + 'static,
    ) -> Self {
        let (tx, rx) = unbounded();
        let status = Arc::new(Mutex::new(PlayerStatus::default()));
        let st = status.clone();
        let sh = shared.clone();
        let cfg = Cfg { name, output, codec, bitrate };
        thread::Builder::new()
            .name("player".into())
            .spawn(move || player_loop(rx, st, sh, cfg, Box::new(repaint)))
            .ok();
        Self { tx, status, shared }
    }

    pub fn send(&self, c: PlayerCmd) {
        let _ = self.tx.send(c);
    }

    pub fn status(&self) -> PlayerStatus {
        self.status.lock().clone()
    }
}

fn resolve(addr: &str) -> Option<SocketAddr> {
    let a = addr.trim();
    if a.is_empty() {
        return None;
    }
    if let Ok(sa) = a.parse::<SocketAddr>() {
        return Some(sa);
    }
    (a, SERVER_PORT)
        .to_socket_addrs()
        .ok()?
        .find(|s| s.is_ipv4())
        .or_else(|| (a, SERVER_PORT).to_socket_addrs().ok()?.next())
}

/// Whether the address can be resolved by the system (for the address field).
pub fn address_valid(addr: &str) -> bool {
    resolve(addr).is_some()
}

type Repaint = Box<dyn Fn() + Send + Sync>;

fn player_loop(rx: Receiver<PlayerCmd>, status: Arc<Mutex<PlayerStatus>>, shared: Arc<PlayShared>, mut cfg: Cfg, repaint: Repaint) {
    let mut target: Option<String> = None;
    loop {
        let Some(addr) = target.clone() else {
            // Idle: wait for a command.
            match rx.recv() {
                Ok(PlayerCmd::Connect(a)) => target = Some(a),
                Ok(PlayerCmd::SetOutput(o)) => cfg.output = o,
                Ok(PlayerCmd::SetCodec(c, b)) => {
                    cfg.codec = c;
                    cfg.bitrate = b;
                }
                Ok(PlayerCmd::SetName(n)) => cfg.name = n,
                Ok(PlayerCmd::Disconnect) => {}
                Err(_) => return,
            }
            continue;
        };
        let first = {
            let mut st = status.lock();
            let first = st.address != addr || st.state == State::Idle;
            *st = PlayerStatus {
                state: if first { State::Connecting } else { State::Retrying },
                address: addr.clone(),
                server_name: if first { String::new() } else { st.server_name.clone() },
                ..Default::default()
            };
            first
        };
        let _ = first;
        repaint();
        let outcome = session(&addr, &rx, &status, &shared, &mut cfg, &repaint);
        match outcome {
            End::UserStop => {
                target = None;
                *status.lock() = PlayerStatus::default();
                repaint();
            }
            End::Switch(a) => target = Some(a),
            End::Lost(err) => {
                {
                    let mut st = status.lock();
                    st.state = State::Retrying;
                    st.error = err;
                }
                repaint();
                // Wait before retrying, but stay responsive to commands.
                let until = Instant::now() + Duration::from_millis(RETRY_MS);
                while let Some(left) = until.checked_duration_since(Instant::now()) {
                    match rx.recv_timeout(left) {
                        Ok(PlayerCmd::Disconnect) => {
                            target = None;
                            *status.lock() = PlayerStatus::default();
                            repaint();
                            break;
                        }
                        Ok(PlayerCmd::Connect(a)) => {
                            target = Some(a);
                            break;
                        }
                        Ok(PlayerCmd::SetOutput(o)) => cfg.output = o,
                        Ok(PlayerCmd::SetCodec(c, b)) => {
                            cfg.codec = c;
                            cfg.bitrate = b;
                        }
                        Ok(PlayerCmd::SetName(n)) => cfg.name = n,
                        Err(crossbeam_channel::RecvTimeoutError::Timeout) => break,
                        Err(_) => return,
                    }
                }
            }
        }
    }
}

enum End {
    UserStop,
    Switch(String),
    Lost(Option<String>),
}

struct Output {
    _pb: audio::Playback,
    prod: rtrb::Producer<f32>,
    capacity: usize,
    queue: audio::JitterQueue,
    shared: Arc<PlayShared>,
}

fn open_output(cfg: &Cfg, shared: &Arc<PlayShared>, status: &Mutex<PlayerStatus>) -> Option<Output> {
    // Room for 2 s of audio; the queue rules keep it between the minimum and maximum.
    let capacity = SAMPLE_RATE as usize * CHANNELS * 2;
    let (prod, cons) = rtrb::RingBuffer::<f32>::new(capacity);
    shared.paused.store(false, Ordering::Relaxed);
    match audio::start_playback(cfg.output.as_deref(), cons, shared.clone()) {
        Ok(pb) => {
            let mut st = status.lock();
            st.output_device = pb.device.clone();
            st.output_error = None;
            Some(Output { _pb: pb, prod, capacity, queue: audio::JitterQueue::default(), shared: shared.clone() })
        }
        Err(e) => {
            status.lock().output_error = Some(format!("Failed to play on the specified audio device: {e}"));
            None
        }
    }
}

/// Queues decoded audio packet by packet, each packet admitted or dropped by the
/// jitter queue rules (audio::JitterQueue).
fn push(out: &mut Option<Output>, samples: &[f32]) {
    for packet in samples.chunks(audio::PACKET_FRAMES * CHANNELS) {
        push_packet(out, packet);
    }
}

fn push_packet(out: &mut Option<Output>, samples: &[f32]) {
    let Some(o) = out else { return };
    let queued = (o.capacity - o.prod.slots()) / (audio::PACKET_FRAMES * CHANNELS);
    if !o.queue.admit(&o.shared, queued).accept {
        return;
    }
    let now = queued + 1;
    o.shared.queue_packets.store(now as u32, Ordering::Relaxed);
    o.shared.max_queue_packets.fetch_max(now as u32, Ordering::Relaxed);
    if o.prod.slots() >= samples.len()
        && let Ok(mut c) = o.prod.write_chunk_uninit(samples.len())
    {
        let (a, b) = c.as_mut_slices();
        for (d, s) in a.iter_mut().zip(samples) {
            d.write(*s);
        }
        for (d, s) in b.iter_mut().zip(&samples[a.len()..]) {
            d.write(*s);
        }
        // SAFETY: every slot of the chunk was written.
        unsafe { c.commit_all() };
    }
}

fn session(
    addr: &str,
    rx: &Receiver<PlayerCmd>,
    status: &Arc<Mutex<PlayerStatus>>,
    shared: &Arc<PlayShared>,
    cfg: &mut Cfg,
    repaint: &Repaint,
) -> End {
    let Some(sa) = resolve(addr) else {
        return End::Lost(Some("This address can't be resolved by the system".into()));
    };
    let tcp = match TcpStream::connect_timeout(&sa, Duration::from_secs(3)) {
        Ok(t) => t,
        Err(e) => return End::Lost(Some(format!("Can't reach {sa}: {e}"))),
    };
    let _ = tcp.set_nodelay(true);
    let udp = match UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)) {
        Ok(u) => u,
        Err(e) => return End::Lost(Some(e.to_string())),
    };
    let _ = udp.set_read_timeout(Some(Duration::from_millis(100)));
    {
        let s2 = socket2::SockRef::from(&udp);
        let _ = s2.set_recv_buffer_size(1 << 20);
    }
    let udp_port = udp.local_addr().map(|a| a.port()).unwrap_or(0);
    let mut writer = match tcp.try_clone() {
        Ok(w) => w,
        Err(e) => return End::Lost(Some(e.to_string())),
    };
    let hello = Ctrl::Hello {
        name: cfg.name.clone(),
        os: os_name().into(),
        version: VERSION.into(),
        udp_port,
        codec: cfg.codec,
        bitrate: cfg.bitrate,
    };
    if write_msg(&mut writer, &hello).is_err() {
        return End::Lost(Some("Connection refused".into()));
    }
    let _ = tcp.set_read_timeout(Some(Duration::from_secs(3)));
    let mut reader = BufReader::new(tcp);
    let (server_name, server_os) = match read_msg(&mut reader) {
        Ok(Ctrl::Welcome { name, os, .. }) => (name, os),
        _ => return End::Lost(Some("The server didn't answer".into())),
    };
    let _ = reader.get_ref().set_read_timeout(None);

    // Control reader: pongs give the round-trip time; EOF means the server went away.
    let rtts: Arc<Mutex<VecDeque<f32>>> = Arc::new(Mutex::new(VecDeque::new()));
    let closed = Arc::new(std::sync::atomic::AtomicBool::new(false));
    {
        let rtts = rtts.clone();
        let closed = closed.clone();
        thread::Builder::new()
            .name("player-ctrl".into())
            .spawn(move || {
                loop {
                    match read_msg(&mut reader) {
                        Ok(Ctrl::Pong { t }) => {
                            let rtt = now_ms().saturating_sub(t) as f32;
                            let mut q = rtts.lock();
                            q.push_back(rtt);
                            if q.len() > 30 {
                                q.pop_front();
                            }
                        }
                        Ok(_) => {}
                        Err(_) => break,
                    }
                }
                closed.store(true, Ordering::Relaxed);
            })
            .ok();
    }

    {
        let mut st = status.lock();
        st.server_name = server_name;
        st.server_os = server_os;
        st.error = None;
        st.state = State::Connecting;
    }
    repaint();

    let mut out = open_output(cfg, shared, status);
    let mut dec = Decoder::new();
    let mut buf = vec![0u8; 4096];
    let mut pcm = vec![0f32; OPUS_FRAME * CHANNELS * 12];
    let mut expected: Option<u32> = None;
    let mut last_packet = Instant::now();
    let mut last_ping = Instant::now() - Duration::from_secs(5);
    let mut last_stats = Instant::now();
    // Rolling counters over a stats window.
    let (mut got, mut lost, mut ooo_total, mut bytes) = (0u64, 0u64, 0u64, 0u64);
    let mut win_got = 0u64;
    let mut win_lost = 0u64;
    let mut win_start = Instant::now();
    let mut underflow_seen = shared.underflows.load(Ordering::Relaxed);
    let mut underflow_at: Option<Instant> = None;
    let mut ooo_at: Option<Instant> = None;
    let mut streaming = false;

    let end = loop {
        // Commands.
        while let Ok(c) = rx.try_recv() {
            match c {
                PlayerCmd::Disconnect => {
                    let _ = write_msg(&mut writer, &Ctrl::Bye);
                    let _ = writer.shutdown(std::net::Shutdown::Both);
                    return End::UserStop;
                }
                PlayerCmd::Connect(a) => {
                    let _ = write_msg(&mut writer, &Ctrl::Bye);
                    let _ = writer.shutdown(std::net::Shutdown::Both);
                    return End::Switch(a);
                }
                PlayerCmd::SetOutput(o) => {
                    cfg.output = o;
                    drop(out.take());
                    out = open_output(cfg, shared, status);
                    repaint();
                }
                PlayerCmd::SetCodec(c, b) => {
                    cfg.codec = c;
                    cfg.bitrate = b;
                    let _ = write_msg(&mut writer, &Ctrl::Config { codec: c, bitrate: b });
                    expected = None;
                }
                PlayerCmd::SetName(n) => cfg.name = n,
            }
        }
        if out.is_none() || shared.failed.load(Ordering::Relaxed) {
            // Device lost or not opened yet: try again once a second.
            if last_stats.elapsed() >= Duration::from_secs(1) {
                drop(out.take());
                out = open_output(cfg, shared, status);
            }
        }

        match udp.recv_from(&mut buf) {
            Ok((n, from)) if from.ip() == sa.ip() || sa.ip().is_loopback() => {
                if let Some(h) = read_audio_header(&buf[..n]) {
                    last_packet = Instant::now();
                    bytes += n as u64;
                    if !streaming {
                        streaming = true;
                        status.lock().state = State::Streaming;
                        repaint();
                    }
                    let payload = &buf[AUDIO_HEADER..n];
                    let mut accept = true;
                    let mut missing = 0u32;
                    if let Some(e) = expected {
                        let d = h.seq.wrapping_sub(e) as i32;
                        if d < 0 {
                            // Late packet: its moment has passed.
                            ooo_total += 1;
                            ooo_at = Some(Instant::now());
                            accept = false;
                        } else {
                            missing = d as u32;
                        }
                    }
                    if accept {
                        if missing > 0 && missing < 1000 {
                            lost += missing as u64;
                            win_lost += missing as u64;
                        }
                        got += 1;
                        win_got += 1;
                        expected = Some(h.seq.wrapping_add(1));
                        match h.codec {
                            Codec::Opus => {
                                if let Some(d) = dec.as_mut() {
                                    for _ in 0..missing.min(MAX_CONCEAL) {
                                        if let Some(f) = d.conceal(&mut pcm) {
                                            push(&mut out, &pcm[..f * CHANNELS]);
                                        }
                                    }
                                    if let Some(f) = d.decode(payload, &mut pcm) {
                                        push(&mut out, &pcm[..f * CHANNELS]);
                                    }
                                }
                            }
                            Codec::Pcm => {
                                let count = (payload.len() / 2).min(pcm.len());
                                for (i, s) in payload.chunks_exact(2).take(count).enumerate() {
                                    pcm[i] = i16::from_le_bytes([s[0], s[1]]) as f32 / 32768.0;
                                }
                                push(&mut out, &pcm[..count]);
                            }
                        }
                    }
                }
            }
            Ok(_) => {}
            Err(_) => {}
        }

        if closed.load(Ordering::Relaxed) {
            break End::Lost(Some("Connection lost".into()));
        }
        if last_packet.elapsed().as_secs_f32() > STALL_SECS {
            break End::Lost(Some("No audio received".into()));
        }
        if last_ping.elapsed() >= Duration::from_secs(1) {
            last_ping = Instant::now();
            if write_msg(&mut writer, &Ctrl::Ping { t: now_ms() }).is_err() {
                break End::Lost(Some("Connection lost".into()));
            }
        }
        if last_stats.elapsed() >= Duration::from_millis(500) {
            let dt = last_stats.elapsed().as_secs_f32();
            last_stats = Instant::now();
            let u = shared.underflows.load(Ordering::Relaxed);
            if u != underflow_seen {
                underflow_seen = u;
                underflow_at = Some(Instant::now());
            }
            let (rtt_avg, rtt_max) = {
                let q = rtts.lock();
                if q.is_empty() {
                    (0.0, 0.0)
                } else {
                    (q.iter().sum::<f32>() / q.len() as f32, q.iter().cloned().fold(0.0, f32::max))
                }
            };
            // Queue size in 5 ms packets.
            let queued = out.as_ref().map(|o| (o.capacity - o.prod.slots()) as f32 / CHANNELS as f32).unwrap_or(0.0);
            let buffer_ms = queued * 1000.0 / SAMPLE_RATE as f32;
            let out_rate = shared.out_rate.load(Ordering::Relaxed).max(1);
            let period_ms = shared.period_frames.load(Ordering::Relaxed) as f32 * 1000.0 / out_rate as f32;
            // Estimated end-to-end: half the round trip + jitter buffer + output period + one frame.
            let base = buffer_ms + period_ms + (PACKET_FRAMES as f32 * 1000.0 / SAMPLE_RATE as f32);
            let loss_pct = if win_got + win_lost > 0 { win_lost as f32 * 100.0 / (win_got + win_lost) as f32 } else { 0.0 };
            if win_start.elapsed() > Duration::from_secs(5) {
                win_got /= 2;
                win_lost /= 2;
                win_start = Instant::now();
            }
            let mut st = status.lock();
            st.rtt_avg_ms = rtt_avg;
            st.rtt_max_ms = rtt_max;
            st.buffer_ms = buffer_ms;
            st.latency_avg_ms = rtt_avg / 2.0 + base;
            st.latency_max_ms = rtt_max / 2.0 + base;
            st.loss_pct = loss_pct;
            st.out_of_order = ooo_total;
            st.underflows = u;
            st.discarded = shared.discarded.load(Ordering::Relaxed);
            st.kbps = bytes as f32 * 8.0 / 1000.0 / dt.max(0.001);
            bytes = 0;
            let recent = |t: Option<Instant>| t.is_some_and(|t| t.elapsed() < Duration::from_secs(5));
            let mut issues = Vec::new();
            if loss_pct >= LOSS_HIGH {
                issues.push(Issue::HighLoss);
            } else if loss_pct >= LOSS_WARN {
                issues.push(Issue::Loss);
            }
            if recent(ooo_at) {
                issues.push(Issue::OutOfOrder);
            }
            if st.latency_avg_ms > LATENCY_HIGH_MS {
                issues.push(Issue::HighLatency);
            }
            if recent(underflow_at) {
                issues.push(Issue::Underflow);
            }
            st.issues = issues;
            let _ = (got, lost);
            drop(st);
            repaint();
        }
    };
    let _ = writer.shutdown(std::net::Shutdown::Both);
    end
}

// ---------------------------------------------------------------------------------------------
// Discovery
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct Found {
    pub id: u64,
    pub name: String,
    pub os: String,
    pub addr: SocketAddr,
    pub seen: Instant,
}

/// Servers seen within this many seconds are listed.
pub const FOUND_TTL_SECS: f32 = 4.0;

pub struct Discovery {
    found: Arc<Mutex<Vec<Found>>>,
    pub error: Arc<Mutex<Option<String>>>,
}

impl Discovery {
    pub fn start(repaint: impl Fn() + Send + Sync + 'static) -> Self {
        let found = Arc::new(Mutex::new(Vec::new()));
        let error = Arc::new(Mutex::new(None));
        let f = found.clone();
        let e = error.clone();
        thread::Builder::new()
            .name("discovery".into())
            .spawn(move || discovery_loop(f, e, Box::new(repaint)))
            .ok();
        Self { found, error }
    }

    pub fn servers(&self) -> Vec<Found> {
        let mut v: Vec<Found> = self
            .found
            .lock()
            .iter()
            .filter(|f| f.seen.elapsed().as_secs_f32() < FOUND_TTL_SECS)
            .cloned()
            .collect();
        v.sort_by(|a, b| a.name.cmp(&b.name).then(a.addr.cmp(&b.addr)));
        v
    }
}

fn discovery_socket() -> std::io::Result<UdpSocket> {
    use socket2::{Domain, Protocol, Socket, Type};
    let s = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
    s.set_reuse_address(true)?;
    s.set_broadcast(true)?;
    s.bind(&SocketAddr::from((Ipv4Addr::UNSPECIFIED, DISCOVERY_PORT)).into())?;
    let u: UdpSocket = s.into();
    u.set_read_timeout(Some(Duration::from_millis(1000)))?;
    Ok(u)
}

fn discovery_loop(found: Arc<Mutex<Vec<Found>>>, error: Arc<Mutex<Option<String>>>, repaint: Repaint) {
    let sock = loop {
        match discovery_socket() {
            Ok(s) => break s,
            Err(e) => {
                *error.lock() = Some(e.to_string());
                thread::sleep(Duration::from_secs(5));
            }
        }
    };
    *error.lock() = None;
    let mut buf = [0u8; 2048];
    let mut last_count = 0usize;
    loop {
        if let Ok((n, from)) = sock.recv_from(&mut buf)
            && n > DISCOVERY_MAGIC.len()
            && &buf[..DISCOVERY_MAGIC.len()] == DISCOVERY_MAGIC
            && let Ok(a) = serde_json::from_slice::<Announce>(&buf[DISCOVERY_MAGIC.len()..n])
        {
            let addr = SocketAddr::new(from.ip(), a.port);
            let mut f = found.lock();
            let is_new = match f.iter_mut().find(|x| x.id == a.id) {
                Some(x) => {
                    let changed = x.name != a.name || x.addr != addr;
                    x.name = a.name;
                    x.os = a.os;
                    x.addr = addr;
                    x.seen = Instant::now();
                    changed
                }
                None => {
                    f.push(Found { id: a.id, name: a.name, os: a.os, addr, seen: Instant::now() });
                    true
                }
            };
            drop(f);
            if is_new {
                repaint();
            }
        }
        let mut f = found.lock();
        f.retain(|x| x.seen.elapsed().as_secs_f32() < FOUND_TTL_SECS * 4.0);
        let live = f.iter().filter(|x| x.seen.elapsed().as_secs_f32() < FOUND_TTL_SECS).count();
        drop(f);
        if live != last_count {
            last_count = live;
            repaint();
        }
    }
}
