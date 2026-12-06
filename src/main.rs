#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]
mod api;mod tunnel;mod bootstrap;mod profile;mod vault;
use eframe::egui;
use std::{sync::mpsc::{self,Receiver,Sender},thread,time::{Duration,Instant}};
use zeroize::Zeroizing;
use profile::{Settings,Forward,Profile};
use api::{Client,Pod};
use tunnel::Tunnel;
enum Event{Pods(Result<Vec<Pod>,String>),Connected(u64,Result<Tunnel,String>),Health(u64,Vec<(String,bool)>),Operation(Result<String,String>),Balance(Result<f64,String>)}
struct App{
 settings:Settings,key:Zeroizing<String>,pods:Vec<Pod>,selected:String,section:usize,
 tunnel:Option<Tunnel>,wanted:bool,epoch:u64,retry:Instant,attempt:u32,connecting:bool,
 pending:bool,health_pending:bool,health_at:Instant,health:Vec<(String,bool)>,
 tx:Sender<Event>,rx:Receiver<Event>,logs:Vec<String>,status:String,
 gateway:String,key_name:String,key_path:String,confirm_stop:bool,confirm_bootstrap:bool,
 balance:Option<f64>,balance_pending:bool,settings_dirty:bool,
}
impl App{
 fn new()->Self{
  let(tx,rx)=mpsc::channel();let mut logs=vec![];
  let settings=Settings::load().unwrap_or_else(|e|{logs.push(format!("Settings: {e}"));Settings::default()});
  let key=keyring::Entry::new("RunPodTunnelManager","api").ok().and_then(|e|e.get_password().ok()).unwrap_or_default();
  Self{settings,key:Zeroizing::new(key),pods:vec![],selected:String::new(),section:0,tunnel:None,wanted:false,epoch:0,retry:Instant::now(),attempt:0,connecting:false,pending:false,health_pending:false,health_at:Instant::now(),health:vec![],tx,rx,logs,status:"Ready. Refresh Pods to begin.".into(),gateway:String::new(),key_name:String::new(),key_path:String::new(),confirm_stop:false,confirm_bootstrap:false,balance:None,balance_pending:false,settings_dirty:false}
 }
 fn note(&mut self,s:impl Into<String>){let s=s.into();if self.logs.len()>=200{self.logs.remove(0);}self.logs.push(s.clone());self.status=s;}
 fn save(&mut self){match self.settings.save(){Ok(())=>{self.settings_dirty=false;self.note("Settings saved.");},Err(e)=>self.note(e)}}
 fn refresh(&mut self){if self.pending{return}self.pending=true;let key=self.key.clone();let tx=self.tx.clone();thread::spawn(move||{let _=tx.send(Event::Pods(Client::new(&key).and_then(|c|c.pods())));});}
 fn refresh_balance(&mut self){if self.balance_pending{return}self.balance_pending=true;let key=self.key.clone();let tx=self.tx.clone();thread::spawn(move||{let _=tx.send(Event::Balance(Client::new(&key).and_then(|c|c.balance())));});}
 fn disconnect(&mut self){self.wanted=false;self.epoch=self.epoch.wrapping_add(1);self.tunnel.take();self.health.clear();self.note("Disconnected. GPU billing is not stopped.");}
 fn retry(&mut self){self.attempt+=1;if self.attempt>=5{self.wanted=false;self.note("Retry limit reached. Inspect the journal.");}else{self.retry=Instant::now()+Duration::from_secs(2u64.pow(self.attempt));}}
 fn connect(&mut self){
  let profile=self.settings.profiles[self.settings.selected].clone();
  if let Err(e)=profile.validate(){self.wanted=false;self.note(e);return}
  let key=self.key.clone();let id=self.selected.clone();let tx=self.tx.clone();let epoch=self.epoch;
  self.connecting=true;self.note("Resolving fresh Pod address...");
  thread::spawn(move||{let result=(||{let p=Client::new(&key)?.pod(&id)?;if !profile.identity.is_empty(){vault::add_to_agent(&profile.identity)?;}Tunnel::open(&p,&profile)})();let _=tx.send(Event::Connected(epoch,result));});
 }
 fn idle(&self)->bool{!self.wanted&&!self.connecting&&!self.pending&&!self.confirm_stop&&!self.confirm_bootstrap}
 fn events(&mut self){
  while let Ok(e)=self.rx.try_recv(){match e{
   Event::Pods(r)=>{self.pending=false;match r{Ok(p)=>{self.pods=p;if !self.wanted&&!self.connecting&&!self.pods.iter().any(|p|p.id==self.selected){self.selected=self.pods.first().map(|p|p.id.clone()).unwrap_or_default();}self.note("Pod list refreshed.");},Err(e)=>self.note(e)}},
   Event::Balance(r)=>{self.balance_pending=false;match r{Ok(v)=>self.balance=Some(v),Err(e)=>{self.balance=None;self.note(e);}}},
   Event::Connected(epoch,r)=>{self.connecting=false;if epoch==self.epoch&&self.wanted{match r{Ok(t)=>{self.tunnel=Some(t);self.health_at=Instant::now();self.note("SSH process started. Checking services...");},Err(e)=>{self.note(e);self.retry();}}}},
   Event::Health(epoch,h)=>{self.health_pending=false;if epoch==self.epoch&&self.tunnel.is_some(){if h.iter().all(|(_,ok)|*ok){self.attempt=0;}self.health=h;}},
   Event::Operation(r)=>{self.pending=false;match r{Ok(s)=>self.note(s),Err(e)=>self.note(e)}self.refresh();}
  }}
  let error=self.tunnel.as_mut().and_then(|t|if t.alive(){None}else{Some(t.error())});
  if let Some(e)=error{self.tunnel.take();self.health.clear();self.note(e);self.retry();}
  if self.wanted&&self.tunnel.is_none()&&!self.connecting&&!self.pending&&Instant::now()>=self.retry{self.connect();}
  if self.tunnel.is_some()&&!self.health_pending&&Instant::now()>=self.health_at{
   self.health_pending=true;self.health_at=Instant::now()+Duration::from_secs(5);
   let epoch=self.epoch;let tx=self.tx.clone();let forwards=self.settings.profiles[self.settings.selected].forwards.clone();
   thread::spawn(move||{let h=forwards.iter().filter(|f|f.enabled).map(|f|(f.name.clone(),tunnel::health(f))).collect();let _=tx.send(Event::Health(epoch,h));});
  }
 }
 fn dashboard(&mut self,ui:&mut egui::Ui){
  ui.heading("Overview");ui.add_space(8.0);
  ui.horizontal(|ui|{
   ui.group(|ui|{ui.label("Account balance");ui.heading(self.balance.map(|b|format!("${b:.2}")).unwrap_or("Unknown".into()));});
   ui.group(|ui|{ui.label("Known active compute / hour");let total:f64=self.pods.iter().filter(|p|p.status=="RUNNING").map(|p|p.cost).sum();ui.heading(format!("${total:.2}"));if let Some(b)=self.balance{if total>0.0{ui.label(format!("~{:.1} h, excluding storage",b/total));}}});
  });
  if self.balance.is_some_and(|b|b<2.0){ui.colored_label(egui::Color32::YELLOW,"Low balance: check running Pods.");}
  ui.horizontal(|ui|{if ui.add_enabled(!self.pending,egui::Button::new("Refresh Pods")).clicked(){self.refresh();}if ui.add_enabled(!self.balance_pending,egui::Button::new("Refresh balance")).clicked(){self.refresh_balance();}});
  ui.separator();ui.label("Select Pod");let idle=self.idle();
  for p in &self.pods{ui.add_enabled_ui(idle,|ui|{ui.radio_value(&mut self.selected,p.id.clone(),format!("{}  |  {}  |  ${:.3}/h",p.name,p.status,p.cost));});}
  ui.separator();ui.label("Connection profile");
  ui.add_enabled_ui(idle,|ui|{egui::ComboBox::from_id_salt("profile_select").selected_text(&self.settings.profiles[self.settings.selected].name).show_ui(ui,|ui|{for (i,p) in self.settings.profiles.iter().enumerate(){if ui.selectable_value(&mut self.settings.selected,i,&p.name).changed(){self.settings_dirty=true;}}});});
  ui.horizontal(|ui|{
   if ui.add_enabled(idle&&!self.selected.is_empty(),egui::Button::new("Connect")).clicked(){self.wanted=true;self.attempt=0;self.epoch=self.epoch.wrapping_add(1);self.retry=Instant::now();}
   if ui.add_enabled(self.wanted||self.connecting||self.tunnel.is_some(),egui::Button::new("Disconnect tunnels")).clicked(){self.disconnect();}
   if ui.add_enabled(idle&&!self.selected.is_empty(),egui::Button::new("Stop Pod...")).clicked(){self.confirm_stop=true;}
  });
  ui.label(if self.tunnel.is_some(){"SSH process active"}else if self.connecting{"Connecting..."}else{"Disconnected"});
  for f in &self.settings.profiles[self.settings.selected].forwards{if f.enabled{ui.horizontal(|ui|{ui.label(format!("{}   127.0.0.1:{} → {}",f.name,f.local,f.remote));if let Some((_,ok))=self.health.iter().find(|(n,_)|n==&f.name){ui.colored_label(if *ok{egui::Color32::LIGHT_GREEN}else{egui::Color32::YELLOW},if *ok{"Probe OK"}else{"Not ready"});}if ui.small_button("Copy URL").clicked(){ui.ctx().copy_text(format!("http://127.0.0.1:{}",f.local));}});}}
  ui.separator();ui.label("SSH bootstrap (optional)");
  ui.add_enabled(idle,egui::TextEdit::singleline(&mut self.gateway).hint_text("Gateway username from RunPod Connect"));
  if ui.add_enabled(idle&&!self.selected.is_empty(),egui::Button::new("Configure SSH...")).clicked(){self.confirm_bootstrap=true;}
  if self.confirm_bootstrap{ui.group(|ui|{ui.label(format!("Install/configure SSH on selected Pod {} via REST Exec? This modifies the container.",self.selected));if ui.button("Confirm bootstrap").clicked(){self.confirm_bootstrap=false;self.pending=true;let id=self.selected.clone();let api=self.key.clone();let k=self.settings.profiles[self.settings.selected].identity.clone();let tx=self.tx.clone();thread::spawn(move||{let _=tx.send(Event::Operation(Client::new(&api).and_then(|c|bootstrap::run_exec(&c,&id,&k)).map(|_|"Bootstrap complete. Verify direct host key before connecting.".into())));});}if ui.add_enabled(!self.gateway.trim().is_empty(),egui::Button::new("Use gateway fallback")).clicked(){self.confirm_bootstrap=false;self.pending=true;let g=self.gateway.clone();let k=self.settings.profiles[self.settings.selected].identity.clone();let tx=self.tx.clone();thread::spawn(move||{let _=tx.send(Event::Operation(bootstrap::run(&g,&k).map(|_|"Gateway completed. Verify direct host key.".into())));});}if ui.button("Cancel").clicked(){self.confirm_bootstrap=false;}});}
  if self.confirm_stop{ui.group(|ui|{ui.colored_label(egui::Color32::YELLOW,format!("Stop {}? Container disk may be erased.",self.selected));if ui.button("Confirm stop").clicked(){self.confirm_stop=false;self.disconnect();self.pending=true;let id=self.selected.clone();let k=self.key.clone();let tx=self.tx.clone();thread::spawn(move||{let _=tx.send(Event::Operation(Client::new(&k).and_then(|c|c.stop(&id)).map(|_|"Stop request accepted. Verify refreshed status.".into())));});}if ui.button("Cancel").clicked(){self.confirm_stop=false;}});}
 }
 fn profiles(&mut self,ui:&mut egui::Ui){
  ui.heading("Connection profiles");let idle=self.idle();ui.add_enabled_ui(idle,|ui|{
   ui.horizontal(|ui|{if ui.button("New").clicked(){self.settings.profiles.push(Profile{name:"New profile".into(),identity:String::new(),forwards:vec![Forward::new("Service",18000,8000,"")]});self.settings.selected=self.settings.profiles.len()-1;self.settings_dirty=true;}if ui.button("Clone").clicked(){let mut p=self.settings.profiles[self.settings.selected].clone();p.name.push_str(" copy");self.settings.profiles.push(p);self.settings.selected=self.settings.profiles.len()-1;self.settings_dirty=true;}if ui.add_enabled(self.settings.profiles.len()>1,egui::Button::new("Delete")).clicked(){self.settings.profiles.remove(self.settings.selected);self.settings.selected=0;self.settings_dirty=true;}});
   for (i,p) in self.settings.profiles.iter().enumerate(){if ui.selectable_value(&mut self.settings.selected,i,&p.name).changed(){self.settings_dirty=true;}}
   ui.separator();let p=&mut self.settings.profiles[self.settings.selected];
   ui.label("Profile name");self.settings_dirty|=ui.text_edit_singleline(&mut p.name).changed();
   egui::ComboBox::from_id_salt("key_select").selected_text(if p.identity.is_empty(){"System SSH agent"}else{&p.identity}).show_ui(ui,|ui|{self.settings_dirty|=ui.selectable_value(&mut p.identity,String::new(),"System SSH agent").changed();for k in &self.settings.keys{self.settings_dirty|=ui.selectable_value(&mut p.identity,k.clone(),k).changed();}});
   let mut remove=None;
   for(i,f)in p.forwards.iter_mut().enumerate(){ui.group(|ui|{ui.horizontal(|ui|{self.settings_dirty|=ui.checkbox(&mut f.enabled,"Enabled").changed();self.settings_dirty|=ui.text_edit_singleline(&mut f.name).changed();if ui.small_button("Remove").clicked(){remove=Some(i);}});ui.horizontal(|ui|{ui.label("Local");self.settings_dirty|=ui.add(egui::DragValue::new(&mut f.local).range(1..=65535)).changed();ui.label("Remote");self.settings_dirty|=ui.add(egui::DragValue::new(&mut f.remote).range(1..=65535)).changed();});ui.horizontal(|ui|{ui.label("Health path (empty = TCP)");self.settings_dirty|=ui.text_edit_singleline(&mut f.health_path).changed();});});}
   if let Some(i)=remove{p.forwards.remove(i);self.settings_dirty=true;}
   if ui.button("+ Add tunnel").clicked(){p.forwards.push(Forward::new("Service",18002,8002,""));self.settings_dirty=true;}
   if let Err(e)=p.validate(){ui.colored_label(egui::Color32::YELLOW,e);}
  });
  if ui.button("Save profiles").clicked(){self.save();}
 }
 fn keys(&mut self,ui:&mut egui::Ui){
  ui.heading("SSH key vault");ui.label("Private keys are stored in the OS credential vault and loaded into the system SSH agent, not exported to disk.");
  let idle=self.idle();ui.add_enabled_ui(idle,|ui|{
   ui.label("Key name");ui.text_edit_singleline(&mut self.key_name);ui.label("Local OpenSSH private key path (matching .pub required)");ui.text_edit_singleline(&mut self.key_path);
   if ui.button("Import key").clicked(){if self.settings.keys.contains(&self.key_name){self.note("Key name already exists.");}else{match vault::import(&self.key_name,&self.key_path){Ok(())=>{self.settings.keys.push(self.key_name.clone());self.save();},Err(e)=>self.note(e)}}}
   for k in self.settings.keys.clone(){ui.horizontal(|ui|{ui.label(&k);if ui.button("Copy public key").clicked(){match vault::public(&k){Ok(s)=>ui.ctx().copy_text(s),Err(e)=>self.note(e)}}if ui.button("Delete saved key").clicked(){match vault::delete(&k){Ok(())=>{self.settings.keys.retain(|v|v!=&k);for p in &mut self.settings.profiles{if p.identity==k{p.identity.clear();}}self.save();},Err(e)=>self.note(e)}}});}
  });ui.label("Deleting a vault entry does not remove a key already loaded in the SSH agent.");
 }
}
impl eframe::App for App{
 fn update(&mut self,ctx:&egui::Context,_:&mut eframe::Frame){
  self.events();ctx.set_visuals(if self.settings.dark{egui::Visuals::dark()}else{egui::Visuals::light()});
  egui::SidePanel::left("nav").default_width(170.0).show(ctx,|ui|{ui.heading("RunPod");ui.label("Tunnel Manager 0.3");ui.separator();for(i,n)in ["Overview","Profiles","SSH keys","Journal","Settings"].iter().enumerate(){ui.selectable_value(&mut self.section,i,*n);}ui.separator();ui.label(if self.wanted{"Session active"}else{"No tunnel session"});});
  egui::TopBottomPanel::bottom("status").show(ctx,|ui|{ui.label(&self.status);if self.settings_dirty{ui.label("Unsaved settings");}});
  egui::CentralPanel::default().show(ctx,|ui|{egui::ScrollArea::vertical().show(ui,|ui|match self.section{0=>self.dashboard(ui),1=>self.profiles(ui),2=>self.keys(ui),3=>{ui.heading("Event journal");for s in &self.logs{ui.label(s);}if ui.button("Clear").clicked(){self.logs.clear();}},_=>{ui.heading("Settings");ui.label("RunPod account API key");ui.add(egui::TextEdit::singleline(&mut *self.key).password(true));if ui.button("Save API key").clicked(){match keyring::Entry::new("RunPodTunnelManager","api").and_then(|e|e.set_password(&self.key)){Ok(())=>self.note("API credential saved."),Err(_)=>self.note("Cannot save API credential.")}}if ui.checkbox(&mut self.settings.dark,"Dark theme").changed(){self.settings_dirty=true;}if ui.button("Save settings").clicked(){self.save();}}});});
  ctx.request_repaint_after(Duration::from_millis(250));
 }
}
fn main()->eframe::Result<()>{eframe::run_native("RunPod Tunnel Manager",eframe::NativeOptions{viewport:egui::ViewportBuilder::default().with_inner_size([1000.0,720.0]).with_min_inner_size([780.0,540.0]),..Default::default()},Box::new(|_|Ok(Box::new(App::new()))))}
