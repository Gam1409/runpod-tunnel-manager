#[cfg(windows)]
use tray_icon::{
    menu::{Menu, MenuEvent, MenuItem},
    Icon, TrayIcon, TrayIconBuilder,
};
#[cfg(windows)]
#[derive(PartialEq, Eq)]
pub enum Action {
    Show,
    Disconnect,
    Quit,
}
#[cfg(windows)]
pub struct Tray {
    _icon: TrayIcon,
    show: MenuItem,
    disconnect: MenuItem,
    quit: MenuItem,
    rx: std::sync::mpsc::Receiver<MenuEvent>,
}
#[cfg(windows)]
impl Tray {
    pub fn new(ctx: eframe::egui::Context) -> Result<Self, String> {
        let menu = Menu::new();
        let show = MenuItem::new("Open / Открыть", true, None);
        let disconnect = MenuItem::new("Disconnect tunnels / Отключить", true, None);
        let quit = MenuItem::new("Exit / Выход", true, None);
        menu.append_items(&[&show, &disconnect, &quit])
            .map_err(|e| e.to_string())?;
        let icon = Icon::from_rgba(include_bytes!("../assets/cube-32.rgba").to_vec(), 32, 32)
            .map_err(|e| e.to_string())?;
        let icon = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip("RunPod Tunnel Manager")
            .with_icon(icon)
            .build()
            .map_err(|e| e.to_string())?;
        let (tx, rx) = std::sync::mpsc::channel();
        MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
            let _ = tx.send(event);
            ctx.request_repaint();
        }));
        Ok(Self {
            _icon: icon,
            show,
            disconnect,
            quit,
            rx,
        })
    }
    pub fn poll(&self) -> Vec<Action> {
        self.rx
            .try_iter()
            .filter_map(|e| {
                if e.id == self.show.id() {
                    Some(Action::Show)
                } else if e.id == self.disconnect.id() {
                    Some(Action::Disconnect)
                } else if e.id == self.quit.id() {
                    Some(Action::Quit)
                } else {
                    None
                }
            })
            .collect()
    }
}
