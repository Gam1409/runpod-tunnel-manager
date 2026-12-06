#[cfg(windows)]
use tray_icon::{Icon,TrayIcon,TrayIconBuilder,menu::{Menu,MenuItem,MenuEvent}};
#[derive(PartialEq,Eq)]pub enum Action{Show,Disconnect,Quit}
#[cfg(windows)]
pub struct Tray{_icon:TrayIcon,show:MenuItem,disconnect:MenuItem,quit:MenuItem,rx:std::sync::mpsc::Receiver<MenuEvent>}
#[cfg(windows)]
impl Tray{
 pub fn new(ctx:eframe::egui::Context)->Result<Self,String>{
  let menu=Menu::new();let show=MenuItem::new("Open / Открыть",true,None);let disconnect=MenuItem::new("Disconnect tunnels / Отключить",true,None);let quit=MenuItem::new("Exit / Выход",true,None);
  menu.append_items(&[&show,&disconnect,&quit]).map_err(|e|e.to_string())?;
  let mut rgba=vec![];for y in 0_i32..32{for x in 0_i32..32{let inside=(x-16).pow(2)+(y-16).pow(2)<210;rgba.extend_from_slice(if inside{&[58,133,208,255]}else{&[0,0,0,0]});}}
  let icon=Icon::from_rgba(rgba,32,32).map_err(|e|e.to_string())?;
  let icon=TrayIconBuilder::new().with_menu(Box::new(menu)).with_tooltip("RunPod Tunnel Manager").with_icon(icon).build().map_err(|e|e.to_string())?;
  let (tx,rx)=std::sync::mpsc::channel();
  MenuEvent::set_event_handler(Some(move|event:MenuEvent|{let _=tx.send(event);ctx.request_repaint();}));
  Ok(Self{_icon:icon,show,disconnect,quit,rx})
 }
 pub fn poll(&self)->Vec<Action>{
  self.rx.try_iter().filter_map(|e|if &e.id==self.show.id(){Some(Action::Show)}else if &e.id==self.disconnect.id(){Some(Action::Disconnect)}else if &e.id==self.quit.id(){Some(Action::Quit)}else{None}).collect()
 }
}
