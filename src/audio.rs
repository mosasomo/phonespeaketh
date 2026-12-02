//! Audio devices: listing, capture (system sound through WASAPI loopback, or a mic) and playback.

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SampleFormat, SizedSample, StreamConfig};
use rtrb::{Consumer, Producer};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::thread::Thread;

use crate::proto::SAMPLE_RATE;

/// What the server streams.
#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug, Default)]
pub enum Source {
    /// The sound of the default speakers (loopback).
    #[default]
    DefaultOutput,
    /// The sound of one playback device (loopback).
    Output(String),
    /// A microphone or line input.
    Input(String),
}

#[derive(Clone, Default)]
pub struct DeviceLists {
    pub outputs: Vec<String>,
    pub inputs: Vec<String>,
    pub loaded: bool,
}

fn dev_name(d: &cpal::Device) -> String {
    d.description()
        .map(|x| x.name().to_string())
        .unwrap_or_else(|_| "Unknown device".into())
}

pub fn list_devices() -> DeviceLists {
    let host = cpal::default_host();
    let outputs = host
        .output_devices()
        .map(|it| it.map(|d| dev_name(&d)).collect())
        .unwrap_or_default();
    let inputs = host
        .input_devices()
        .map(|it| it.map(|d| dev_name(&d)).collect())
        .unwrap_or_default();
    DeviceLists { outputs, inputs, loaded: true }
}

fn find_output(name: Option<&str>) -> Option<cpal::Device> {
    let host = cpal::default_host();
    if let Some(name) = name
        && let Ok(mut it) = host.output_devices()
        && let Some(d) = it.find(|d| dev_name(d) == name)
    {
        return Some(d);
    }
    host.default_output_device()
}

fn find_input(name: &str) -> Option<cpal::Device> {
    let host = cpal::default_host();
    host.input_devices().ok()?.find(|d| dev_name(d) == name)
}

/// A virtual cable that apps can use as a microphone ("Mic" mode of the player).
pub fn looks_like_virtual_cable(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    n.contains("cable") || n.contains("virtual") || n.contains("vb-audio") || n.contains("voicemeeter")
}

// ---------------------------------------------------------------------------------------------
// Capture
// ---------------------------------------------------------------------------------------------

/// Counters the capture callback updates without locking.
#[derive(Default)]
pub struct CaptureMeters {
    /// Peak level of the latest callback, as f32 bits.
    pub peak: AtomicU32,
    /// Frames delivered per callback (the capture period).
    pub period_frames: AtomicU32,
    pub dropped: AtomicU64,
    pub failed: AtomicBool,
}

pub struct Capture {
    _stream: cpal::Stream,
    _keep_alive: Option<cpal::Stream>,
    pub rate: u32,
    pub device: String,
}

/// Short capture buffer used in low-latency mode: 256 frames (about 5 ms at 48 kHz).
pub const CAPTURE_BUFFER_FRAMES: u32 = 256;

pub struct CaptureOptions {
    /// Low-latency capture: use a short 256-frame capture buffer so audio arrives sooner;
    /// off = the audio engine's default buffer (the safe fallback the setting's text suggests).
    pub low_latency: bool,
    /// "Continuous capture": play silence on the captured device so loopback never pauses.
    pub keep_alive: bool,
}

pub fn start_capture(
    source: &Source,
    opts: &CaptureOptions,
    prod: Producer<f32>,
    meters: Arc<CaptureMeters>,
    waker: Thread,
) -> Result<Capture, String> {
    let (device, loopback) = match source {
        Source::DefaultOutput => (find_output(None), true),
        Source::Output(n) => (find_output(Some(n)), true),
        Source::Input(n) => (find_input(n), false),
    };
    let device = device.ok_or("Audio device not found")?;
    let supported = if loopback {
        device.default_output_config()
    } else {
        device.default_input_config()
    }
    .map_err(|e| e.to_string())?;
    let rate = supported.sample_rate();
    let mut config: StreamConfig = supported.config();
    if opts.low_latency {
        config.buffer_size = cpal::BufferSize::Fixed(CAPTURE_BUFFER_FRAMES);
    }
    let fmt = supported.sample_format();
    let stream = match fmt {
        SampleFormat::F32 => build_capture::<f32>(&device, config, prod, meters.clone(), waker),
        SampleFormat::I16 => build_capture::<i16>(&device, config, prod, meters.clone(), waker),
        SampleFormat::I32 => build_capture::<i32>(&device, config, prod, meters.clone(), waker),
        SampleFormat::F64 => build_capture::<f64>(&device, config, prod, meters.clone(), waker),
        SampleFormat::U8 => build_capture::<u8>(&device, config, prod, meters.clone(), waker),
        other => return Err(format!("Unsupported sample format {other:?}")),
    }
    .or_else(|e| {
        if opts.low_latency {
            Err(format!("{e} (try turning Low-latency capture off)"))
        } else {
            Err(e)
        }
    })?;
    stream.play().map_err(|e| e.to_string())?;

    let keep_alive = if loopback && opts.keep_alive {
        start_silence(&device).ok()
    } else {
        None
    };
    Ok(Capture { _stream: stream, _keep_alive: keep_alive, rate, device: dev_name(&device) })
}

