//! System tray icon (next to the clock) with Show / Hide / Quit.

use crossbeam_channel::{Receiver, Sender, unbounded};
use eframe::egui;
use tray_icon::menu::{Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayAction {
    Show,
    Hide,
    /// Left click on the icon: show the window if hidden, hide it if shown.
    Toggle,
    Quit,
}

pub struct Tray {
    _icon: TrayIcon,
    pub rx: Receiver<TrayAction>,
}

impl Tray {
    /// Creates the tray icon; events wake the window up (also while it's hidden) through `ctx`.
    pub fn new(ctx: &egui::Context) -> Option<Self> {
        let show = MenuItem::new("Show", true, None);
        let hide = MenuItem::new("Hide", true, None);
        let quit = MenuItem::new("Quit", true, None);
        let menu = Menu::new();
        menu.append_items(&[&show, &hide, &PredefinedMenuItem::separator(), &quit]).ok()?;
        let size = 64;
        let icon = Icon::from_rgba(crate::logo_rgba(size)?, size, size).ok()?;
        let tray = TrayIconBuilder::new()
            .with_tooltip("PhoneSpeaketh")
            .with_icon(icon)
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .build()
            .ok()?;

        let (tx, rx) = unbounded::<TrayAction>();
        let ids: [(MenuId, TrayAction); 3] = [
            (show.id().clone(), TrayAction::Show),
            (hide.id().clone(), TrayAction::Hide),
            (quit.id().clone(), TrayAction::Quit),
        ];
        let send = |tx: &Sender<TrayAction>, ctx: &egui::Context, a: TrayAction| {
            let _ = tx.send(a);
            ctx.request_repaint();
        };
        {
            let (tx, ctx) = (tx.clone(), ctx.clone());
            MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |e: MenuEvent| {
                if let Some((_, a)) = ids.iter().find(|(id, _)| *id == e.id) {
                    send(&tx, &ctx, *a);
                }
            })));
        }
        {
            let ctx = ctx.clone();
            TrayIconEvent::set_event_handler(Some(move |e: TrayIconEvent| match e {
                TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } => {
                    send(&tx, &ctx, TrayAction::Toggle)
                }
                TrayIconEvent::DoubleClick { button: MouseButton::Left, .. } => send(&tx, &ctx, TrayAction::Show),
                _ => {}
            }));
        }
        Some(Self { _icon: tray, rx })
    }
}
