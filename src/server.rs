//! Server: captures audio and streams it to every connected player. No device limit.

use crossbeam_channel::{Receiver, Sender, unbounded};
use parking_lot::Mutex;
use std::collections::HashMap;
use std::io::BufReader;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use crate::audio::{self, CaptureMeters, CaptureOptions, Resampler, Source};
use crate::codec::Encoder;
use crate::proto::*;

/// Below this peak level the input counts as silent.
pub const SILENCE_PEAK: f32 = 1.0e-4;
/// Silence that lasts this long shows "No sound".
pub const SILENCE_WARN_SECS: f32 = 3.0;

#[derive(Clone, Debug)]
pub struct ClientView {
    pub id: u64,
    pub name: String,
    pub os: String,
    pub ip: IpAddr,
    pub codec: Codec,
    pub bitrate: i32,
    pub since: Instant,
    pub bytes: u64,
}

#[derive(Clone, Default)]
pub struct ServerStatus {
    pub enabled: bool,
    pub listening: bool,
    pub listen_error: Option<String>,
    pub capturing: bool,
    pub capture_device: String,
    pub capture_rate: u32,
    pub capture_ms: f32,
    pub level: f32,
    pub silent_secs: f32,
    pub capture_error: Option<String>,
    pub clients: Vec<ClientView>,
    pub send_kbps: f32,
}

pub enum ServerCmd {
    SetEnabled(bool),
    SetSource(Source),
    SetOptions { low_latency: bool, keep_alive: bool },
    SetName(String),
    Kick(u64),
    /// A player joined or left: re-check whether capture should run.
    Wake,
}

struct Client {
    view: ClientView,
    target: SocketAddr,
    stream: TcpStream,
}

struct Shared {
    clients: Mutex<Vec<Client>>,
    name: Mutex<String>,
    enabled: AtomicBool,
    next_id: AtomicU64,
    instance_id: u64,
    status: Mutex<ServerStatus>,
    repaint: Box<dyn Fn() + Send + Sync>,
    wake: Sender<ServerCmd>,
    listen_thread: Mutex<Option<thread::Thread>>,
}

pub struct Server {
    tx: Sender<ServerCmd>,
    shared: Arc<Shared>,
}

impl Server {
    pub fn start(
        name: String,
        enabled: bool,
        source: Source,
        opts: CaptureOptions,
        instance_id: u64,
        repaint: impl Fn() + Send + Sync + 'static,
    ) -> Self {
        let (tx, rx) = unbounded();
        let shared = Arc::new(Shared {
            clients: Mutex::new(Vec::new()),
            name: Mutex::new(name),
            enabled: AtomicBool::new(enabled),
            next_id: AtomicU64::new(1),
            instance_id,
            status: Mutex::new(ServerStatus { enabled, ..Default::default() }),
            repaint: Box::new(repaint),
            wake: tx.clone(),
            listen_thread: Mutex::new(None),
        });
        {
            let s = shared.clone();
            thread::Builder::new().name("listen".into()).spawn(move || listen_loop(s)).ok();
        }
        {
            let s = shared.clone();
            thread::Builder::new().name("announce".into()).spawn(move || announce_loop(s)).ok();
        }
        {
            let s = shared.clone();
            thread::Builder::new()
                .name("stream".into())
                .spawn(move || engine_loop(s, rx, source, opts))
                .ok();
        }
        Self { tx, shared }
    }

    pub fn send(&self, c: ServerCmd) {
        let _ = self.tx.send(c);
    }

    pub fn status(&self) -> ServerStatus {
        self.shared.status.lock().clone()
    }
}

// ---------------------------------------------------------------------------------------------

