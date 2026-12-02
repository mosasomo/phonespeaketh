//! The window: navigation plus the Server, Player and Settings pages.

use eframe::egui::{self, Align2, Color32, Id, Rect, Sense, Ui, UiBuilder, pos2, vec2};
use parking_lot::Mutex;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crate::audio::{self, CaptureOptions, DeviceLists, PlayShared, Source};
use crate::config::{self, BOOST_MAX_DB, BUFFER_MAX_RANGE, BUFFER_MIN_RANGE, PlayerMode, Settings};
use crate::player::{Discovery, Player, PlayerCmd, State};
use crate::proto::{BITRATES, VERSION};
use crate::server::{SILENCE_WARN_SECS, Server, ServerCmd, local_ipv4};
use crate::style::*;

const NAV_W: f32 = 196.0;
/// Stats refresh while something is streaming and the page shows it.
const STATS_REFRESH: Duration = Duration::from_millis(500);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Server,
    Player,
    Settings,
}

pub struct App {
    s: Settings,
    page: Page,
    server: Server,
    player: Player,
    discovery: Discovery,
    devices: Arc<Mutex<DeviceLists>>,
    loading_devices: Arc<AtomicBool>,
    ips: Vec<String>,
    ips_at: Instant,
    address: String,
    address_error: bool,
    name_edit: String,
    bg: Background,
    dirty_at: Option<Instant>,
    startup_error: Option<String>,
    // --screenshot
    shot: Option<PathBuf>,
    frames: u32,
    shot_done: Arc<AtomicBool>,
    shot_requested: bool,
    first_frame: bool,
    autostart: bool,
    tray: Option<crate::tray::Tray>,
    /// The window is hidden in the tray.
    hidden: bool,
    /// Quit was chosen in the tray menu: close for real.
    quitting: bool,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, s: Settings, shot: Option<PathBuf>, autostart: bool) -> Self {
        let take_tray = shot.is_none();
        install_fonts(&cc.egui_ctx);
        install_visuals(&cc.egui_ctx);
        let ctx = cc.egui_ctx.clone();
        let rp = move || ctx.request_repaint();

        let server = Server::start(
            s.device_name.clone(),
            s.server_enabled,
            s.source.clone(),
            CaptureOptions { low_latency: s.low_latency_capture, keep_alive: s.continuous_capture },
            s.instance_id,
            rp.clone(),
        );
        let shared = Arc::new(PlayShared::new(s.buffer_min_ms, s.buffer_max_ms, s.boost_db));
        let player = Player::start(s.device_name.clone(), s.output_for_mode(), s.codec(), s.bitrate, shared, rp.clone());
        let discovery = Discovery::start(rp.clone());
        let devices = Arc::new(Mutex::new(DeviceLists::default()));
        let loading = Arc::new(AtomicBool::new(false));
        let mut app = Self {
            address: s.last_address.clone(),
            name_edit: s.device_name.clone(),
            s,
            page: match std::env::args().skip_while(|a| a != "--page").nth(1).as_deref() {
                Some("player") => Page::Player,
                Some("settings") => Page::Settings,
                _ => Page::Server,
            },
            server,
            player,
            discovery,
            devices,
            loading_devices: loading,
            ips: Vec::new(),
            ips_at: Instant::now() - Duration::from_secs(60),
            address_error: false,
            bg: Background::default(),
            dirty_at: None,
            startup_error: None,
            shot,
            frames: 0,
            shot_done: Arc::new(AtomicBool::new(false)),
            shot_requested: false,
            first_frame: true,
            autostart,
            // No tray icon while taking a check's screenshot.
            tray: if take_tray { crate::tray::Tray::new(&cc.egui_ctx) } else { None },
            hidden: false,
            quitting: false,
        };
        app.refresh_devices(&cc.egui_ctx);
        app
    }

    fn refresh_devices(&mut self, ctx: &egui::Context) {
        if self.loading_devices.swap(true, Ordering::Relaxed) {
            return;
        }
        let d = self.devices.clone();
        let l = self.loading_devices.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let lists = audio::list_devices();
            *d.lock() = lists;
            l.store(false, Ordering::Relaxed);
            ctx.request_repaint();
        });
    }

    fn changed(&mut self) {
        self.dirty_at = Some(Instant::now());
    }

    fn handle_screenshot(&mut self, ctx: &egui::Context) {
        let Some(path) = self.shot.clone() else { return };
        self.frames += 1;
        if self.shot_done.load(Ordering::Relaxed) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        ctx.request_repaint();
        if self.frames >= 120 && !self.shot_requested {
            self.shot_requested = true;
            let done = self.shot_done.clone();
            let ctx2 = ctx.clone();
            ctx.request_screenshot(move |img| {
                let [w, h] = img.size;
                let mut rgba = Vec::with_capacity(w * h * 4);
                for p in &img.pixels {
                    let [r, g, b, _] = p.to_array();
                    rgba.extend_from_slice(&[r, g, b, 255]);
                }
                if let Some(dir) = path.parent() {
                    let _ = std::fs::create_dir_all(dir);
                }
                if let Some(buf) = image::RgbaImage::from_raw(w as u32, h as u32, rgba) {
                    let _ = buf.save(&path);
                }
                done.store(true, Ordering::Relaxed);
                ctx2.request_repaint();
            });
        }
    }

    // -----------------------------------------------------------------------------------------

    fn nav(&mut self, ui: &mut Ui, rect: Rect) {
        let mut child = ui.new_child(UiBuilder::new().max_rect(rect).id_salt("nav"));
        let ui = &mut child;
        ui.add_space(20.0);
        let (r, _) = ui.allocate_exact_size(vec2(rect.width(), 34.0), Sense::hover());
        let mut job = egui::text::LayoutJob::default();
        job.append(
            "PhoneSpeaketh",
            0.0,
            egui::TextFormat { font_id: font_bold(17.0), color: TEXT, extra_letter_spacing: -0.34, ..Default::default() },
        );
        let g = ui.painter().layout_job(job);
        let pos = pos2(r.left() + PAD, r.center().y - g.size().y / 2.0);
        ui.painter().galley(pos, g, TEXT);
        ui.add_space(14.0);

        let ss = self.server.status();
        let ps = self.player.status();
        let server_dot = if !ss.enabled {
            None
        } else if ss.listen_error.is_some() || ss.capture_error.is_some() {
            Some(WARN)
        } else if ss.capturing && !ss.clients.is_empty() {
            Some(OK)
        } else {
            None
        };
        let player_dot = match ps.state {
            State::Idle => None,
            State::Streaming if ps.issues.is_empty() => Some(OK),
            _ => Some(WARN),
        };
        let items = [
            (Page::Server, Icon::Server, "Server", server_dot, "Send this computer's sound to other devices"),
            (Page::Player, Icon::Player, "Player", player_dot, "Listen to another device's sound here"),
            (Page::Settings, Icon::Settings, "Settings", None, "Name, startup and capture options"),
        ];
        for (page, icon, label, dot, tip) in items {
            let right = match dot {
                Some(c) => Right::Dot(c),
                None => Right::None,
            };
            let r = Row::new(("nav", label), label).icon(icon).active(self.page == page).right(right).tip(tip).show(ui);
            if r.clicked() {
                self.page = page;
            }
        }
        // Footer.
        let fy = rect.bottom() - 26.0;
        ui.painter().text(pos2(rect.left() + PAD, fy), Align2::LEFT_CENTER, format!("v{VERSION}"), font(11.0), FAINT);
    }

    fn page_header(&mut self, ui: &mut Ui, title: &str) -> Rect {
        ui.add_space(14.0);
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::hover());
        ui.painter().text(pos2(r.left() + PAD, r.center().y), Align2::LEFT_CENTER, title, font_semi(20.0), TEXT);
        r
    }

    // -----------------------------------------------------------------------------------------

    fn server_page(&mut self, ui: &mut Ui) {
        let st = self.server.status();
        let hr = self.page_header(ui, "Server");
        let pc = pos2(hr.right() - PAD - 15.0, hr.center().y);
        let tip = if self.s.server_enabled { "Server on — click to turn off" } else { "Server off — click to turn on" };
        if round_button(ui, Id::new("srv-power"), pc, Icon::Power, self.s.server_enabled, tip).clicked() {
            self.s.server_enabled = !self.s.server_enabled;
            self.server.send(ServerCmd::SetEnabled(self.s.server_enabled));
            self.changed();
        }
        let label = if self.s.server_enabled { "On" } else { "Off" };
        ui.painter().text(pos2(pc.x - 26.0, pc.y), Align2::RIGHT_CENTER, label, font(12.0), DIM);

        if let Some(e) = &st.listen_error {
            Row::new("srv-listen-err", "Port busy").icon(Icon::Warning).info().color(WARN).right(Right::Dot(ACCENT)).tip(e).show(ui);
        }

        let enabled = self.s.server_enabled;
        ui.scope(|ui| {
            if !enabled {
                ui.set_opacity(0.35);
                ui.disable();
            }
            // SOURCE
            // Taller label row so the refresh button sits inside it, level with the label.
            let lr = section_label_h(ui, "Source", 30.0);
            let busy = self.loading_devices.load(Ordering::Relaxed);
            let center = pos2(lr.right() - PAD - 12.0, lr.center().y);
            if round_button_sized(ui, Id::new("srv-refresh"), center, 12.0, Icon::Refresh, busy, "Refresh audio devices").clicked() {
                self.refresh_devices(ui.ctx());
            }
            let devs = self.devices.lock().clone();
            let mut pick: Option<Source> = None;
            let live = |src: &Source| -> Right<'static> {
                if st.capturing && st.clients.len() > 0 && *src == self.s.source { Right::Dot(OK) } else { Right::None }
            };
            let src = Source::DefaultOutput;
            if Row::new("src-default", "System default")
                .icon(Icon::Speaker)
                .active(self.s.source == src)
                .right(live(&src))
                .tip("Stream the sound played on this computer's default speakers")
                .show(ui)
                .clicked()
            {
                pick = Some(src);
            }
            if !devs.loaded {
                Row::new("src-loading", "Loading…").info().color(DIM).show(ui);
            }
            for name in &devs.outputs {
                let src = Source::Output(name.clone());
                if Row::new(("src-out", name), name)
                    .icon(Icon::Speaker)
                    .active(self.s.source == src)
                    .right(live(&src))
                    .tip("Stream the sound played on this device")
                    .show(ui)
                    .clicked()
                {
                    pick = Some(src);
                }
            }
            for name in &devs.inputs {
                let src = Source::Input(name.clone());
                if Row::new(("src-in", name), name)
                    .icon(Icon::Mic)
                    .active(self.s.source == src)
                    .right(live(&src))
                    .tip("Stream this microphone or line input")
                    .show(ui)
                    .clicked()
                {
                    pick = Some(src);
                }
            }
            if devs.loaded && devs.outputs.is_empty() && devs.inputs.is_empty() {
                Row::new("src-none", "No audio device")
                    .icon(Icon::Warning)
                    .info()
                    .color(WARN)
                    .tip("Enable a device in the sound settings, plug something into the audio jack, or install a virtual audio device")
                    .show(ui);
            }
            if let Some(e) = &st.capture_error {
                Row::new("src-err", "Capture problem").icon(Icon::Warning).info().color(WARN).right(Right::Dot(ACCENT)).tip(e).show(ui);
            }
            if let Some(src) = pick {
                self.s.source = src.clone();
                self.server.send(ServerCmd::SetSource(src));
                self.changed();
            }

            divider(ui);
            // ADDRESS
            section_label(ui, "Address");
            if self.ips_at.elapsed() > Duration::from_secs(10) {
                self.ips = local_ipv4().into_iter().map(|(ip, _)| ip.to_string()).collect();
                self.ips_at = Instant::now();
            }
            if self.ips.is_empty() {
                Row::new("ip-none", "No IP address").icon(Icon::Link).info().color(WARN).tip("This computer isn't on a network").show(ui);
            } else {
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::hover());
                paint_icon(ui, Icon::Link, pos2(r.left() + PAD + ICON / 2.0, r.center().y), INACTIVE);
                ui.painter().text(pos2(r.left() + PAD + ICON + GAP, r.center().y), Align2::LEFT_CENTER, "IP", font(13.0), INACTIVE);
                let mut right = r.right() - PAD;
                for ip in self.ips.clone().iter().rev() {
                    let resp = chip_button(ui, Id::new(("ip", ip)), right, r.center().y, ip, false)
                        .on_hover_text("Type this address in another device's Player — click to copy");
                    if resp.clicked() {
                        ui.ctx().copy_text(ip.clone());
                    }
                    right = resp.rect.left() - 8.0;
                }
            }

            divider(ui);
            // DEVICES
            section_label(ui, "Devices");
            if st.clients.is_empty() {
                Row::new("cl-none", "None yet")
                    .icon(Icon::Monitor)
                    .info()
                    .color(DIM)
                    .right(Right::Text("Unlimited"))
                    .tip("Open PhoneSpeaketh on another computer or an Android phone and pick this one in its Player. Any number of devices can listen at once.")
                    .show(ui);
            }
            let mut kick = None;
            for c in &st.clients {
                let codec = match c.codec {
                    crate::proto::Codec::Opus => format!("{} kbps", c.bitrate / 1000),
                    crate::proto::Codec::Pcm => "lossless".into(),
                };
                let detail = format!("{} · {}", c.ip, codec);
                let icon = if c.os == "android" || c.os == "ios" { Icon::Phone } else { Icon::Monitor };
                let tip = format!(
                    "{} ({}) — connected {} — {} sent — click to disconnect",
                    c.name,
                    c.os,
                    fmt_duration(c.since.elapsed()),
                    fmt_bytes(c.bytes)
                );
                let resp = Row::new(("cl", c.id), &c.name).icon(icon).right(Right::Text(&detail)).tip(&tip).show(ui);
                if resp.clicked() {
                    kick = Some(c.id);
                }
            }
            if let Some(id) = kick {
                self.server.send(ServerCmd::Kick(id));
            }

            divider(ui);
            // STATS
            section_label(ui, "Stats");
            let cap = if st.capturing { format!("{:.0} ms", st.capture_ms) } else { "N/A".into() };
            Row::new("st-cap", "Capture latency")
                .icon(Icon::Clock)
                .info()
                .right(Right::Text(&cap))
                .tip("Time the audio engine holds sound before handing it over. Capture runs only while a device listens.")
                .show(ui);
            let send = if st.capturing { format!("{:.0} kbps", st.send_kbps) } else { "N/A".into() };
            Row::new("st-send", "Sending").icon(Icon::Wave).info().right(Right::Text(&send)).tip("Network traffic for all devices").show(ui);
            if st.capturing {
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::hover());
                let r = ui.interact(r, Id::new("st-level"), Sense::hover()).on_hover_text("Level of the captured sound").rect;
                paint_icon(ui, Icon::Buffer, pos2(r.left() + PAD + ICON / 2.0, r.center().y), INACTIVE);
                ui.painter().text(pos2(r.left() + PAD + ICON + GAP, r.center().y), Align2::LEFT_CENTER, "Level", font(13.0), INACTIVE);
                let bar = Rect::from_min_size(pos2(r.right() - PAD - 140.0, r.center().y - 1.0), vec2(140.0, 2.0));
                ui.painter().rect_filled(bar, 1.0, white(0.15));
                let lv = (20.0 * st.level.max(1e-6).log10() / 60.0 + 1.0).clamp(0.0, 1.0);
                let mut fill = bar;
                fill.set_width(bar.width() * lv);
                ui.painter().rect_filled(fill, 1.0, TEXT);
                if st.silent_secs >= SILENCE_WARN_SECS {
                    Row::new("st-silent", "No sound detected")
                        .icon(Icon::Warning)
                        .info()
                        .color(WARN)
                        .right(Right::Dot(WARN))
                        .tip("Nothing is playing on the selected device, or it is muted")
                        .show(ui);
                }
            }
            ui.add_space(24.0);
        });
    }

    // -----------------------------------------------------------------------------------------

    fn player_page(&mut self, ui: &mut Ui) {
        let ps = self.player.status();
        let hr = self.page_header(ui, "Player");
        let connected = ps.state != State::Idle;
        if connected {
            let pc = pos2(hr.right() - PAD - 15.0, hr.center().y);
            if round_button(ui, Id::new("pl-power"), pc, Icon::Power, true, "Disconnect").clicked() {
                self.player.send(PlayerCmd::Disconnect);
            }
        }

        if connected {
            section_label(ui, "Connection");
            let (color, text) = match ps.state {
                State::Streaming => (OK, "Streaming"),
                State::Connecting => (WARN, "Connecting…"),
                State::Retrying => (WARN, "Connection lost, reconnecting…"),
                State::Idle => (FAINT, ""),
            };
            let name = if ps.server_name.is_empty() { ps.address.clone() } else { ps.server_name.clone() };
            let os_icon = if ps.server_os == "android" || ps.server_os == "ios" { Icon::Phone } else { Icon::Monitor };
            let tip = format!("{} — {}{}", name, ps.address, ps.error.as_ref().map(|e| format!("\n{e}")).unwrap_or_default());
            Row::new("pl-conn", &name).icon(os_icon).active(true).info().right(Right::DotText(color, text)).tip(&tip).show(ui);
            if let Some(e) = &ps.output_error {
                Row::new("pl-out-err", "Can't play here").icon(Icon::Warning).info().color(WARN).right(Right::Dot(ACCENT)).tip(e).show(ui);
            }
            if ps.state == State::Streaming {
                let lat = format!("{:.0} ms · max {:.0} ms", ps.latency_avg_ms, ps.latency_max_ms);
                Row::new("pl-lat", "Latency")
                    .icon(Icon::Clock)
                    .info()
                    .right(Right::Text(&lat))
                    .tip("Estimated delay from the other device to your ears: network + buffer + sound card")
                    .show(ui);
                let buf = if ps.discarded > 0 {
                    format!("{:.0} ms · {} dropped", ps.buffer_ms, ps.discarded)
                } else {
                    format!("{:.0} ms", ps.buffer_ms)
                };
                Row::new("pl-buf", "Buffer")
                    .icon(Icon::Buffer)
                    .info()
                    .right(Right::Text(&buf))
                    .tip("Audio waiting to be played. Packets are dropped when it stays above the maximum")
                    .show(ui);
                let loss = format!("{:.1} % · {:.0} kbps", ps.loss_pct, ps.kbps);
                Row::new("pl-loss", "Network").icon(Icon::Wave).info().right(Right::Text(&loss)).tip("Packet loss and incoming traffic").show(ui);
                for issue in &ps.issues {
                    let tip = match issue {
                        crate::player::Issue::Underflow => "The buffer ran empty — raise Buffer below or move closer to the router",
                        crate::player::Issue::HighLatency => "Lower Buffer below, or use a wired connection",
                        _ => "Wi-Fi interference or a busy network — a wired connection helps",
                    };
                    Row::new(("pl-issue", issue.label()), issue.label())
                        .icon(Icon::Warning)
                        .info()
                        .color(WARN)
                        .right(Right::Dot(WARN))
                        .tip(tip)
                        .show(ui);
                }
            }
            divider(ui);
        }

        // SERVERS
        section_label(ui, "Servers");
        let found = self.discovery.servers();
        if found.is_empty() {
            let tip = self
                .discovery
                .error
                .lock()
                .clone()
                .map(|e| format!("Can't listen for servers: {e}"))
                .unwrap_or_else(|| "Servers on this network appear here. Or type an address below.".into());
            Row::new("pl-none", "No server found").icon(Icon::Server).info().color(DIM).tip(&tip).show(ui);
        }
        let mut connect_to = None;
        let own = self.s.instance_id;
        for f in &found {
            let ip = f.addr.ip().to_string();
            let label = if f.id == own { format!("{} (this computer)", f.name) } else { f.name.clone() };
            let current = connected && (ps.address == f.addr.to_string());
            let icon = if f.os == "android" || f.os == "ios" { Icon::Phone } else { Icon::Monitor };
            let tip = if f.id == own {
                "This computer's own server — playing it here on the same speakers echoes"
            } else {
                "Connect and play its sound here"
            };
            if Row::new(("pl-found", f.id), &label).icon(icon).active(current).right(Right::Text(&ip)).tip(tip).show(ui).clicked() {
                connect_to = Some(f.addr.to_string());
            }
        }
        // Connect by address.
        {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::hover());
            paint_icon(ui, Icon::Link, pos2(r.left() + PAD + ICON / 2.0, r.center().y), INACTIVE);
            let btn = chip_button(ui, Id::new("pl-connect"), r.right() - PAD, r.center().y, "Connect", false)
                .on_hover_text("Connect by address");
            let field = Rect::from_min_max(
                pos2(r.left() + PAD + ICON + GAP, r.center().y - 11.0),
                pos2(btn.rect.left() - 14.0, r.center().y + 11.0),
            );
            let mut fui = ui.new_child(UiBuilder::new().max_rect(field).id_salt("addr"));
            let te = egui::TextEdit::singleline(&mut self.address)
                .frame(egui::Frame::NONE)
                .hint_text(egui::RichText::new("192.168.x.x").color(FAINT))
                .text_color(TEXT)
                .font(font(13.0))
                .desired_width(field.width());
            let resp = fui.add(te).on_hover_text("IP address or hostname of the other computer");
            if resp.changed() {
                self.address_error = false;
            }
            let line_col = if self.address_error { ACCENT } else if resp.has_focus() { white(0.4) } else { white(0.15) };
            ui.painter().hline(field.x_range(), field.bottom() + 2.0, egui::Stroke::new(1.0, line_col));
            let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if btn.clicked() || enter {
                if crate::player::address_valid(&self.address) {
                    connect_to = Some(self.address.trim().to_string());
                    self.s.last_address = self.address.trim().to_string();
                    self.changed();
                } else {
                    self.address_error = true;
                }
            }
            if self.address_error {
                Row::new("pl-addr-err", "Address can't be resolved")
                    .icon(Icon::Warning)
                    .info()
                    .color(WARN)
                    .tip("This address can't be resolved by the system, is it valid?")
                    .show(ui);
            }
        }
        if let Some(a) = connect_to {
            self.player.send(PlayerCmd::Connect(a));
        }

        divider(ui);
        // MODE
        section_label(ui, "Mode");
        let mut mode = self.s.player_mode;
        if Row::new("mode-play", "Playback")
            .icon(Icon::Speaker)
            .active(mode == PlayerMode::Playback)
            .tip("Listen to the other device on this computer's speakers")
            .show(ui)
            .clicked()
        {
            mode = PlayerMode::Playback;
        }
        if Row::new("mode-mic", "Mic")
            .icon(Icon::Mic)
            .active(mode == PlayerMode::Mic)
            .tip("Use the other device as a microphone: the sound goes into a virtual audio cable that apps can record from")
            .show(ui)
            .clicked()
        {
            mode = PlayerMode::Mic;
        }
        if mode != self.s.player_mode {
            self.s.player_mode = mode;
            self.player.send(PlayerCmd::SetOutput(self.s.output_for_mode()));
            self.changed();
        }

        // OUTPUT
        section_label(ui, if mode == PlayerMode::Mic { "Virtual mic" } else { "Output" });
        let devs = self.devices.lock().clone();
        let mut out_pick: Option<Option<String>> = None;
        match mode {
            PlayerMode::Playback => {
                if Row::new("out-default", "System default")
                    .icon(Icon::Speaker)
                    .active(self.s.player_output.is_none())
                    .tip("Play on the default speakers")
                    .show(ui)
                    .clicked()
                {
                    out_pick = Some(None);
                }
                for name in &devs.outputs {
                    if Row::new(("out", name), name)
                        .icon(Icon::Speaker)
                        .active(self.s.player_output.as_deref() == Some(name))
                        .tip("Play the received sound here")
                        .show(ui)
                        .clicked()
                    {
                        out_pick = Some(Some(name.clone()));
                    }
                }
            }
            PlayerMode::Mic => {
                let cables: Vec<&String> = devs.outputs.iter().filter(|n| audio::looks_like_virtual_cable(n)).collect();
                if cables.is_empty() && devs.loaded {
                    Row::new("mic-none", "No virtual cable found")
                        .icon(Icon::Warning)
                        .info()
                        .color(WARN)
                        .tip("Install a virtual audio cable (for example VB-CABLE), then pick it here. Apps can then select the cable's recording side as their microphone.")
                        .show(ui);
                }
                for name in cables {
                    if Row::new(("mic-out", name), name)
                        .icon(Icon::Cable)
                        .active(self.s.mic_output.as_deref() == Some(name))
                        .tip("Send the received sound into this cable; pick its recording side as the mic in your apps")
                        .show(ui)
                        .clicked()
                    {
                        out_pick = Some(Some(name.clone()));
                    }
                }
            }
        }
        if let Some(o) = out_pick {
            match mode {
                PlayerMode::Playback => self.s.player_output = o,
                PlayerMode::Mic => self.s.mic_output = o,
            }
            self.player.send(PlayerCmd::SetOutput(self.s.output_for_mode()));
            self.changed();
        }

        divider(ui);
        // AUDIO
        section_label(ui, "Audio");
        let mut bmin = self.s.buffer_min_ms as f32;
        if slider_row(ui, "buf-min", Icon::Buffer, "Buffer", &mut bmin, BUFFER_MIN_RANGE.0 as f32, BUFFER_MIN_RANGE.1 as f32, 5.0, |v| format!("{v:.0} ms"),
            "Minimum audio kept in reserve before playing. 0 = play at once (lowest delay); raise it if the sound cuts out")
        {
            self.s.buffer_min_ms = bmin as u32;
            if self.s.buffer_max_ms < self.s.buffer_min_ms + 5 {
                self.s.buffer_max_ms = self.s.buffer_min_ms + 5;
            }
            self.player.shared.set_limits_ms(self.s.buffer_min_ms, self.s.buffer_max_ms);
            self.changed();
        }
        let mut bmax = self.s.buffer_max_ms as f32;
        if slider_row(ui, "buf-max", Icon::Buffer, "Max buffer", &mut bmax, BUFFER_MAX_RANGE.0 as f32, BUFFER_MAX_RANGE.1 as f32, 5.0, |v| format!("{v:.0} ms"),
            "If more audio than this piles up for over a second, the extra is dropped to catch up")
        {
            self.s.buffer_max_ms = (bmax as u32).max(self.s.buffer_min_ms + 5);
            self.player.shared.set_limits_ms(self.s.buffer_min_ms, self.s.buffer_max_ms);
            self.changed();
        }
        let mut boost = self.s.boost_db;
        if slider_row(ui, "boost", Icon::Boost, "Volume boost", &mut boost, 0.0, BOOST_MAX_DB, 1.0, |v| format!("+{v:.0} dB"),
            "Increase the volume. Can cause clipping if too high")
        {
            self.s.boost_db = boost;
            self.player.shared.set_gain_db(boost);
            self.changed();
        }
        let comp = Row::new("comp", "Compression")
            .icon(Icon::Compress)
            .right(Right::Toggle(self.s.compression))
            .tip("Opus compression: far less network traffic. Off = lossless 16-bit audio (about 1.5 Mbps)")
            .show(ui);
        if comp.clicked() {
            self.s.compression = !self.s.compression;
            self.player.send(PlayerCmd::SetCodec(self.s.codec(), self.s.bitrate));
            self.changed();
        }
        // Sub-option: bitrate, slides open only while compression is on.
        let t = ui.ctx().animate_bool_with_time(Id::new("comp-sub"), self.s.compression, 0.18);
        if t > 0.0 {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), SUB_H * t), Sense::hover());
            let mut sub = ui.new_child(UiBuilder::new().max_rect(Rect::from_min_size(r.min, vec2(r.width(), SUB_H))).id_salt("comp-sub-ui"));
            sub.set_clip_rect(r.intersect(ui.clip_rect()));
            sub.set_opacity(t);
            let cy = r.top() + SUB_H / 2.0;
            sub.painter().text(pos2(r.left() + SUB_INDENT, cy), Align2::LEFT_CENTER, "Bitrate", font(12.0), DIM);
            let mut right = r.right() - PAD;
            let mut chosen = None;
            for b in BITRATES.iter().rev() {
                let label = format!("{}", b / 1000);
                let resp = chip_button(&mut sub, Id::new(("br", *b)), right, cy, &label, self.s.bitrate == *b)
                    .on_hover_text(format!("{} kbps per device", b / 1000));
                if resp.clicked() {
                    chosen = Some(*b);
                }
                right = resp.rect.left() - 6.0;
            }
            if let Some(b) = chosen {
                self.s.bitrate = b;
                self.player.send(PlayerCmd::SetCodec(self.s.codec(), self.s.bitrate));
                self.changed();
            }
        }
        ui.add_space(24.0);
    }

    // -----------------------------------------------------------------------------------------

    fn settings_page(&mut self, ui: &mut Ui) {
        self.page_header(ui, "Settings");
        section_label(ui, "Display");
        // Device name.
        {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::hover());
            paint_icon(ui, Icon::User, pos2(r.left() + PAD + ICON / 2.0, r.center().y), INACTIVE);
            ui.painter().text(pos2(r.left() + PAD + ICON + GAP, r.center().y), Align2::LEFT_CENTER, "Name", font(13.0), INACTIVE);
            let field = Rect::from_min_max(pos2(r.right() - PAD - 220.0, r.center().y - 11.0), pos2(r.right() - PAD, r.center().y + 11.0));
            let mut fui = ui.new_child(UiBuilder::new().max_rect(field).id_salt("name"));
            let resp = fui
                .add(
                    egui::TextEdit::singleline(&mut self.name_edit)
                        .frame(egui::Frame::NONE)
                        .text_color(TEXT)
                        .font(font(13.0))
                        .align(egui::Align2::RIGHT_CENTER)
                        .char_limit(40)
                        .desired_width(field.width()),
                )
                .on_hover_text("The name displayed to other devices");
            let col = if resp.has_focus() { white(0.4) } else { white(0.15) };
            ui.painter().hline(field.x_range(), field.bottom() + 2.0, egui::Stroke::new(1.0, col));
            if resp.lost_focus() {
                let n = self.name_edit.trim().to_string();
                let n = if n.is_empty() { config::default_name() } else { n };
                self.name_edit = n.clone();
                if n != self.s.device_name {
                    self.s.device_name = n.clone();
                    self.server.send(ServerCmd::SetName(n.clone()));
                    self.player.send(PlayerCmd::SetName(n));
                    self.changed();
                }
            }
        }
        if Row::new("min-tray", "Minimize to tray")
            .icon(Icon::Minimize)
            .right(Right::Toggle(self.s.minimize_to_tray))
            .tip("Minimizing hides the window in the system tray, next to the clock. Click its icon there to bring it back")
            .show(ui)
            .clicked()
        {
            self.s.minimize_to_tray = !self.s.minimize_to_tray;
            self.changed();
        }
        if Row::new("min-close", "Minimize on close")
            .icon(Icon::Minimize)
            .right(Right::Toggle(self.s.minimize_on_close))
            .tip("The close button minimizes the window instead of quitting, so streaming continues. Quit from the tray menu")
            .show(ui)
            .clicked()
        {
            self.s.minimize_on_close = !self.s.minimize_on_close;
            self.changed();
        }

        divider(ui);
        section_label(ui, "Startup");
        if Row::new("startup", "Launch on startup")
            .icon(Icon::Rocket)
            .right(Right::Toggle(self.s.launch_on_startup))
            .tip("Launch PhoneSpeaketh when you sign in to this computer")
            .show(ui)
            .clicked()
        {
            let want = !self.s.launch_on_startup;
            match config::set_launch_on_startup(want) {
                Ok(()) => {
                    self.s.launch_on_startup = want;
                    self.startup_error = None;
                    self.changed();
                }
                Err(e) => self.startup_error = Some(e),
            }
        }
        if let Some(e) = &self.startup_error {
            Row::new("startup-err", "Couldn't change startup").icon(Icon::Warning).info().color(WARN).tip(e).show(ui);
        }
        let t = ui.ctx().animate_bool_with_time(Id::new("startup-sub"), self.s.launch_on_startup, 0.18);
        if t > 0.0 {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), SUB_H * t), Sense::hover());
            let full = Rect::from_min_size(r.min, vec2(r.width(), SUB_H));
            let mut sub = ui.new_child(UiBuilder::new().max_rect(full).id_salt("startup-sub-ui"));
            sub.set_clip_rect(r.intersect(ui.clip_rect()));
            sub.set_opacity(t);
            let resp = sub.interact(full, Id::new("start-min"), Sense::click()).on_hover_text("Only show the minimized window on computer startup");
            if resp.hovered() {
                sub.painter().rect_filled(full, 0.0, white(0.04));
            }
            let cy = full.center().y;
            let col = if resp.hovered() { TEXT } else { DIM };
            sub.painter().text(pos2(full.left() + SUB_INDENT, cy), Align2::LEFT_CENTER, "Start minimized", font(12.0), col);
            toggle_paint(&sub, Id::new("start-min"), full.right() - PAD, cy, self.s.start_minimized);
            focus_ring(&sub, &resp, full, 4.0);
            if resp.clicked() {
                self.s.start_minimized = !self.s.start_minimized;
                self.changed();
            }
        }

        divider(ui);
        section_label(ui, "Advanced");
        if Row::new("low-latency", "Low-latency capture")
            .icon(Icon::Clock)
            .right(Right::Toggle(self.s.low_latency_capture))
            .tip("Uses a short capture buffer so sound reaches other devices sooner. Turn off if you hear crackles")
            .show(ui)
            .clicked()
        {
            self.s.low_latency_capture = !self.s.low_latency_capture;
            self.server.send(ServerCmd::SetOptions { low_latency: self.s.low_latency_capture, keep_alive: self.s.continuous_capture });
            self.changed();
        }
        if Row::new("continuous", "Continuous capture")
            .icon(Icon::Wave)
            .right(Right::Toggle(self.s.continuous_capture))
            .tip("Keeps capture running during silence so the start of the next sound isn't cut off")
            .show(ui)
            .clicked()
        {
            self.s.continuous_capture = !self.s.continuous_capture;
            self.server.send(ServerCmd::SetOptions { low_latency: self.s.low_latency_capture, keep_alive: self.s.continuous_capture });
            self.changed();
        }

        divider(ui);
        section_label(ui, "About");
        Row::new("ver", "Version").icon(Icon::Info).info().right(Right::Chip(VERSION)).tip("PhoneSpeaketh — free, no account, no limits").show(ui);
        Row::new("multi", "Devices")
            .icon(Icon::Infinity)
            .info()
            .right(Right::Text("Unlimited"))
            .tip("Stream to as many devices as you like, all features included")
            .show(ui);
        ui.add_space(24.0);
    }
}

