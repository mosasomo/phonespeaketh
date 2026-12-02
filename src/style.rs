//! Dark glass look: gradient panel, faded dividers, thin line icons, one red accent.

use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Mesh, Pos2, Rect,
    Response, Sense, Shape, Stroke, StrokeKind, Ui, Vec2, pos2, text::LayoutJob, vec2,
};
use std::sync::Arc;

pub const TEXT: Color32 = Color32::from_rgb(0xf2, 0xf2, 0xf2);
pub const INACTIVE: Color32 = Color32::from_rgb(0xcf, 0xcf, 0xcf);
pub const DIM: Color32 = Color32::from_rgb(0x9a, 0x9a, 0x9a);
pub const FAINT: Color32 = Color32::from_rgb(0x5c, 0x5c, 0x5c);
pub const ACCENT: Color32 = Color32::from_rgb(0xe5, 0x32, 0x2d);
pub const OK: Color32 = Color32::from_rgb(0x3c, 0xcf, 0x6e);
pub const WARN: Color32 = Color32::from_rgb(0xf0, 0xa6, 0x40);

pub const ROW_H: f32 = 44.0;
pub const PAD: f32 = 18.0;
pub const ICON: f32 = 18.0;
pub const GAP: f32 = 14.0;
pub const SUB_INDENT: f32 = 50.0;
pub const SUB_H: f32 = 34.0;

pub fn white(a: f32) -> Color32 {
    Color32::from_white_alpha((a * 255.0).round() as u8)
}

pub fn semi() -> FontFamily {
    FontFamily::Name("semi".into())
}
pub fn bold() -> FontFamily {
    FontFamily::Name("bold".into())
}
pub fn font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}
pub fn font_semi(size: f32) -> FontId {
    FontId::new(size, semi())
}
pub fn font_bold(size: f32) -> FontId {
    FontId::new(size, bold())
}

/// Poppins if installed, else Segoe UI, else egui's built-in font.
pub fn install_fonts(ctx: &egui::Context) {
    let mut defs = FontDefinitions::default();
    let windir = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into());
    let local = std::env::var("LOCALAPPDATA").unwrap_or_default();
    let try_load = |names: &[&str]| -> Option<Vec<u8>> {
        for n in names {
            for dir in [format!(r"{windir}\Fonts"), format!(r"{local}\Microsoft\Windows\Fonts")] {
                if let Ok(b) = std::fs::read(format!(r"{dir}\{n}")) {
                    return Some(b);
                }
            }
        }
        None
    };
    let regular = try_load(&["Poppins-Regular.ttf", "segoeui.ttf"]);
    let semibold = try_load(&["Poppins-SemiBold.ttf", "seguisb.ttf"]).or_else(|| regular.clone());
    let boldf = try_load(&["Poppins-Bold.ttf", "segoeuib.ttf"]).or_else(|| semibold.clone());
    let base = defs.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let mut add = |key: &str, data: Option<Vec<u8>>, family: FontFamily| {
        let mut list = Vec::new();
        if let Some(d) = data {
            defs.font_data.insert(key.into(), Arc::new(FontData::from_owned(d)));
            list.push(key.to_string());
        }
        list.extend(base.iter().cloned());
        defs.families.insert(family, list);
    };
    add("ui-regular", regular, FontFamily::Proportional);
    add("ui-semi", semibold, semi());
    add("ui-bold", boldf, bold());
    ctx.set_fonts(defs);
}