fn listen_loop(s: Arc<Shared>) {
    *s.listen_thread.lock() = Some(thread::current());
    let mut listener: Option<TcpListener> = None;
    loop {
        if !s.enabled.load(Ordering::Relaxed) {
            if listener.take().is_some() {
                s.status.lock().listening = false;
                (s.repaint)();
            }
            // Sleep until the server is turned back on (no polling).
            thread::park();
            continue;
        }
        if listener.is_none() {
            match TcpListener::bind((Ipv4Addr::UNSPECIFIED, SERVER_PORT)) {
                Ok(l) => {
                    listener = Some(l);
                    let mut st = s.status.lock();
                    st.listening = true;
                    st.listen_error = None;
                }
                Err(e) => {
                    let mut st = s.status.lock();
                    st.listening = false;
                    st.listen_error = Some(format!("Port {SERVER_PORT} unavailable: {e}"));
                    drop(st);
                    (s.repaint)();
                    thread::park_timeout(Duration::from_secs(3));
                    continue;
                }
            }
            (s.repaint)();
        }
        // Blocking accept: this thread uses no CPU until someone connects.
        match listener.as_ref().unwrap().accept() {
            Ok((stream, peer)) => {
                if !s.enabled.load(Ordering::Relaxed) {
                    continue; // woken up to stop listening
                }
                let s2 = s.clone();
                thread::Builder::new()
                    .name("client".into())
                    .spawn(move || client_loop(s2, stream, peer))
                    .ok();
            }
            Err(_) => thread::sleep(Duration::from_millis(250)),
        }
    }
}

/// Wakes the listener thread so it notices the server was turned on or off.
fn nudge_listener(s: &Shared) {
    if let Some(t) = s.listen_thread.lock().as_ref() {
        t.unpark();
    }
    if !s.enabled.load(Ordering::Relaxed) {
        let _ = TcpStream::connect_timeout(&SocketAddr::from((Ipv4Addr::LOCALHOST, SERVER_PORT)), Duration::from_millis(200));
    }
}

fn client_loop(s: Arc<Shared>, stream: TcpStream, peer: SocketAddr) {
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_nodelay(true);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let Ok(read_half) = stream.try_clone() else { return };
    let mut reader = BufReader::new(read_half);
    let mut writer = stream;
    let Ok(Ctrl::Hello { name, os, udp_port, codec, bitrate, .. }) = read_msg(&mut reader) else {
        return;
    };
    let welcome = Ctrl::Welcome {
        name: s.name.lock().clone(),
        os: os_name().into(),
        rate: SAMPLE_RATE,
        channels: CHANNELS as u8,
    };
    if write_msg(&mut writer, &welcome).is_err() {
        return;
    }
    // Pings arrive every second; 10 s of nothing means the player is gone.
    let _ = writer.set_read_timeout(Some(Duration::from_secs(10)));
    let id = s.next_id.fetch_add(1, Ordering::Relaxed);
    let Ok(kick_handle) = writer.try_clone() else { return };
    s.clients.lock().push(Client {
        view: ClientView {
            id,
            name: if name.trim().is_empty() { "Unknown device".into() } else { name },
            os,
            ip: peer.ip(),
            codec,
            bitrate: bitrate.clamp(16_000, 512_000),
            since: Instant::now(),
            bytes: 0,
        },
        target: SocketAddr::new(peer.ip(), udp_port),
        stream: kick_handle,
    });
    let _ = s.wake.send(ServerCmd::Wake);
    (s.repaint)();
    loop {
        match read_msg(&mut reader) {
            Ok(Ctrl::Ping { t }) => {
                if write_msg(&mut writer, &Ctrl::Pong { t }).is_err() {
                    break;
                }
            }
            Ok(Ctrl::Config { codec, bitrate }) => {
                if let Some(c) = s.clients.lock().iter_mut().find(|c| c.view.id == id) {
                    c.view.codec = codec;
                    c.view.bitrate = bitrate.clamp(16_000, 512_000);
                }
            }
            Ok(Ctrl::Bye) | Err(_) => break,
            Ok(_) => {}
        }
    }
    s.clients.lock().retain(|c| c.view.id != id);
    let _ = s.wake.send(ServerCmd::Wake);
    (s.repaint)();
}