#[allow(clippy::too_many_arguments)]
fn slider_row(ui: &mut Ui, id: &str, icon: Icon, label: &str, value: &mut f32, min: f32, max: f32, step: f32, shown: impl Fn(f32) -> String, tip: &str) -> bool {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::hover());
    let hov = ui.interact(r, Id::new(("slider-row", id)), Sense::hover()).on_hover_text(tip);
    let col = if hov.hovered() { TEXT } else { INACTIVE };
    paint_icon(ui, icon, pos2(r.left() + PAD + ICON / 2.0, r.center().y), col);
    ui.painter().text(pos2(r.left() + PAD + ICON + GAP, r.center().y), Align2::LEFT_CENTER, label, font(13.0), col);
    let vr = ui.painter().text(pos2(r.right() - PAD, r.center().y), Align2::RIGHT_CENTER, shown(*value), font(12.5), DIM);
    let w = (r.width() * 0.32).clamp(110.0, 220.0);
    let sr = Rect::from_min_max(pos2(vr.left().min(r.right() - PAD - 56.0) - 12.0 - w, r.center().y - 10.0), pos2(vr.left().min(r.right() - PAD - 56.0) - 12.0, r.center().y + 10.0));
    slider(ui, Id::new(("slider", id)), sr, value, min, max, step).changed()
}