pub fn install_visuals(ctx: &egui::Context) {
    let mut v = egui::Visuals::dark();
    v.override_text_color = None;
    v.panel_fill = Color32::TRANSPARENT;
    v.window_fill = Color32::from_rgb(0x1e, 0x1e, 0x1e);
    v.window_stroke = Stroke::new(1.0, white(0.12));
    v.window_corner_radius = CornerRadius::same(8);
    v.menu_corner_radius = CornerRadius::same(8);
    v.extreme_bg_color = Color32::TRANSPARENT;
    v.selection.bg_fill = Color32::from_rgba_unmultiplied(0xe5, 0x32, 0x2d, 90);
    v.selection.stroke = Stroke::new(1.0, TEXT);
    v.text_cursor.stroke = Stroke::new(1.5, TEXT);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, INACTIVE);
    v.widgets.inactive.fg_stroke = Stroke::new(1.0, INACTIVE);
    v.widgets.hovered.fg_stroke = Stroke::new(1.0, TEXT);
    v.widgets.active.fg_stroke = Stroke::new(1.0, TEXT);
    for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
        w.bg_fill = white(0.05);
        w.weak_bg_fill = white(0.05);
        w.bg_stroke = Stroke::new(1.0, white(0.2));
        w.corner_radius = CornerRadius::same(6);
    }
    v.popup_shadow = egui::Shadow { offset: [0, 4], blur: 12, spread: 0, color: Color32::from_black_alpha(120) };
    ctx.set_visuals(v);
    ctx.global_style_mut(|s| {
        s.spacing.item_spacing = vec2(0.0, 0.0);
        s.spacing.scroll = egui::style::ScrollStyle::thin();
        s.spacing.tooltip_width = 280.0;
        s.interaction.tooltip_delay = 0.35;
        s.text_styles.insert(egui::TextStyle::Body, font(13.0));
        s.text_styles.insert(egui::TextStyle::Button, font(13.0));
        s.text_styles.insert(egui::TextStyle::Small, font(11.5));
    });
}

// ---------------------------------------------------------------------------------------------
// Background
// ---------------------------------------------------------------------------------------------

/// The panel gradient, cached as a mesh and rebuilt only when the window size changes.
#[derive(Default)]
pub struct Background {
    size: Vec2,
    mesh: Option<Arc<Mesh>>,
}

fn base_grey(p: Pos2, w: f32, h: f32) -> f32 {
    // linear-gradient(165deg, #3b3b3b 0%, #202020 40%, #141414 100%)
    let a = 165f32.to_radians();
    let dir = vec2(a.sin(), -a.cos());
    let len = (w * dir.x).abs() + (h * dir.y).abs();
    let t = ((p.to_vec2() - vec2(w / 2.0, h / 2.0)).dot(dir) / len + 0.5).clamp(0.0, 1.0);
    let g = if t < 0.4 {
        59.0 + (32.0 - 59.0) * (t / 0.4)
    } else {
        32.0 + (20.0 - 32.0) * ((t - 0.4) / 0.6)
    };
    // radial-gradient(120% 60% at 15% 0%, rgba(255,255,255,.14), transparent 60%)
    let dx = (p.x - 0.15 * w) / (1.2 * w);
    let dy = p.y / (0.6 * h);
    let d = (dx * dx + dy * dy).sqrt();
    let glow = 0.14 * (1.0 - d / 0.6).max(0.0);
    g + (255.0 - g) * glow
}

impl Background {
    pub fn paint(&mut self, ui: &Ui, rect: Rect) {
        if self.mesh.is_none() || self.size != rect.size() {
            let (w, h) = (rect.width().max(1.0), rect.height().max(1.0));
            let (nx, ny) = (28usize, 20usize);
            let mut m = Mesh::default();
            for j in 0..=ny {
                for i in 0..=nx {
                    let p = pos2(w * i as f32 / nx as f32, h * j as f32 / ny as f32);
                    let g = base_grey(p, w, h).round().clamp(0.0, 255.0) as u8;
                    m.colored_vertex(p, Color32::from_gray(g));
                }
            }
            let row = nx as u32 + 1;
            for j in 0..ny as u32 {
                for i in 0..nx as u32 {
                    let a = j * row + i;
                    m.add_triangle(a, a + 1, a + row);
                    m.add_triangle(a + 1, a + row + 1, a + row);
                }
            }
            self.size = rect.size();
            self.mesh = Some(Arc::new(m));
        }
        if let Some(m) = &self.mesh {
            let mut m = (**m).clone();
            m.translate(rect.min.to_vec2());
            ui.painter().add(Shape::mesh(m));
        }
    }
}