fn announce_loop(s: Arc<Shared>) {
    let sock = match UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)) {
        Ok(x) => x,
        Err(_) => return,
    };
    let _ = sock.set_broadcast(true);
    loop {
        if s.enabled.load(Ordering::Relaxed) && s.status.lock().listening {
            let ann = Announce {
                id: s.instance_id,
                name: s.name.lock().clone(),
                os: os_name().into(),
                port: SERVER_PORT,
            };
            let mut pkt = DISCOVERY_MAGIC.to_vec();
            pkt.extend_from_slice(&serde_json::to_vec(&ann).unwrap_or_default());
            let mut targets = vec![Ipv4Addr::BROADCAST];
            for (_, b) in local_ipv4() {
                if !targets.contains(&b) {
                    targets.push(b);
                }
            }
            for t in targets {
                let _ = sock.send_to(&pkt, (t, DISCOVERY_PORT));
            }
        }
        thread::sleep(Duration::from_millis(1000));
    }
}

/// Local IPv4 addresses with their broadcast address.
pub fn local_ipv4() -> Vec<(Ipv4Addr, Ipv4Addr)> {
    let mut v = Vec::new();
    if let Ok(list) = if_addrs::get_if_addrs() {
        for i in list {
            if i.is_loopback() {
                continue;
            }
            if let if_addrs::IfAddr::V4(a) = i.addr {
                if a.ip.is_link_local() {
                    continue;
                }
                let b = a.broadcast.unwrap_or_else(|| {
                    let ip = u32::from(a.ip);
                    let m = u32::from(a.netmask);
                    Ipv4Addr::from(ip | !m)
                });
                v.push((a.ip, b));
            }
        }
    }
    v
}

// ---------------------------------------------------------------------------------------------

struct Running {
    cap: audio::Capture,
    cons: rtrb::Consumer<f32>,
    meters: Arc<CaptureMeters>,
}

