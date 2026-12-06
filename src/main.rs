#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]
mod api;mod tunnel;mod bootstrap;mod profile;mod vault;mod job;mod tray;mod style;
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
 balance:Option<f64>,balance_pending:bool,settings_dirty:bool,pods_loaded:bool,last_theme:Option<bool>,profile_json:String, next_refresh:Instant, #[cfg(windows)] tray:Option<tray::Tray>, #[cfg(windows)] tray_attempted:bool,
}
impl App{
 fn new()->Self{
  let(tx,rx)=mpsc::channel();let mut logs=vec![];
  let settings=Settings::load().unwrap_or_else(|e|{logs.push(format!("Settings: {e}"));Settings::default()});
  let key=keyring::Entry::new("RunPodTunnelManager","api").ok().and_then(|e|e.get_password().ok()).unwrap_or_default();
  Self{settings,key:Zeroizing::new(key),pods:vec![],selected:String::new(),section:0,tunnel:None,wanted:false,epoch:0,retry:Instant::now(),attempt:0,connecting:false,pending:false,health_pending:false,health_at:Instant::now(),health:vec![],tx,rx,logs,status:"Ready. Refresh Pods to begin.".into(),gateway:String::new(),key_name:String::new(),key_path:String::new(),confirm_stop:false,confirm_bootstrap:false,balance:None,balance_pending:false,settings_dirty:false,pods_loaded:false,last_theme:None,profile_json:String::new(),next_refresh:Instant::now(),#[cfg(windows)] tray:None,#[cfg(windows)] tray_attempted:false}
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
  thread::spawn(move||{let result=(||{let p=Client::new(&key)?.pod(&id)?;let public=if !profile.identity.is_empty(){Some(vault::add_to_agent(&profile.identity)?)}else{None};Tunnel::open(&p,&profile,public.as_deref())})();let _=tx.send(Event::Connected(epoch,result));});
 }
 fn idle(&self)->bool{!self.wanted&&!self.connecting&&!self.pending&&!self.confirm_stop&&!self.confirm_bootstrap}
 fn events(&mut self){
  while let Ok(e)=self.rx.try_recv(){match e{
   Event::Pods(r)=>{self.pending=false;match r{Ok(p)=>{self.pods_loaded=true;self.pods=p;if !self.wanted&&!self.connecting&&!self.confirm_stop&&!self.confirm_bootstrap&&!self.pods.iter().any(|p|p.id==self.selected){self.selected=self.pods.first().map(|p|p.id.clone()).unwrap_or_default();}self.note("Pod list refreshed.");},Err(e)=>self.note(e)}},
   Event::Balance(r)=>{self.balance_pending=false;match r{Ok(v)=>self.balance=Some(v),Err(e)=>{self.balance=None;self.note(e);}}},
   Event::Connected(epoch,r)=>{self.connecting=false;if epoch==self.epoch&&self.wanted{match r{Ok(t)=>{self.tunnel=Some(t);self.health_at=Instant::now();self.note("SSH process started. Checking services...");},Err(e)=>{self.note(e);self.retry();}}}},
   Event::Health(epoch,h)=>{self.health_pending=false;if epoch==self.epoch&&self.tunnel.is_some(){if h.iter().all(|(_,ok)|*ok){self.attempt=0;}self.health=h;}},
   Event::Operation(r)=>{self.pending=false;match r{Ok(s)=>self.note(s),Err(e)=>self.note(e)}self.refresh();}
  }}
  let error=self.tunnel.as_mut().and_then(|t|if t.alive(){None}else{Some(t.error())});
  if let Some(e)=error{self.tunnel.take();self.health.clear();self.note(e);self.retry();}
  if self.wanted&&self.tunnel.is_none()&&!self.connecting&&!self.pending&&!self.confirm_stop&&!self.confirm_bootstrap&&Instant::now()>=self.retry{self.connect();}
  if self.tunnel.is_some()&&!self.health_pending&&Instant::now()>=self.health_at{
   self.health_pending=true;self.health_at=Instant::now()+Duration::from_secs(5);
   let epoch=self.epoch;let tx=self.tx.clone();let forwards=self.settings.profiles[self.settings.selected].forwards.clone();
   thread::spawn(move||{let h=forwards.iter().filter(|f|f.enabled).map(|f|(f.name.clone(),tunnel::health(f))).collect();let _=tx.send(Event::Health(epoch,h));});
  }
 }
 fn dashboard(&mut self,ui:&mut egui::Ui){let ru=self.settings.russian;
  style::title(ui,tr(ru,"Overview","Обзор"),tr(ru,"Manage cloud services and secure local connections","Управление облачными сервисами и защищёнными соединениями"));
  let total:f64=self.pods.iter().filter(|p|p.status=="RUNNING").map(|p|p.cost).sum::<f64>().max(0.0);
  let balance=self.balance.map(|b|format!("${b:.2}")).unwrap_or_else(||tr(ru,"Not loaded","Нет данных").into());
  let cost=if self.pods_loaded{format!("${total:.2}")}else{tr(ru,"Not loaded","Нет данных").into()};
  let hours=match self.balance{Some(b) if total>0.0=>format!("~{:.1} {}",(b/total).max(0.0),tr(ru,"h, compute only","ч, без хранения")),_=>tr(ru,"Compute only","Только вычисления").into()};
  let connected=self.tunnel.is_some();let ready=self.health.iter().filter(|(_,ok)|*ok).count();let count=self.settings.profiles[self.settings.selected].forwards.iter().filter(|f|f.enabled).count();
  let state=if connected{tr(ru,"SSH active","SSH активен")}else if self.connecting||self.wanted{tr(ru,"Connecting","Подключение")}else{tr(ru,"Disconnected","Отключено")};
  ui.columns(3,|cols|{style::metric(&mut cols[0],tr(ru,"Account balance","Баланс аккаунта"),&balance,tr(ru,"RunPod prepaid","RunPod, предоплата"));style::metric(&mut cols[1],tr(ru,"Compute / hour","Расходы в час"),&cost,&hours);style::metric(&mut cols[2],tr(ru,"Connection","Подключение"),state,&format!("{ready}/{count} {}",tr(ru,"checks passed","проверок пройдено")));});
  if self.balance.is_some_and(|b|b<2.0){ui.colored_label(style::AMBER,tr(ru,"Low balance: check running Pods.","Низкий баланс: проверьте активные Pods."));}
  if self.key.trim().is_empty(){style::card(ui).show(ui,|ui|{ui.label(egui::RichText::new(tr(ru,"Get started","Первое подключение")).strong().size(19.0));ui.label(tr(ru,"Add the RunPod account API key in Settings to load your Pods.","Добавьте API-ключ аккаунта RunPod в настройках, чтобы загрузить список Pods."));if ui.add(style::primary(tr(ru,"Open settings","Открыть настройки"))).clicked(){self.section=4;}});}
  let idle=self.idle();
  style::card(ui).show(ui,|ui|{
   ui.horizontal(|ui|{ui.label(egui::RichText::new(tr(ru,"Connection","Подключение")).size(19.0).strong());ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui|{if ui.add_enabled(!self.balance_pending&&!self.key.is_empty(),egui::Button::new(tr(ru,"Refresh balance","Обновить баланс"))).clicked(){self.refresh_balance();}if ui.add_enabled(!self.pending&&!self.confirm_stop&&!self.confirm_bootstrap&&!self.key.is_empty(),egui::Button::new(tr(ru,"Refresh Pods","Обновить Pods"))).clicked(){self.refresh();}});});
   ui.add_space(4.0);
   ui.columns(2,|cols|{
    cols[0].label(egui::RichText::new(tr(ru,"Pod","Облачный Pod")).weak());
    let selected=self.pods.iter().find(|p|p.id==self.selected).map(|p|format!("{} | {}",p.name,p.status)).unwrap_or_else(||tr(ru,"Select a Pod","Выберите Pod").into());
    cols[0].add_enabled_ui(idle,|ui|{egui::ComboBox::from_id_salt("pod_select").width(ui.available_width()-10.0).selected_text(selected).show_ui(ui,|ui|{for p in &self.pods{ui.selectable_value(&mut self.selected,p.id.clone(),format!("{} | {} | ${:.3}/h",p.name,p.status,p.cost));}});});
    if self.pods.is_empty(){cols[0].label(egui::RichText::new(if self.pending{tr(ru,"Loading...","Загрузка...")}else{tr(ru,"No Pods loaded","Нет загруженных Pods")}).weak().small());}
    cols[1].label(egui::RichText::new(tr(ru,"Profile","Профиль туннелей")).weak());
    cols[1].add_enabled_ui(idle,|ui|{egui::ComboBox::from_id_salt("profile_select").width(ui.available_width()-10.0).selected_text(&self.settings.profiles[self.settings.selected].name).show_ui(ui,|ui|{for (i,p) in self.settings.profiles.iter().enumerate(){if ui.selectable_value(&mut self.settings.selected,i,&p.name).changed(){self.settings_dirty=true;}}});});
   });
   ui.add_space(6.0);
   ui.horizontal_wrapped(|ui|{
    let running=self.pods.iter().any(|p|p.id==self.selected&&p.status=="RUNNING");
    if ui.add_enabled(idle&&running,style::primary(tr(ru,"Connect","Подключиться"))).clicked(){self.wanted=true;self.attempt=0;self.epoch=self.epoch.wrapping_add(1);self.retry=Instant::now();}
    if ui.add_enabled(self.wanted||self.connecting||self.tunnel.is_some(),egui::Button::new(tr(ru,"Disconnect tunnels","Отключить туннели"))).clicked(){self.disconnect();}
    if ui.add_enabled(!self.pending&&!self.connecting&&!self.confirm_stop&&!self.confirm_bootstrap&&running,egui::Button::new(egui::RichText::new(tr(ru,"Stop Pod...","Остановить Pod…")).color(style::AMBER))).clicked(){self.confirm_stop=true;}
   });
   ui.label(egui::RichText::new(tr(ru,"Disconnecting tunnels does not stop cloud billing.","Отключение туннелей не останавливает оплату Pod.")).weak().small());
  });
  style::card(ui).show(ui,|ui|{
   ui.label(egui::RichText::new(tr(ru,"Tunnels","Туннели")).strong().size(19.0));
   ui.label(egui::RichText::new(tr(ru,"Local endpoints of the selected profile","Локальные адреса выбранного профиля")).weak().size(13.0));ui.separator();
   egui::Grid::new("tunnel_table").num_columns(5).spacing([14.0,12.0]).striped(true).show(ui,|ui|{
    for h in [tr(ru,"Service","Сервис"),tr(ru,"Status","Статус"),tr(ru,"Local address","Локальный адрес"),tr(ru,"Remote","Удалённый"),"URL"]{ui.label(egui::RichText::new(h).weak().small());}ui.end_row();
    for f in &self.settings.profiles[self.settings.selected].forwards{if f.enabled{
     ui.label(egui::RichText::new(&f.name).strong());
     let (label,color)=if let Some((_,ok))=self.health.iter().find(|(n,_)|n==&f.name){if *ok{(tr(ru,"Ready","Готов"),style::GREEN)}else{(tr(ru,"Not ready","Не готов"),style::AMBER)}}else if connected||self.connecting{(tr(ru,"Checking","Проверка"),style::AMBER)}else{(tr(ru,"Offline","Отключён"),ui.visuals().weak_text_color())};
     ui.horizontal(|ui|{let(r,_)=ui.allocate_exact_size(egui::vec2(9.0,9.0),egui::Sense::hover());ui.painter().circle_filled(r.center(),4.0,color);ui.colored_label(color,label);});
     ui.monospace(format!("127.0.0.1:{}",f.local));ui.monospace(f.remote.to_string());if ui.small_button(tr(ru,"Copy URL","Копировать")).clicked(){ui.ctx().copy_text(format!("http://127.0.0.1:{}",f.local));}ui.end_row();
    }}
   });
  });
  style::card(ui).show(ui,|ui|{
   ui.label(egui::RichText::new(tr(ru,"SSH setup","Настройка SSH")).strong().size(19.0));
   ui.label(egui::RichText::new(tr(ru,"Prepare containers without an SSH server using RunPod Exec.","Подготовка контейнеров без SSH-сервера через RunPod Exec.")).weak().size(13.0));
   if ui.add_enabled(idle&&!self.selected.is_empty(),egui::Button::new(tr(ru,"Configure SSH...","Настроить SSH…"))).clicked(){self.confirm_bootstrap=true;}
   egui::CollapsingHeader::new(tr(ru,"Advanced: gateway fallback","Дополнительно: резерв через Gateway")).show(ui,|ui|{ui.add_enabled(idle,egui::TextEdit::singleline(&mut self.gateway).hint_text(tr(ru,"Gateway username","Имя пользователя Gateway")));});
  });
  if self.confirm_bootstrap{ui.group(|ui|{ui.label(format!("Install/configure SSH on selected Pod {} via REST Exec? This modifies the container.",self.selected));if ui.button(tr(ru,"Confirm bootstrap","Подтвердить настройку")).clicked(){self.confirm_bootstrap=false;self.pending=true;let id=self.selected.clone();let api=self.key.clone();let k=self.settings.profiles[self.settings.selected].identity.clone();let tx=self.tx.clone();thread::spawn(move||{let _=tx.send(Event::Operation(Client::new(&api).and_then(|c|bootstrap::run_exec(&c,&id,&k)).map(|_|"Bootstrap complete. Verify direct host key before connecting.".into())));});}if ui.add_enabled(!self.gateway.trim().is_empty(),egui::Button::new(tr(ru,"Use gateway fallback","Резерв через Gateway"))).clicked(){self.confirm_bootstrap=false;self.pending=true;let g=self.gateway.clone();let k=self.settings.profiles[self.settings.selected].identity.clone();let tx=self.tx.clone();thread::spawn(move||{let _=tx.send(Event::Operation(bootstrap::run(&g,&k).map(|_|"Gateway completed. Verify direct host key.".into())));});}if ui.button(tr(ru,"Cancel","Отмена")).clicked(){self.confirm_bootstrap=false;}});}
  if self.confirm_stop{ui.group(|ui|{ui.colored_label(egui::Color32::YELLOW,format!("Stop {}? Container disk may be erased.",self.selected));if ui.button(tr(ru,"Confirm stop","Подтвердить остановку")).clicked(){self.confirm_stop=false;self.disconnect();self.pending=true;let id=self.selected.clone();let k=self.key.clone();let tx=self.tx.clone();thread::spawn(move||{let _=tx.send(Event::Operation(Client::new(&k).and_then(|c|c.stop(&id)).map(|_|"Stop request accepted. Verify refreshed status.".into())));});}if ui.button(tr(ru,"Cancel","Отмена")).clicked(){self.confirm_stop=false;}});}
 }
 fn profiles(&mut self,ui:&mut egui::Ui){let ru=self.settings.russian;
  style::title(ui,tr(ru,"Connection profiles","Профили подключения"),tr(ru,"Reusable named SSH port forwarding templates","Именованные шаблоны перенаправления портов"));let idle=self.idle();ui.add_enabled_ui(idle,|ui|{
   ui.horizontal(|ui|{if ui.button(tr(ru,"New","Создать")).clicked(){self.settings.profiles.push(Profile{name:"New profile".into(),identity:String::new(),forwards:vec![Forward::new("Service",18000,8000,"")]});self.settings.selected=self.settings.profiles.len()-1;self.settings_dirty=true;}if ui.button(tr(ru,"Clone","Клонировать")).clicked(){let mut p=self.settings.profiles[self.settings.selected].clone();p.name.push_str(" copy");self.settings.profiles.push(p);self.settings.selected=self.settings.profiles.len()-1;self.settings_dirty=true;}if ui.add_enabled(self.settings.profiles.len()>1,egui::Button::new(tr(ru,"Delete","Удалить"))).clicked(){self.settings.profiles.remove(self.settings.selected);self.settings.selected=0;self.settings_dirty=true;}});
   for (i,p) in self.settings.profiles.iter().enumerate(){if ui.selectable_value(&mut self.settings.selected,i,&p.name).changed(){self.settings_dirty=true;}}
   ui.separator();let p=&mut self.settings.profiles[self.settings.selected];
   ui.label(tr(ru,"Profile name","Название профиля"));self.settings_dirty|=ui.text_edit_singleline(&mut p.name).changed();
   egui::ComboBox::from_id_salt("key_select").selected_text(if p.identity.is_empty(){"System SSH agent"}else{&p.identity}).show_ui(ui,|ui|{self.settings_dirty|=ui.selectable_value(&mut p.identity,String::new(),"System SSH agent").changed();for k in &self.settings.keys{self.settings_dirty|=ui.selectable_value(&mut p.identity,k.clone(),k).changed();}});
   let mut remove=None;
   for(i,f)in p.forwards.iter_mut().enumerate(){ui.group(|ui|{ui.horizontal(|ui|{self.settings_dirty|=ui.checkbox(&mut f.enabled,tr(ru,"Enabled","Включён")).changed();self.settings_dirty|=ui.text_edit_singleline(&mut f.name).changed();if ui.small_button(tr(ru,"Remove","Удалить")).clicked(){remove=Some(i);}});ui.horizontal(|ui|{ui.label(tr(ru,"Local","Локальный"));self.settings_dirty|=ui.add(egui::DragValue::new(&mut f.local).range(1..=65535)).changed();ui.label(tr(ru,"Remote","Удалённый"));self.settings_dirty|=ui.add(egui::DragValue::new(&mut f.remote).range(1..=65535)).changed();});ui.horizontal(|ui|{ui.label(tr(ru,"Health path (empty = TCP)","Путь проверки (пусто = TCP)"));self.settings_dirty|=ui.text_edit_singleline(&mut f.health_path).changed();});});}
   if let Some(i)=remove{p.forwards.remove(i);self.settings_dirty=true;}
   if ui.button(tr(ru,"+ Add tunnel","+ Добавить туннель")).clicked(){p.forwards.push(Forward::new("Service",18002,8002,""));self.settings_dirty=true;}
   if let Err(e)=p.validate(){ui.colored_label(egui::Color32::YELLOW,e);}
  });
  if ui.button(tr(ru,"Save profiles","Сохранить профили")).clicked(){self.save();}
  ui.separator();ui.heading(tr(ru,"Profile exchange","Импорт и экспорт"));
  if ui.button(tr(ru,"Export selected JSON","Экспорт выбранного JSON")).clicked(){match profile::export_profile(&self.settings.profiles[self.settings.selected]){Ok(s)=>{self.profile_json=s.clone();ui.ctx().copy_text(s);},Err(e)=>self.note(e)}}
  ui.add(egui::TextEdit::multiline(&mut self.profile_json).desired_rows(5).hint_text("Profile JSON"));
  if ui.add_enabled(idle,egui::Button::new(tr(ru,"Import as new profile","Импортировать как новый профиль"))).clicked(){match profile::import_profile(&self.profile_json){Ok(p)=>{self.settings.profiles.push(p);self.settings.selected=self.settings.profiles.len()-1;self.save();},Err(e)=>self.note(e)}}
 }
 fn keys(&mut self,ui:&mut egui::Ui){let ru=self.settings.russian;
  style::title(ui,tr(ru,"SSH key vault","Хранилище SSH-ключей"),tr(ru,"Manage keys stored securely in Windows","Управление ключами, защищёнными Windows"));ui.label("Private keys are stored in the OS credential vault and loaded into the system SSH agent, not exported to disk.");
  let idle=self.idle();ui.add_enabled_ui(idle,|ui|{
   ui.label(tr(ru,"Key name","Имя ключа"));ui.text_edit_singleline(&mut self.key_name);ui.label(tr(ru,"Local OpenSSH private key path (matching .pub required)","Путь к приватному ключу OpenSSH (нужен .pub)"));ui.text_edit_singleline(&mut self.key_path);
   if ui.button(tr(ru,"Import key","Импорт ключа")).clicked(){if self.settings.keys.contains(&self.key_name){self.note("Key name already exists.");}else{match vault::import(&self.key_name,&self.key_path){Ok(())=>{self.settings.keys.push(self.key_name.clone());self.save();},Err(e)=>self.note(e)}}}
   for k in self.settings.keys.clone(){ui.horizontal(|ui|{ui.label(&k);if ui.button(tr(ru,"Copy public key","Копировать публичный ключ")).clicked(){match vault::public(&k){Ok(s)=>ui.ctx().copy_text(s),Err(e)=>self.note(e)}}if ui.button(tr(ru,"Delete saved key","Удалить ключ")).clicked(){match vault::delete(&k){Ok(())=>{self.settings.keys.retain(|v|v!=&k);for p in &mut self.settings.profiles{if p.identity==k{p.identity.clear();}}self.save();},Err(e)=>self.note(e)}}});}
  });ui.label("Deleting a vault entry does not remove a key already loaded in the SSH agent.");
 }
}
impl eframe::App for App{
 fn update(&mut self,ctx:&egui::Context,_:&mut eframe::Frame){
  self.events();let ru=self.settings.russian;
  #[cfg(windows)] {if !self.tray_attempted{self.tray_attempted=true;match tray::Tray::new(ctx.clone()){Ok(t)=>self.tray=Some(t),Err(e)=>self.note(format!("Tray unavailable: {e}"))}}let actions=self.tray.as_ref().map(|t|t.poll()).unwrap_or_default();for a in actions{match a{tray::Action::Show=>{ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));ctx.send_viewport_cmd(egui::ViewportCommand::Focus);},tray::Action::Disconnect=>self.disconnect(),tray::Action::Quit=>{self.disconnect();ctx.send_viewport_cmd(egui::ViewportCommand::Close);}}}}
  if !self.key.is_empty()&&Instant::now()>=self.next_refresh{self.next_refresh=Instant::now()+Duration::from_secs(60);if !self.pending&&!self.connecting&&!self.confirm_stop&&!self.confirm_bootstrap{self.refresh();}self.refresh_balance();}
  if self.last_theme!=Some(self.settings.dark){style::apply(ctx,self.settings.dark);self.last_theme=Some(self.settings.dark); }
  egui::SidePanel::left("nav").exact_width(218.0).resizable(false).frame(egui::Frame::new().fill(ctx.style().visuals.window_fill()).inner_margin(egui::Margin::same(16))).show(ctx,|ui|{
   ui.horizontal(|ui|{style::cube(ui,40.0);ui.vertical(|ui|{ui.label(egui::RichText::new("RunPod").strong().size(21.0));ui.label(egui::RichText::new("Tunnel Manager").size(14.0));});});
   ui.label(egui::RichText::new("v0.5.0").weak().small());ui.add_space(18.0);
   for (i,n) in [tr(ru,"Overview","Обзор"),tr(ru,"Profiles","Профили"),tr(ru,"SSH keys","SSH-ключи"),tr(ru,"Journal","Журнал"),tr(ru,"Settings","Настройки")].iter().enumerate(){
    let active=self.section==i;let label=egui::RichText::new(*n).size(16.0).color(if active{egui::Color32::WHITE}else{ui.visuals().text_color()});
    let button=egui::Button::new(label).fill(if active{style::PURPLE}else{ui.visuals().window_fill()}).stroke(egui::Stroke::NONE);
    if ui.add_sized([ui.available_width(),42.0],button).clicked(){self.section=i;}
   }
   ui.add_space(15.0);ui.separator();
   ui.label(egui::RichText::new(if self.wanted{tr(ru,"Session active","Сессия активна")}else{tr(ru,"No active tunnels","Нет активных туннелей")}).weak());
   #[cfg(windows)] if self.tray.is_some()&&ui.button(tr(ru,"Minimize to tray","Свернуть в трей")).clicked(){ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));}
   ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT),|ui|{ui.label(egui::RichText::new("RunPod REST API v2").weak().small());});
  });
  egui::TopBottomPanel::bottom("status").frame(egui::Frame::new().fill(ctx.style().visuals.window_fill()).inner_margin(egui::Margin::same(10))).show(ctx,|ui|{ui.horizontal_wrapped(|ui|{ui.label(egui::RichText::new(tr(ru,"Status:","Статус:")).weak());ui.label(&self.status);if self.settings_dirty{ui.colored_label(style::AMBER,tr(ru,"Unsaved settings","Настройки не сохранены"));}});});
  egui::CentralPanel::default().frame(egui::Frame::new().fill(ctx.style().visuals.panel_fill).inner_margin(egui::Margin::same(20))).show(ctx,|ui|{egui::ScrollArea::vertical().show(ui,|ui|match self.section{0=>self.dashboard(ui),1=>self.profiles(ui),2=>self.keys(ui),3=>{ui.heading(tr(ru,"Event journal","Журнал событий"));for s in &self.logs{ui.label(s);}if ui.button(tr(ru,"Clear","Очистить")).clicked(){self.logs.clear();}},_=>{style::title(ui,tr(ru,"Settings","Настройки"),tr(ru,"Account credentials and appearance","Доступ к аккаунту и внешний вид"));ui.label(tr(ru,"RunPod account API key","API-ключ аккаунта RunPod"));ui.add_enabled(self.idle(),egui::TextEdit::singleline(&mut *self.key).password(true));if ui.button(tr(ru,"Save API key","Сохранить API-ключ")).clicked(){match keyring::Entry::new("RunPodTunnelManager","api").and_then(|e|e.set_password(&self.key)){Ok(())=>self.note("API credential saved."),Err(_)=>self.note("Cannot save API credential.")}}if ui.checkbox(&mut self.settings.russian,"Русский интерфейс").changed(){self.settings_dirty=true;}if ui.checkbox(&mut self.settings.dark,tr(ru,"Dark theme","Тёмная тема")).changed(){self.settings_dirty=true;}if ui.button(tr(ru,"Save settings","Сохранить настройки")).clicked(){self.save();}}});});
  ctx.request_repaint_after(Duration::from_millis(250));
 }
}
fn tr<'a>(ru:bool,en:&'a str,rus:&'a str)->&'a str{if ru{rus}else{en}}
fn main()->eframe::Result<()>{eframe::run_native("RunPod Tunnel Manager",eframe::NativeOptions{viewport:egui::ViewportBuilder::default().with_inner_size([1220.0,860.0]).with_min_inner_size([1000.0,650.0]).with_icon(style::icon()),..Default::default()},Box::new(|cc|{style::fonts(&cc.egui_ctx);Ok(Box::new(App::new()))}))}