/// A 1px line fading out at both ends.
pub fn fade_line_h(ui: &Ui, x0: f32, x1: f32, y: f32) {
    let c = white(0.22);
    let stops = [(0.0, Color32::TRANSPARENT), (0.15, c), (0.85, c), (1.0, Color32::TRANSPARENT)];
    let mut m = Mesh::default();
    for (k, (t, col)) in stops.iter().enumerate() {
        let x = x0 + (x1 - x0) * t;
        m.colored_vertex(pos2(x, y), *col);
        m.colored_vertex(pos2(x, y + 1.0), *col);
        if k > 0 {
            let b = (k as u32) * 2;
            m.add_triangle(b - 2, b - 1, b);
            m.add_triangle(b - 1, b + 1, b);
        }
    }
    ui.painter().add(Shape::mesh(m));
}

pub fn fade_line_v(ui: &Ui, x: f32, y0: f32, y1: f32) {
    let c = white(0.16);
    let stops = [(0.0, Color32::TRANSPARENT), (0.15, c), (0.85, c), (1.0, Color32::TRANSPARENT)];
    let mut m = Mesh::default();
    for (k, (t, col)) in stops.iter().enumerate() {
        let y = y0 + (y1 - y0) * t;
        m.colored_vertex(pos2(x, y), *col);
        m.colored_vertex(pos2(x + 1.0, y), *col);
        if k > 0 {
            let b = (k as u32) * 2;
            m.add_triangle(b - 2, b - 1, b);
            m.add_triangle(b - 1, b + 1, b);
        }
    }
    ui.painter().add(Shape::mesh(m));
}

// ---------------------------------------------------------------------------------------------
// Icons (18px, stroke 1.5, round)
// ---------------------------------------------------------------------------------------------

#[allow(dead_code)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Icon {
    Server,
    Player,
    Settings,
    Speaker,
    Mic,
    Refresh,
    Power,
    Link,
    Chevron,
    Close,
    Monitor,
    Phone,
    Clock,
    Buffer,
    Boost,
    Compress,
    Rocket,
    Minimize,
    User,
    Info,
    Infinity,
    Wave,
    Warning,
    Cable,
}

fn arc(center: Pos2, r: f32, a0: f32, a1: f32, n: usize) -> Vec<Pos2> {
    (0..=n)
        .map(|i| {
            let a = a0 + (a1 - a0) * i as f32 / n as f32;
            center + vec2(a.cos(), a.sin()) * r
        })
        .collect()
}

