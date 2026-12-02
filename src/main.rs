#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![allow(deprecated)]
//! PhoneSpeaketh: send this computer's sound to other computers on the network, or play theirs here.

mod app;
mod audio;
mod codec;
mod config;
mod player;
mod proto;
mod server;
mod style;
mod tray;

use eframe::egui;
use std::path::PathBuf;

/// The PhoneSpeaketh logo, built into the program.
pub const LOGO_PNG: &[u8] = include_bytes!("../assets/logo.png");

/// Decodes the logo at a given square size (RGBA).
pub fn logo_rgba(size: u32) -> Option<Vec<u8>> {
    let img = image::load_from_memory(LOGO_PNG).ok()?.to_rgba8();
    let px = image::imageops::resize(&img, size, size, image::imageops::FilterType::Lanczos3).into_raw();
    Some(px)
}



fn icon() -> egui::IconData {
    let n = 256;
    let rgba = logo_rgba(n).unwrap_or_else(|| vec![0; (n * n * 4) as usize]);
    egui::IconData { rgba, width: n, height: n }
}

/// Streams this computer's sound to itself for a few seconds and prints what arrived.
fn selftest(s: &config::Settings) {
    use std::sync::Arc;
    use std::time::Duration;
    let server = server::Server::start(
        "selftest".into(),
        true,
        audio::Source::DefaultOutput,
        audio::CaptureOptions { low_latency: s.low_latency_capture, keep_alive: true },
        1,
        || {},
    );
    std::thread::sleep(Duration::from_millis(600));
    let shared = Arc::new(audio::PlayShared::new(s.buffer_min_ms, s.buffer_max_ms, 0.0));
    let codec = if std::env::args().any(|a| a == "--pcm") { proto::Codec::Pcm } else { proto::Codec::Opus };
    let player = player::Player::start("probe".into(), None, codec, proto::DEFAULT_BITRATE, shared, || {});
    player.send(player::PlayerCmd::Connect(format!("127.0.0.1:{}", proto::SERVER_PORT)));
    for i in 0..8 {
        std::thread::sleep(Duration::from_millis(1000));
        let ss = server.status();
        let ps = player.status();
        println!(
            "t={}s server: listening={} capturing={} clients={} capture={:.1}ms rate={} send={:.0}kbps err={:?} | player: {:?} buffer={:.0}ms latency={:.0}/{:.0}ms loss={:.1}% kbps={:.0} underflows={} issues={:?} out={} err={:?}",
            i + 1,
            ss.listening,
            ss.capturing,
            ss.clients.len(),
            ss.capture_ms,
            ss.capture_rate,
            ss.send_kbps,
            ss.capture_error.or(ss.listen_error),
            ps.state,
            ps.buffer_ms,
            ps.latency_avg_ms,
            ps.latency_max_ms,
            ps.loss_pct,
            ps.kbps,
            ps.underflows,
            ps.issues,
            ps.output_device,
            ps.error.or(ps.output_error),
        );
    }
    player.send(player::PlayerCmd::Disconnect);
    std::thread::sleep(Duration::from_millis(300));
}

fn main() -> eframe::Result {
    let args: Vec<String> = std::env::args().collect();
    let shot = args
        .iter()
        .position(|a| a == "--screenshot")
        .and_then(|i| args.get(i + 1))
        .map(PathBuf::from);
    let autostart = args.iter().any(|a| a == "--autostart");
    let settings = config::load();
    if args.iter().any(|a| a == "--selftest") {
        selftest(&settings);
        return Ok(());
    }

    let mut vp = egui::ViewportBuilder::default()
        .with_title("PhoneSpeaketh")
        .with_inner_size([880.0, 640.0])
        .with_min_inner_size([620.0, 440.0])
        .with_icon(icon());
    if shot.is_some() {
        // A check must never steal focus or cover what the person is doing.
        vp = vp.with_active(false);
        #[cfg(windows)]
        {
            vp = vp.with_window_level(egui::WindowLevel::AlwaysOnBottom);
        }
    }
    let options = eframe::NativeOptions { viewport: vp, ..Default::default() };
    eframe::run_native(
        "PhoneSpeaketh",
        options,
        Box::new(move |cc| Ok(Box::new(app::App::new(cc, settings, shot, autostart)))),
    )
}