fn fmt_bytes(b: u64) -> String {
    let b = b as f64;
    if b < 1024.0 {
        format!("{b:.0} B")
    } else if b < 1024.0 * 1024.0 {
        format!("{:.1} KB", b / 1024.0)
    } else if b < 1024.0 * 1024.0 * 1024.0 {
        format!("{:.1} MB", b / 1024.0 / 1024.0)
    } else {
        format!("{:.2} GB", b / 1024.0 / 1024.0 / 1024.0)
    }
}

fn fmt_duration(d: Duration) -> String {
    let s = d.as_secs();
    if s < 60 {
        format!("{s} s")
    } else if s < 3600 {
        format!("{} min", s / 60)
    } else {
        format!("{} h {} min", s / 3600, (s % 3600) / 60)
    }
}

impl App {
    fn to_tray(&mut self, ctx: &egui::Context) {
        self.hidden = true;
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
    }

    fn from_tray(&mut self, ctx: &egui::Context) {
        self.hidden = false;
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
    }

    /// Minimize the way the settings say: to the tray, or to the taskbar.
    fn minimize(&mut self, ctx: &egui::Context) {
        if self.tray.is_some() && self.s.minimize_to_tray {
            self.to_tray(ctx);
        } else {
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
        }
    }
}

impl eframe::App for App {
    /// Runs also while the window is hidden in the tray, so tray clicks always work.
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // The minimize button sends the window to the tray, when asked for. (Checked here:
        // a minimized window draws no frames, but this still runs.)
        if self.tray.is_some() && self.s.minimize_to_tray && !self.hidden && ctx.input(|i| i.viewport().minimized == Some(true)) {
            self.to_tray(ctx);
        }
        let actions: Vec<crate::tray::TrayAction> = self.tray.as_ref().map(|t| t.rx.try_iter().collect()).unwrap_or_default();
        for a in actions {
            use crate::tray::TrayAction::*;
            match a {
                Show => self.from_tray(ctx),
                Hide => self.to_tray(ctx),
                Toggle => {
                    if self.hidden || ctx.input(|i| i.viewport().minimized == Some(true)) {
                        self.from_tray(ctx);
                    } else {
                        self.to_tray(ctx);
                    }
                }
                Quit => {
                    self.quitting = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
        }
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if self.first_frame {
            self.first_frame = false;
            if self.autostart && self.s.start_minimized && self.shot.is_none() {
                // "Only show a tray icon on computer startup" when the tray is on.
                self.minimize(&ctx);
            }
        }
        // Close -> minimize, when asked for (Quit in the tray menu still quits).
        if self.s.minimize_on_close && !self.quitting && self.shot.is_none() && ctx.input(|i| i.viewport().close_requested()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.minimize(&ctx);
        }

        let full = ui.max_rect();
        self.bg.paint(ui, full);
        let nav = Rect::from_min_max(full.min, pos2(full.left() + NAV_W, full.bottom()));
        self.nav(ui, nav);
        fade_line_v(ui, nav.right(), full.top() + 18.0, full.bottom() - 18.0);

        let content = Rect::from_min_max(pos2(nav.right() + 1.0, full.top()), full.max);
        let mut cui = ui.new_child(UiBuilder::new().max_rect(content).id_salt("content"));
        let page = self.page;
        egui::ScrollArea::vertical().id_salt(("scroll", page as u8)).auto_shrink([false, false]).show(&mut cui, |ui| {
            ui.set_width(content.width() - 8.0);
            match page {
                Page::Server => self.server_page(ui),
                Page::Player => self.player_page(ui),
                Page::Settings => self.settings_page(ui),
            }
        });

        // Live stats only while something streams on the visible page.
        let streaming = match self.page {
            Page::Server => !self.server.status().clients.is_empty(),
            Page::Player => self.player.status().state != State::Idle,
            Page::Settings => false,
        };
        if streaming {
            ctx.request_repaint_after(STATS_REFRESH);
        }
        if let Some(t) = self.dirty_at
            && t.elapsed() > Duration::from_millis(400)
        {
            config::save(&self.s);
            self.dirty_at = None;
        } else if self.dirty_at.is_some() {
            ctx.request_repaint_after(Duration::from_millis(450));
        }
        self.handle_screenshot(&ctx);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        config::save(&self.s);
        self.player.send(PlayerCmd::Disconnect);
        self.server.send(ServerCmd::SetEnabled(false));
        std::thread::sleep(Duration::from_millis(50));
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        let c = 20.0 / 255.0;
        [c, c, c, 1.0]
    }
}

#[allow(dead_code)]
fn _unused(_: Color32) {}