pub fn paint_icon(ui: &Ui, icon: Icon, center: Pos2, color: Color32) {
    let p = ui.painter();
    let s = Stroke::new(1.5, color);
    let c = center;
    let u = ICON / 18.0;
    let pt = |x: f32, y: f32| c + vec2(x, y) * u;
    let line = |pts: Vec<Pos2>| {
        p.add(Shape::line(pts, s));
    };
    use std::f32::consts::PI;
    match icon {
        Icon::Server | Icon::Wave => {
            p.circle_filled(c, 1.8 * u, color);
            line(arc(c, 4.5 * u, -PI * 0.25, PI * 0.25, 8));
            line(arc(c, 4.5 * u, PI * 0.75, PI * 1.25, 8));
            line(arc(c, 7.5 * u, -PI * 0.25, PI * 0.25, 10));
            line(arc(c, 7.5 * u, PI * 0.75, PI * 1.25, 10));
        }
        Icon::Player => {
            line(arc(pt(0.0, 1.0), 6.5 * u, PI, 2.0 * PI, 16));
            p.rect_stroke(Rect::from_min_max(pt(-7.0, 1.0), pt(-4.0, 7.0)), 1.0, s, StrokeKind::Middle);
            p.rect_stroke(Rect::from_min_max(pt(4.0, 1.0), pt(7.0, 7.0)), 1.0, s, StrokeKind::Middle);
        }
        Icon::Settings => {
            p.circle_stroke(c, 2.6 * u, s);
            p.circle_stroke(c, 5.6 * u, s);
            for k in 0..8 {
                let a = k as f32 * PI / 4.0;
                let d = vec2(a.cos(), a.sin());
                p.line_segment([c + d * 5.6 * u, c + d * 7.8 * u], s);
            }
        }
        Icon::Speaker => {
            line(vec![pt(-7.0, -2.5), pt(-4.0, -2.5), pt(0.0, -6.0), pt(0.0, 6.0), pt(-4.0, 2.5), pt(-7.0, 2.5), pt(-7.0, -2.5)]);
            line(arc(pt(0.5, 0.0), 3.5 * u, -PI * 0.3, PI * 0.3, 6));
            line(arc(pt(0.5, 0.0), 6.5 * u, -PI * 0.3, PI * 0.3, 8));
        }
        Icon::Mic => {
            p.rect_stroke(Rect::from_min_max(pt(-2.5, -7.0), pt(2.5, 2.0)), 2.5 * u, s, StrokeKind::Middle);
            line(arc(pt(0.0, 0.0), 5.0 * u, 0.0, PI, 12));
            p.line_segment([pt(0.0, 5.0), pt(0.0, 7.5)], s);
            p.line_segment([pt(-3.0, 7.5), pt(3.0, 7.5)], s);
        }
        Icon::Refresh => {
            // Circular arrow: an open ring with the head pointing along its direction of travel.
            let (r, a0, a1) = (6.0 * u, -PI * 0.30, PI * 1.25);
            line(arc(c, r, a0, a1, 22));
            let end = c + vec2(a1.cos(), a1.sin()) * r;
            let dir = vec2(-a1.sin(), a1.cos());
            let tip = end + dir * 1.2 * u;
            let rot = |v: Vec2, ang: f32| vec2(v.x * ang.cos() - v.y * ang.sin(), v.x * ang.sin() + v.y * ang.cos());
            line(vec![tip - rot(dir, 0.65) * 4.0 * u, tip, tip - rot(dir, -0.65) * 4.0 * u]);
        }
        Icon::Power => {
            line(arc(c, 6.5 * u, -PI * 0.3, PI * 1.3, 20));
            p.line_segment([pt(0.0, -8.0), pt(0.0, -1.5)], s);
        }
        Icon::Link => {
            p.rect_stroke(Rect::from_center_size(pt(-3.0, 0.0), vec2(8.0, 5.0) * u), 2.5 * u, s, StrokeKind::Middle);
            p.rect_stroke(Rect::from_center_size(pt(3.0, 0.0), vec2(8.0, 5.0) * u), 2.5 * u, s, StrokeKind::Middle);
        }
        Icon::Chevron => line(vec![pt(-2.0, -4.5), pt(2.5, 0.0), pt(-2.0, 4.5)]),
        Icon::Close => {
            p.line_segment([pt(-4.0, -4.0), pt(4.0, 4.0)], s);
            p.line_segment([pt(4.0, -4.0), pt(-4.0, 4.0)], s);
        }
        Icon::Monitor => {
            p.rect_stroke(Rect::from_min_max(pt(-8.0, -6.0), pt(8.0, 4.0)), 1.5 * u, s, StrokeKind::Middle);
            p.line_segment([pt(0.0, 4.0), pt(0.0, 7.0)], s);
            p.line_segment([pt(-4.0, 7.0), pt(4.0, 7.0)], s);
        }
        Icon::Phone => {
            p.rect_stroke(Rect::from_min_max(pt(-4.5, -8.0), pt(4.5, 8.0)), 2.0 * u, s, StrokeKind::Middle);
            p.line_segment([pt(-1.0, 5.5), pt(1.0, 5.5)], s);
        }
        Icon::Clock => {
            p.circle_stroke(c, 7.0 * u, s);
            line(vec![pt(0.0, -4.0), pt(0.0, 0.0), pt(3.0, 2.0)]);
        }
        Icon::Buffer => {
            for (i, h) in [3.0f32, 6.0, 9.0, 12.0].iter().enumerate() {
                let x = -6.0 + i as f32 * 4.0;
                p.line_segment([pt(x, 6.0), pt(x, 6.0 - h)], s);
            }
        }
        Icon::Boost => {
            line(vec![pt(-7.0, 6.0), pt(7.0, 6.0), pt(7.0, -6.0), pt(-7.0, 6.0)]);
        }
        Icon::Compress => {
            line(vec![pt(-6.0, -7.0), pt(0.0, -2.0), pt(6.0, -7.0)]);
            line(vec![pt(-6.0, 7.0), pt(0.0, 2.0), pt(6.0, 7.0)]);
        }
        Icon::Rocket => {
            line(vec![pt(0.0, -8.0), pt(4.0, -2.0), pt(4.0, 5.0), pt(-4.0, 5.0), pt(-4.0, -2.0), pt(0.0, -8.0)]);
            p.circle_stroke(pt(0.0, -1.0), 1.5 * u, s);
            line(vec![pt(-2.0, 5.0), pt(0.0, 8.5), pt(2.0, 5.0)]);
        }
        Icon::Minimize => {
            p.rect_stroke(Rect::from_min_max(pt(-8.0, -6.0), pt(8.0, 6.0)), 1.5 * u, s, StrokeKind::Middle);
            p.line_segment([pt(-3.0, 3.0), pt(3.0, 3.0)], s);
        }
        Icon::User => {
            p.circle_stroke(pt(0.0, -3.0), 3.5 * u, s);
            line(arc(pt(0.0, 8.0), 7.0 * u, PI * 1.1, PI * 1.9, 12));
        }
        Icon::Info => {
            p.circle_stroke(c, 7.0 * u, s);
            p.line_segment([pt(0.0, -0.5), pt(0.0, 4.0)], s);
            p.circle_filled(pt(0.0, -3.5), 1.0 * u, color);
        }
        Icon::Infinity => {
            p.circle_stroke(pt(-3.5, 0.0), 3.5 * u, s);
            p.circle_stroke(pt(3.5, 0.0), 3.5 * u, s);
        }
        Icon::Warning => {
            line(vec![pt(0.0, -7.0), pt(7.5, 6.5), pt(-7.5, 6.5), pt(0.0, -7.0)]);
            p.line_segment([pt(0.0, -2.5), pt(0.0, 1.5)], s);
            p.circle_filled(pt(0.0, 4.0), 0.9 * u, color);
        }
        Icon::Cable => {
            line(vec![pt(-8.0, 4.0), pt(-3.0, 4.0), pt(3.0, -4.0), pt(8.0, -4.0)]);
            p.circle_filled(pt(-8.0, 4.0), 1.5 * u, color);
            p.circle_filled(pt(8.0, -4.0), 1.5 * u, color);
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Building blocks
// ---------------------------------------------------------------------------------------------

pub fn focus_ring(ui: &Ui, resp: &Response, rect: Rect, radius: f32) {
    if resp.has_focus() {
        ui.painter().rect_stroke(rect.shrink(1.0), radius, Stroke::new(1.0, white(0.4)), StrokeKind::Inside);
    }
}

pub fn section_label(ui: &mut Ui, text: &str) -> Rect {
    section_label_h(ui, text, 22.0)
}

/// A section label in a taller row, for labels with a button on the right.
pub fn section_label_h(ui: &mut Ui, text: &str, height: f32) -> Rect {
    ui.add_space(14.0);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let mut job = LayoutJob::default();
    job.append(
        &text.to_uppercase(),
        0.0,
        egui::TextFormat {
            font_id: font(11.0),
            color: DIM,
            extra_letter_spacing: 0.9,
            ..Default::default()
        },
    );
    let g = ui.painter().layout_job(job);
    let pos = pos2(rect.left() + PAD, rect.center().y - g.size().y / 2.0);
    ui.painter().galley(pos, g, DIM);
    rect
}

pub fn divider(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 9.0), Sense::hover());
    fade_line_h(ui, rect.left() + PAD, rect.right() - PAD, rect.center().y);
}

pub fn status_dot(ui: &Ui, center: Pos2, color: Color32) {
    let p = ui.painter();
    for (r, a) in [(6.0f32, 0.10f32), (4.5, 0.18)] {
        p.circle_filled(center, r, color.gamma_multiply(a));
    }
    p.circle_filled(center, 3.0, color);
}

pub fn chip(ui: &Ui, right: f32, cy: f32, text: &str, waiting: bool) -> Rect {
    let g = ui.painter().layout_no_wrap(text.to_owned(), font_semi(13.0), TEXT);
    let w = g.size().x + 18.0;
    let rect = Rect::from_min_size(pos2(right - w, cy - 12.0), vec2(w, 24.0));
    let (border, color) = if waiting {
        let t = ui.input(|i| i.time) as f32;
        let a = 0.55 + 0.45 * (t * 4.0).sin();
        ui.ctx().request_repaint();
        (ACCENT, ACCENT.gamma_multiply(a))
    } else {
        (white(0.2), TEXT)
    };
    ui.painter().rect_filled(rect, 6.0, white(0.05));
    ui.painter().rect_stroke(rect, 6.0, Stroke::new(1.0, border), StrokeKind::Inside);
    let g = ui.painter().layout_no_wrap(text.to_owned(), font_semi(13.0), color);
    ui.painter().galley(pos2(rect.left() + 9.0, cy - g.size().y / 2.0), g, color);
    rect
}

/// A clickable chip; returns its response.
pub fn chip_button(ui: &mut Ui, id: egui::Id, right: f32, cy: f32, text: &str, active: bool) -> Response {
    let g = ui.painter().layout_no_wrap(text.to_owned(), font_semi(13.0), TEXT);
    let w = g.size().x + 18.0;
    let rect = Rect::from_min_size(pos2(right - w, cy - 12.0), vec2(w, 24.0));
    let resp = ui.interact(rect, id, Sense::click());
    let fill = if active { ACCENT.gamma_multiply(0.9) } else if resp.hovered() { white(0.10) } else { white(0.05) };
    let border = if active { ACCENT } else if resp.hovered() { white(0.35) } else { white(0.2) };
    ui.painter().rect_filled(rect, 6.0, fill);
    ui.painter().rect_stroke(rect, 6.0, Stroke::new(1.0, border), StrokeKind::Inside);
    let col = if active || resp.hovered() { TEXT } else { INACTIVE };
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, text, font_semi(13.0), col);
    focus_ring(ui, &resp, rect.expand(2.0), 8.0);
    resp
}