fn build_capture<T>(
    device: &cpal::Device,
    config: StreamConfig,
    mut prod: Producer<f32>,
    meters: Arc<CaptureMeters>,
    waker: Thread,
) -> Result<cpal::Stream, String>
where
    T: SizedSample + Send + 'static,
    f32: FromSample<T>,
{
    let ch = config.channels.max(1) as usize;
    let err_meters = meters.clone();
    device
        .build_input_stream::<T, _, _>(
            config,
            move |data: &[T], _| {
                let frames = data.len() / ch;
                meters.period_frames.store(frames as u32, Ordering::Relaxed);
                let mut peak = 0f32;
                let free = prod.slots() / 2;
                let take = frames.min(free);
                if take < frames {
                    meters.dropped.fetch_add((frames - take) as u64, Ordering::Relaxed);
                }
                if let Ok(mut chunk) = prod.write_chunk_uninit(take * 2) {
                    let (a, b) = chunk.as_mut_slices();
                    let mut i = 0usize;
                    let mut put = |v: f32, i: &mut usize| {
                        if *i < a.len() {
                            a[*i].write(v);
                        } else {
                            b[*i - a.len()].write(v);
                        }
                        *i += 1;
                    };
                    for f in data.chunks_exact(ch).take(take) {
                        let l: f32 = f[0].to_sample();
                        let r: f32 = if ch > 1 { f[1].to_sample() } else { l };
                        peak = peak.max(l.abs()).max(r.abs());
                        put(l, &mut i);
                        put(r, &mut i);
                    }
                    // SAFETY: exactly `take * 2` values were written above.
                    unsafe { chunk.commit_all() };
                }
                meters.peak.store(peak.to_bits(), Ordering::Relaxed);
                waker.unpark();
            },
            move |e| {
                if !matches!(e.kind(), cpal::ErrorKind::Xrun) {
                    err_meters.failed.store(true, Ordering::Relaxed);
                }
            },
            None,
        )
        .map_err(|e| e.to_string())
}

fn start_silence(device: &cpal::Device) -> Result<cpal::Stream, String> {
    let sup = device.default_output_config().map_err(|e| e.to_string())?;
    if sup.sample_format() != SampleFormat::F32 {
        return Err("silence needs f32".into());
    }
    let s = device
        .build_output_stream::<f32, _, _>(
            sup.config(),
            |out: &mut [f32], _| out.fill(0.0),
            |_| {},
            None,
        )
        .map_err(|e| e.to_string())?;
    s.play().map_err(|e| e.to_string())?;
    Ok(s)
}

// ---------------------------------------------------------------------------------------------
// Resampling (linear; cheap and good enough for 44.1 <-> 48 kHz and drift correction)
// ---------------------------------------------------------------------------------------------

/// Streaming stereo linear-interpolation resampler with an adjustable ratio.
pub struct Resampler {
    prev: [f32; 2],
    next: [f32; 2],
    frac: f64,
    primed: bool,
}

impl Default for Resampler {
    fn default() -> Self {
        Self { prev: [0.0; 2], next: [0.0; 2], frac: 1.0, primed: false }
    }
}

impl Resampler {
    /// Produces one output frame. `step` = input frames consumed per output frame.
    /// `pull` returns the next input frame or None when the input ran dry.
    #[inline]
    pub fn next_frame(&mut self, step: f64, mut pull: impl FnMut() -> Option<[f32; 2]>) -> Option<[f32; 2]> {
        if !self.primed {
            self.next = pull()?;
            self.prev = self.next;
            self.frac = 0.0;
            self.primed = true;
        }
        while self.frac >= 1.0 {
            let n = pull()?;
            self.prev = self.next;
            self.next = n;
            self.frac -= 1.0;
        }
        let t = self.frac as f32;
        self.frac += step;
        Some([
            self.prev[0] + (self.next[0] - self.prev[0]) * t,
            self.prev[1] + (self.next[1] - self.prev[1]) * t,
        ])
    }
}