fn engine_loop(s: Arc<Shared>, rx: Receiver<ServerCmd>, mut source: Source, mut opts: CaptureOptions) {
    let sock = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok();
    let mut running: Option<Running> = None;
    let mut retry_at = Instant::now();
    let mut capture_error: Option<String> = None;
    let mut rs = Resampler::default();
    let mut staged: Vec<f32> = Vec::with_capacity(OPUS_FRAME * CHANNELS * 4);
    let mut encoders: HashMap<i32, Encoder> = HashMap::new();
    let mut seq_opus: u32 = 0;
    let mut seq_pcm: u32 = 0;
    let mut pkt = vec![0u8; 4000];
    let mut last_status = Instant::now();
    let mut silent_since: Option<Instant> = None;
    let mut sent_bytes: u64 = 0;
    let mut sent_window = Instant::now();
    let mut kbps = 0f32;
    let me = thread::current();

    loop {
        // Commands. While not capturing, block here instead of polling.
        let mut cmds: Vec<ServerCmd> = Vec::new();
        if running.is_none() {
            let wait = if capture_error.is_some() || !s.clients.lock().is_empty() {
                retry_at.saturating_duration_since(Instant::now()).max(Duration::from_millis(50))
            } else {
                Duration::from_secs(1)
            };
            match rx.recv_timeout(wait) {
                Ok(c) => cmds.push(c),
                Err(crossbeam_channel::RecvTimeoutError::Timeout) => {}
                Err(_) => return,
            }
        }
        cmds.extend(rx.try_iter());
        let force_status = !cmds.is_empty();
        for c in cmds {
            match c {
                ServerCmd::Wake => {}
                ServerCmd::SetEnabled(on) => {
                    s.enabled.store(on, Ordering::Relaxed);
                    nudge_listener(&s);
                    if !on {
                        for c in s.clients.lock().drain(..) {
                            let _ = c.stream.shutdown(std::net::Shutdown::Both);
                        }
                    }
                }
                ServerCmd::SetSource(src) => {
                    if src != source {
                        source = src;
                        running = None;
                        capture_error = None;
                        retry_at = Instant::now();
                    }
                }
                ServerCmd::SetOptions { low_latency, keep_alive } => {
                    if low_latency != opts.low_latency || keep_alive != opts.keep_alive {
                        opts = CaptureOptions { low_latency, keep_alive };
                        running = None;
                        retry_at = Instant::now();
                    }
                }
                ServerCmd::SetName(n) => *s.name.lock() = n,
                ServerCmd::Kick(id) => {
                    if let Some(c) = s.clients.lock().iter().find(|c| c.view.id == id) {
                        let _ = c.stream.shutdown(std::net::Shutdown::Both);
                    }
                }
            }
        }

        let want = s.enabled.load(Ordering::Relaxed) && !s.clients.lock().is_empty();
        // Capture only while someone listens: no CPU used when idle.
        if !want && running.is_some() {
            running = None;
        }
        if let Some(r) = &running
            && r.meters.failed.load(Ordering::Relaxed)
        {
            running = None;
            capture_error = Some("Audio device modified, streaming should resume automatically".into());
            retry_at = Instant::now() + Duration::from_secs(1);
        }
        if want && running.is_none() && Instant::now() >= retry_at {
            let (prod, cons) = rtrb::RingBuffer::<f32>::new(SAMPLE_RATE as usize * CHANNELS);
            let meters = Arc::new(CaptureMeters::default());
            match audio::start_capture(&source, &opts, prod, meters.clone(), me.clone()) {
                Ok(cap) => {
                    capture_error = None;
                    rs = Resampler::default();
                    staged.clear();
                    silent_since = None;
                    running = Some(Running { cap, cons, meters });
                }
                Err(e) => {
                    capture_error = Some(e);
                    retry_at = Instant::now() + Duration::from_secs(3);
                }
            }
            (s.repaint)();
        }

        if let Some(r) = running.as_mut() {
            thread::park_timeout(Duration::from_millis(20));
            // Pull captured audio, convert to 48 kHz.
            let step = r.cap.rate as f64 / SAMPLE_RATE as f64;
            if r.cap.rate == SAMPLE_RATE {
                let n = r.cons.slots() & !1;
                if n > 0
                    && let Ok(chunk) = r.cons.read_chunk(n)
                {
                    let (a, b) = chunk.as_slices();
                    staged.extend_from_slice(a);
                    staged.extend_from_slice(b);
                    chunk.commit_all();
                }
            } else {
                let cons = &mut r.cons;
                while cons.slots() >= 4 {
                    match rs.next_frame(step, || {
                        if cons.slots() < 2 {
                            return None;
                        }
                        Some([cons.pop().ok()?, cons.pop().ok()?])
                    }) {
                        Some([l, rr]) => {
                            staged.push(l);
                            staged.push(rr);
                        }
                        None => break,
                    }
                }
            }
            // Send whole frames.
            let frame_len = OPUS_FRAME * CHANNELS;
            let mut off = 0;
            while staged.len() - off >= frame_len {
                let frame = &staged[off..off + frame_len];
                off += frame_len;
                sent_bytes += send_frame(&s, sock.as_ref(), frame, &mut encoders, &mut seq_opus, &mut seq_pcm, &mut pkt);
            }
            staged.drain(..off);

            let peak = f32::from_bits(r.meters.peak.load(Ordering::Relaxed));
            if peak < SILENCE_PEAK {
                silent_since.get_or_insert_with(Instant::now);
            } else {
                silent_since = None;
            }
        }

        if force_status || last_status.elapsed() >= Duration::from_millis(250) {
            last_status = Instant::now();
            let dt = sent_window.elapsed().as_secs_f32();
            if dt >= 1.0 {
                kbps = sent_bytes as f32 * 8.0 / 1000.0 / dt;
                sent_bytes = 0;
                sent_window = Instant::now();
            }
            let clients: Vec<ClientView> = s.clients.lock().iter().map(|c| c.view.clone()).collect();
            // Drop encoders nobody uses any more.
            encoders.retain(|b, _| clients.iter().any(|c| c.codec == Codec::Opus && c.bitrate == *b));
            let mut st = s.status.lock();
            st.enabled = s.enabled.load(Ordering::Relaxed);
            st.capturing = running.is_some();
            st.capture_error = capture_error.clone();
            st.clients = clients;
            st.send_kbps = if running.is_some() { kbps } else { 0.0 };
            if let Some(r) = &running {
                st.capture_device = r.cap.device.clone();
                st.capture_rate = r.cap.rate;
                let p = r.meters.period_frames.load(Ordering::Relaxed) as f32;
                st.capture_ms = if r.cap.rate > 0 { p * 1000.0 / r.cap.rate as f32 } else { 0.0 };
                st.level = f32::from_bits(r.meters.peak.load(Ordering::Relaxed));
                st.silent_secs = silent_since.map(|t| t.elapsed().as_secs_f32()).unwrap_or(0.0);
            } else {
                st.capture_ms = 0.0;
                st.level = 0.0;
                st.silent_secs = 0.0;
            }
        }
    }
}