pub fn toggle_paint(ui: &Ui, id: egui::Id, right: f32, cy: f32, on: bool) -> Rect {
    let rect = Rect::from_min_size(pos2(right - 26.0, cy - 7.0), vec2(26.0, 14.0));
    let t = ui.ctx().animate_bool_with_time(id.with("t"), on, 0.14);
    let track = lerp_color(white(0.15), ACCENT, t);
    ui.painter().rect_filled(rect, 7.0, track);
    let x = egui::lerp((rect.left() + 7.0)..=(rect.right() - 7.0), t);
    let knob = lerp_color(INACTIVE, Color32::WHITE, t);
    ui.painter().circle_filled(pos2(x, cy), 5.0, knob);
    rect
}

pub fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    let (a, b) = (a.to_srgba_unmultiplied(), b.to_srgba_unmultiplied());
    Color32::from_rgba_unmultiplied(l(a[0], b[0]), l(a[1], b[1]), l(a[2], b[2]), l(a[3], b[3]))
}

/// Right-hand part of a row.
#[allow(dead_code)]
pub enum Right<'a> {
    None,
    Chevron,
    Dot(Color32),
    DotText(Color32, &'a str),
    Toggle(bool),
    Chip(&'a str),
    Text(&'a str),
    TextColor(&'a str, Color32),
}

pub struct Row<'a> {
    pub id: egui::Id,
    pub icon: Option<Icon>,
    pub label: &'a str,
    pub active: bool,
    pub tip: Option<&'a str>,
    pub right: Right<'a>,
    pub clickable: bool,
    pub label_color: Option<Color32>,
}

impl<'a> Row<'a> {
    pub fn new(id: impl std::hash::Hash + std::fmt::Debug, label: &'a str) -> Self {
        Self {
            id: egui::Id::new(id),
            icon: None,
            label,
            active: false,
            tip: None,
            right: Right::None,
            clickable: true,
            label_color: None,
        }
    }
    pub fn icon(mut self, i: Icon) -> Self {
        self.icon = Some(i);
        self
    }
    pub fn active(mut self, a: bool) -> Self {
        self.active = a;
        self
    }
    pub fn tip(mut self, t: &'a str) -> Self {
        self.tip = Some(t);
        self
    }
    pub fn right(mut self, r: Right<'a>) -> Self {
        self.right = r;
        self
    }
    pub fn info(mut self) -> Self {
        self.clickable = false;
        self
    }
    pub fn color(mut self, c: Color32) -> Self {
        self.label_color = Some(c);
        self
    }

    pub fn show(self, ui: &mut Ui) -> Response {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::hover());
        let sense = if self.clickable { Sense::click() } else { Sense::hover() };
        let mut resp = ui.interact(rect, self.id, sense);
        let hovered = self.clickable && resp.hovered();
        let p = ui.painter();
        if hovered {
            p.rect_filled(rect, 0.0, white(0.04));
        }
        if self.active {
            let bar = Rect::from_min_max(pos2(rect.left(), rect.top() + 12.0), pos2(rect.left() + 3.0, rect.bottom() - 12.0));
            p.rect_filled(bar, CornerRadius { nw: 0, sw: 0, ne: 2, se: 2 }, ACCENT);
        }
        let cy = rect.center().y;
        let mut x = rect.left() + PAD;
        let fg = if self.active {
            TEXT
        } else if hovered {
            TEXT
        } else {
            self.label_color.unwrap_or(INACTIVE)
        };
        if let Some(icon) = self.icon {
            paint_icon(ui, icon, pos2(x + ICON / 2.0, cy), if self.active { TEXT } else { fg });
            x += ICON + GAP;
        }
        // Right element first, so the label can be cut to the space left.
        let right_edge = rect.right() - PAD;
        let used_left = match self.right {
            Right::None => right_edge,
            Right::Chevron => {
                paint_icon(ui, Icon::Chevron, pos2(right_edge - 5.0, cy), if hovered { TEXT } else { DIM });
                right_edge - 14.0
            }
            Right::Dot(c) => {
                status_dot(ui, pos2(right_edge - 4.0, cy), c);
                right_edge - 14.0
            }
            Right::DotText(c, t) => {
                status_dot(ui, pos2(right_edge - 4.0, cy), c);
                let r = p.text(pos2(right_edge - 16.0, cy), Align2::RIGHT_CENTER, t, font(12.0), DIM);
                r.left() - 10.0
            }
            Right::Toggle(on) => toggle_paint(ui, self.id, right_edge, cy, on).left() - 10.0,
            Right::Chip(t) => chip(ui, right_edge, cy, t, false).left() - 10.0,
            Right::Text(t) => p.text(pos2(right_edge, cy), Align2::RIGHT_CENTER, t, font(12.5), DIM).left() - 10.0,
            Right::TextColor(t, c) => p.text(pos2(right_edge, cy), Align2::RIGHT_CENTER, t, font(12.5), c).left() - 10.0,
        };
        let fid = if self.active { font_semi(13.0) } else { font(13.0) };
        let max_w = (used_left - x).max(20.0);
        let mut label = self.label.to_string();
        let mut g = p.layout_no_wrap(label.clone(), fid.clone(), fg);
        while g.size().x > max_w && label.chars().count() > 2 {
            label.pop();
            while label.ends_with(' ') {
                label.pop();
            }
            g = p.layout_no_wrap(format!("{label}…"), fid.clone(), fg);
        }
        p.galley(pos2(x, cy - g.size().y / 2.0), g, fg);
        if self.clickable {
            focus_ring(ui, &resp, rect, 4.0);
        }
        if let Some(t) = self.tip {
            resp = resp.on_hover_text(t);
        }
        resp
    }
}

/// 30px round icon button (e.g. power).
pub fn round_button(ui: &mut Ui, id: egui::Id, center: Pos2, icon: Icon, active: bool, tip: &str) -> Response {
    round_button_sized(ui, id, center, 15.0, icon, active, tip)
}

/// Round icon button of a given radius (the full-size one is 15, a 30px circle).
pub fn round_button_sized(ui: &mut Ui, id: egui::Id, center: Pos2, radius: f32, icon: Icon, active: bool, tip: &str) -> Response {
    let rect = Rect::from_center_size(center, vec2(radius * 2.0, radius * 2.0));
    let resp = ui.interact(rect, id, Sense::click());
    let p = ui.painter();
    if active {
        p.circle_filled(center, radius + 4.0, white(0.03));
        p.circle_filled(center, radius + 2.0, white(0.04));
    }
    let border = if active {
        white(0.55)
    } else if resp.hovered() {
        white(0.32)
    } else {
        white(0.18)
    };
    p.circle_stroke(center, radius, Stroke::new(1.0, border));
    let col = if active || resp.hovered() { Color32::WHITE } else { DIM };
    paint_icon(ui, icon, center, col);
    if resp.has_focus() {
        p.circle_stroke(center, radius + 2.0, Stroke::new(1.0, white(0.4)));
    }
    resp.on_hover_text(tip)
}

/// Thin slider: red fill, white knob. Returns true while the value changes.
pub fn slider(ui: &mut Ui, id: egui::Id, rect: Rect, value: &mut f32, min: f32, max: f32, step: f32) -> Response {
    let mut resp = ui.interact(rect, id, Sense::click_and_drag());
    let cy = rect.center().y;
    let (x0, x1) = (rect.left() + 5.0, rect.right() - 5.0);
    if let Some(pos) = resp.interact_pointer_pos()
        && (resp.dragged() || resp.clicked())
    {
        let t = ((pos.x - x0) / (x1 - x0)).clamp(0.0, 1.0);
        let mut v = min + t * (max - min);
        v = (v / step).round() * step;
        if (v - *value).abs() > f32::EPSILON {
            *value = v.clamp(min, max);
            resp.mark_changed();
        }
    }
    if resp.has_focus() {
        let (l, r) = ui.input(|i| (i.key_pressed(egui::Key::ArrowLeft), i.key_pressed(egui::Key::ArrowRight)));
        if l || r {
            *value = (*value + if r { step } else { -step }).clamp(min, max);
            resp.mark_changed();
        }
    }
    let t = ((*value - min) / (max - min)).clamp(0.0, 1.0);
    let kx = egui::lerp(x0..=x1, t);
    let p = ui.painter();
    p.line_segment([pos2(x0, cy), pos2(x1, cy)], Stroke::new(2.0, white(0.15)));
    p.line_segment([pos2(x0, cy), pos2(kx, cy)], Stroke::new(2.0, ACCENT));
    let hot = resp.hovered() || resp.dragged();
    p.circle_filled(pos2(kx, cy), if hot { 6.0 } else { 5.0 }, Color32::WHITE);
    if resp.has_focus() {
        p.circle_stroke(pos2(kx, cy), 8.0, Stroke::new(1.0, white(0.4)));
    }
    resp
}