// ---------------------------------------------------------------------------------------------
// Playback: packet queue (jitter buffer)
// ---------------------------------------------------------------------------------------------

/// Audio is queued in 5 ms packets: 960 bytes of 16-bit stereo = 240 frames.
pub const PACKET_FRAMES: usize = crate::proto::PACKET_FRAMES;
/// How long the queue is watched after it first goes over the maximum.
pub const HIGH_WATCH_MS: f64 = 1000.0;

/// Settings and counters shared between the player thread, the output callback and the UI.
pub struct PlayShared {
    /// Queue limits in ms (minimum, maximum), default 0 / 100.
    pub min_ms: AtomicU32,
    pub max_ms: AtomicU32,
    /// Output gain (volume boost), f32 bits.
    pub gain: AtomicU32,
    /// Output held back while the queue refills ("buffering").
    pub paused: AtomicBool,
    /// Packets queued after the last enqueue, the most seen, and packets thrown away.
    pub queue_packets: AtomicU32,
    pub max_queue_packets: AtomicU32,
    pub discarded: AtomicU64,
    pub underflows: AtomicU64,
    pub out_rate: AtomicU32,
    pub period_frames: AtomicU32,
    pub failed: AtomicBool,
}

impl PlayShared {
    pub fn new(min_ms: u32, max_ms: u32, gain_db: f32) -> Self {
        let s = Self {
            min_ms: AtomicU32::new(min_ms),
            max_ms: AtomicU32::new(max_ms),
            gain: AtomicU32::new(1f32.to_bits()),
            paused: AtomicBool::new(false),
            queue_packets: AtomicU32::new(0),
            max_queue_packets: AtomicU32::new(0),
            discarded: AtomicU64::new(0),
            underflows: AtomicU64::new(0),
            out_rate: AtomicU32::new(SAMPLE_RATE),
            period_frames: AtomicU32::new(0),
            failed: AtomicBool::new(false),
        };
        s.set_gain_db(gain_db);
        s
    }
    pub fn set_limits_ms(&self, min_ms: u32, max_ms: u32) {
        self.min_ms.store(min_ms, Ordering::Relaxed);
        self.max_ms.store(max_ms, Ordering::Relaxed);
    }
    pub fn set_gain_db(&self, db: f32) {
        self.gain.store(10f32.powf(db / 20.0).to_bits(), Ordering::Relaxed);
    }
    /// Queue limits in packets: min = min_ms worth of packets, max = at least one (PhDx / Gni).
    pub fn limits_packets(&self) -> (usize, usize) {
        let per = |ms: u32| (ms as usize * SAMPLE_RATE as usize / 1000) / PACKET_FRAMES;
        let min = per(self.min_ms.load(Ordering::Relaxed));
        let max = per(self.max_ms.load(Ordering::Relaxed)).max(1);
        (min, max)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum QState {
    Normal,
    Low,
    Buffering,
    High,
    Dropping,
}

/// What to do with an arriving packet.
pub struct Admit {
    pub accept: bool,
}

/// Queue rules, run for each arriving packet with the number already queued.
pub struct JitterQueue {
    state: QState,
    low_since: std::time::Instant,
    high_since: std::time::Instant,
    went_high_again: bool,
}

impl Default for JitterQueue {
    fn default() -> Self {
        let now = std::time::Instant::now();
        Self { state: QState::Normal, low_since: now, high_since: now, went_high_again: false }
    }
}

impl JitterQueue {
    pub fn admit(&mut self, shared: &PlayShared, queued: usize) -> Admit {
        let (min, max) = shared.limits_packets();
        // Grace before a short queue turns into a rebuffer: the minimum, in ms (ZF0 passes Gk.a).
        let grace_ms = shared.min_ms.load(Ordering::Relaxed) as f64;
        let ms_since = |t: std::time::Instant| t.elapsed().as_secs_f64() * 1000.0;
        let pause = |on: bool| shared.paused.store(on, Ordering::Relaxed);
        let accept = Admit { accept: true };
        let discard = || {
            shared.discarded.fetch_add(1, Ordering::Relaxed);
            Admit { accept: false }
        };
        match self.state {
            QState::Normal => {
                if queued == 0 {
                    if min > 0 {
                        self.state = QState::Buffering;
                        pause(true);
                    }
                } else if queued < min {
                    self.low_since = std::time::Instant::now();
                    self.state = QState::Low;
                } else if queued > max {
                    self.high_since = std::time::Instant::now();
                    self.went_high_again = false;
                    self.state = QState::High;
                }
                accept
            }
            QState::Low => {
                if queued < min {
                    if ms_since(self.low_since) >= grace_ms {
                        self.state = QState::Buffering;
                        pause(true);
                    }
                } else {
                    self.state = QState::Normal;
                }
                accept
            }
            QState::Buffering => {
                if queued >= min {
                    self.state = QState::Normal;
                    pause(false);
                }
                accept
            }
            QState::High => {
                if ms_since(self.high_since) < HIGH_WATCH_MS {
                    if queued > max {
                        self.went_high_again = true;
                    }
                    accept
                } else if self.went_high_again {
                    self.state = QState::Dropping;
                    discard()
                } else {
                    self.state = QState::Normal;
                    accept
                }
            }
            QState::Dropping => {
                if queued > min {
                    discard()
                } else {
                    self.state = QState::Normal;
                    accept
                }
            }
        }
    }
}

pub struct Playback {
    _stream: cpal::Stream,
    pub device: String,
}

pub fn start_playback(
    name: Option<&str>,
    cons: Consumer<f32>,
    shared: Arc<PlayShared>,
) -> Result<Playback, String> {
    let device = find_output(name).ok_or("Specified audio device not found")?;
    let sup = device.default_output_config().map_err(|e| e.to_string())?;
    let config = sup.config();
    shared.out_rate.store(config.sample_rate, Ordering::Relaxed);
    shared.failed.store(false, Ordering::Relaxed);
    let stream = match sup.sample_format() {
        SampleFormat::F32 => build_playback::<f32>(&device, config, cons, shared),
        SampleFormat::I16 => build_playback::<i16>(&device, config, cons, shared),
        SampleFormat::I32 => build_playback::<i32>(&device, config, cons, shared),
        SampleFormat::F64 => build_playback::<f64>(&device, config, cons, shared),
        SampleFormat::U8 => build_playback::<u8>(&device, config, cons, shared),
        other => return Err(format!("Unsupported sample format {other:?}")),
    }?;
    stream.play().map_err(|e| e.to_string())?;
    Ok(Playback { _stream: stream, device: dev_name(&device) })
}

fn build_playback<T>(
    device: &cpal::Device,
    config: StreamConfig,
    mut cons: Consumer<f32>,
    shared: Arc<PlayShared>,
) -> Result<cpal::Stream, String>
where
    T: SizedSample + FromSample<f32> + Send + 'static,
{
    let ch = config.channels.max(1) as usize;
    // The output device keeps its own rate and the stream is converted at a fixed ratio (no speed tricks: the queue rules handle drift).
    let step = SAMPLE_RATE as f64 / config.sample_rate as f64;
    let mut rs = Resampler::default();
    let mut starved = false;
    let err_shared = shared.clone();
    device
        .build_output_stream::<T, _, _>(
            config,
            move |out: &mut [T], _| {
                shared.period_frames.store((out.len() / ch) as u32, Ordering::Relaxed);
                let gain = f32::from_bits(shared.gain.load(Ordering::Relaxed));
                let silence = T::from_sample(0.0f32);
                if shared.paused.load(Ordering::Relaxed) {
                    // Buffering: play silence until the queue reaches its minimum.
                    out.fill(silence);
                    return;
                }
                for f in out.chunks_exact_mut(ch) {
                    let v = rs.next_frame(step, || {
                        let l = cons.pop().ok()?;
                        let r = cons.pop().unwrap_or(l);
                        Some([l, r])
                    });
                    match v {
                        Some([l, r]) => {
                            starved = false;
                            let l = (l * gain).clamp(-1.0, 1.0);
                            let r = (r * gain).clamp(-1.0, 1.0);
                            match ch {
                                1 => f[0] = T::from_sample((l + r) * 0.5),
                                _ => {
                                    f[0] = T::from_sample(l);
                                    f[1] = T::from_sample(r);
                                    for s in &mut f[2..] {
                                        *s = silence;
                                    }
                                }
                            }
                        }
                        None => {
                            // Nothing queued: play zeros.
                            if !starved {
                                starved = true;
                                shared.underflows.fetch_add(1, Ordering::Relaxed);
                            }
                            f.fill(silence);
                        }
                    }
                }
            },
            move |e| {
                if !matches!(e.kind(), cpal::ErrorKind::Xrun) {
                    err_shared.failed.store(true, Ordering::Relaxed);
                }
            },
            None,
        )
        .map_err(|e| e.to_string())
}