/// Encodes one 10 ms frame once per (codec, bitrate) in use and sends it to every player.
fn send_frame(
    s: &Shared,
    sock: Option<&UdpSocket>,
    frame: &[f32],
    encoders: &mut HashMap<i32, Encoder>,
    seq_opus: &mut u32,
    seq_pcm: &mut u32,
    pkt: &mut [u8],
) -> u64 {
    let Some(sock) = sock else { return 0 };
    let mut clients = s.clients.lock();
    let mut total = 0u64;
    // Opus: group by bitrate so each distinct stream is encoded once.
    let mut rates: Vec<i32> = clients.iter().filter(|c| c.view.codec == Codec::Opus).map(|c| c.view.bitrate).collect();
    rates.sort_unstable();
    rates.dedup();
    if !rates.is_empty() {
        *seq_opus = seq_opus.wrapping_add(1);
    }
    for b in rates {
        let enc = match encoders.entry(b) {
            std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
            std::collections::hash_map::Entry::Vacant(v) => match Encoder::new(b) {
                Some(e) => v.insert(e),
                None => continue,
            },
        };
        let Some(n) = enc.encode(frame, &mut pkt[AUDIO_HEADER..]) else { continue };
        write_audio_header(pkt, Codec::Opus, *seq_opus, OPUS_FRAME as u16);
        let data = &pkt[..AUDIO_HEADER + n];
        for c in clients.iter_mut().filter(|c| c.view.codec == Codec::Opus && c.view.bitrate == b) {
            if sock.send_to(data, c.target).is_ok() {
                c.view.bytes += data.len() as u64;
                total += data.len() as u64;
            }
        }
    }
    // Uncompressed: two 5 ms packets of 16-bit samples.
    if clients.iter().any(|c| c.view.codec == Codec::Pcm) {
        for half in frame.chunks_exact(PCM_FRAME * CHANNELS) {
            *seq_pcm = seq_pcm.wrapping_add(1);
            write_audio_header(pkt, Codec::Pcm, *seq_pcm, PCM_FRAME as u16);
            for (i, v) in half.iter().enumerate() {
                let x = (v.clamp(-1.0, 1.0) * 32767.0) as i16;
                pkt[AUDIO_HEADER + i * 2..AUDIO_HEADER + i * 2 + 2].copy_from_slice(&x.to_le_bytes());
            }
            let data = &pkt[..AUDIO_HEADER + half.len() * 2];
            for c in clients.iter_mut().filter(|c| c.view.codec == Codec::Pcm) {
                if sock.send_to(data, c.target).is_ok() {
                    c.view.bytes += data.len() as u64;
                    total += data.len() as u64;
                }
            }
        }
    }
    total
}
