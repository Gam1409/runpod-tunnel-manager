#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]
mod api;
mod tunnel;
use eframe::egui;
use std::{sync::mpsc::{self, Receiver}, thread, time::{Duration, Instant}};
use zeroize::Zeroizing;
use api::{Client, Pod};
use tunnel::Tunnel;

enum Event { Pods(Result<Vec<Pod>, String>), Health(bool,bool), Stop(Result<(),String>) }
struct App {
    key: Zeroizing<String>, pods: Vec<Pod>, selected: String, identity: String,
    status: String, tunnel: Option<Tunnel>, wanted: bool, retry: Instant,
    failures: u32, health_at: Instant, pending: bool, health_pending: bool,
    rx: Receiver<Event>, tx: mpsc::Sender<Event>, confirm_stop: bool,
}
impl App {
    fn new() -> Self {
        let (tx,rx)=mpsc::channel();
        let key=keyring::Entry::new("RunPodTunnelManager","api").ok()
            .and_then(|e|e.get_password().ok()).unwrap_or_default();
        Self { key:Zeroizing::new(key), pods:vec![], selected:String::new(), identity:String::new(),
            status:"Enter RunPod API key and refresh.".into(), tunnel:None, wanted:false,
            retry:Instant::now(), failures:0, health_at:Instant::now(), pending:false,
            health_pending:false, rx,tx,confirm_stop:false }
    }
    fn refresh(&mut self) {
        if self.pending {return}
        self.pending=true;
        let key=self.key.clone(); let tx=self.tx.clone();
        thread::spawn(move || { let _=tx.send(Event::Pods(Client::new(&key).and_then(|c|c.pods()))); });
    }
    fn disconnect(&mut self) {
        self.wanted=false; self.tunnel.take(); self.status="Tunnel disconnected; Pod may still be billed.".into();
    }
    fn connect(&mut self) {
        let Some(p)=self.pods.iter().find(|p|p.id==self.selected) else {self.status="Select a Pod.".into();return};
        match Tunnel::open(p,&self.identity) {
            Ok(t)=>{self.tunnel=Some(t); self.status="SSH starting; awaiting service health.".into(); self.health_at=Instant::now();}
            Err(e)=>{self.status=e; self.schedule_retry();}
        }
    }
    fn schedule_retry(&mut self) {
        self.failures+=1;
        if self.failures>=5 {self.wanted=false;return}
        self.retry=Instant::now()+Duration::from_secs(2u64.pow(self.failures));
    }
}
impl eframe::App for App {
    fn update(&mut self, ctx:&egui::Context, _: &mut eframe::Frame) {
        while let Ok(event)=self.rx.try_recv() {
            match event {
                Event::Pods(r)=>{self.pending=false;match r {Ok(p)=>{self.pods=p;self.status="Pod list refreshed.".into();},Err(e)=>self.status=e}},
                Event::Health(a,b)=>{self.health_pending=false;if self.tunnel.is_some(){self.status=format!("LLM: {} | Embeddings: {}",if a{"ready"}else{"not ready"},if b{"ready"}else{"not ready"});if a&&b{self.failures=0;}}},
                Event::Stop(r)=>{self.pending=false;self.status=match r{Ok(())=>"Stop accepted; refresh to confirm status.".into(),Err(e)=>e};self.refresh();}
            }
        }
        if let Some(t)=self.tunnel.as_mut() {
            if !t.alive() {self.tunnel.take();self.status="SSH exited. Check host key, mapping and authentication.".into();self.schedule_retry();}
        }
        if self.wanted&&self.tunnel.is_none()&&Instant::now()>=self.retry {self.connect();}
        if self.tunnel.is_some()&&!self.health_pending&&Instant::now()>=self.health_at {
            self.health_pending=true;self.health_at=Instant::now()+Duration::from_secs(5);
            let tx=self.tx.clone();thread::spawn(move||{let _=tx.send(Event::Health(tunnel::health(18000),tunnel::health(18001)));});
        }
        egui::CentralPanel::default().show(ctx,|ui|{
            ui.heading("RunPod Tunnel Manager");
            ui.label("RunPod API key");
            ui.add(egui::TextEdit::singleline(&mut *self.key).password(true));
            ui.horizontal(|ui|{
                if ui.button("Save to credential vault").clicked(){
                    self.status=keyring::Entry::new("RunPodTunnelManager","api").and_then(|e|e.set_password(&self.key)).map(|_|"Credential saved.".into()).unwrap_or_else(|_|"Credential vault unavailable.".into());
                }
                if ui.add_enabled(!self.pending,egui::Button::new("Refresh Pods")).clicked(){self.refresh();}
            });
            ui.separator();
            for p in &self.pods {
                ui.add_enabled_ui(!self.wanted, |ui| {ui.radio_value(&mut self.selected,p.id.clone(),format!("{} | {} | ${:.3}/h",p.name,p.status,p.cost));});
            }
            ui.label("SSH private key path (optional, local only)");
            ui.add_enabled(!self.wanted,egui::TextEdit::singleline(&mut self.identity));
            ui.label("LLM: http://127.0.0.1:18000/v1");
            ui.label("Embeddings: http://127.0.0.1:18001");
            ui.horizontal(|ui|{
                if ui.add_enabled(!self.wanted,egui::Button::new("Connect")).clicked(){self.wanted=true;self.failures=0;self.retry=Instant::now();}
                if ui.button("Disconnect tunnels").clicked(){self.disconnect();}
                if ui.add_enabled(!self.selected.is_empty()&&!self.pending,egui::Button::new("Stop Pod...")).clicked(){self.confirm_stop=true;}
            });
            ui.separator();ui.label(&self.status);
            ui.label("Disconnecting SSH does NOT stop GPU billing.");
            if self.confirm_stop {
                ui.group(|ui|{
                    ui.label("Stop selected Pod? Container disk may be erased.");
                    if ui.button("Confirm stop").clicked(){
                        self.confirm_stop=false;self.disconnect();self.pending=true;
                        let key=self.key.clone();let id=self.selected.clone();let tx=self.tx.clone();
                        thread::spawn(move||{let _=tx.send(Event::Stop(Client::new(&key).and_then(|c|c.stop(&id))));});
                    }
                    if ui.button("Cancel").clicked(){self.confirm_stop=false;}
                });
            }
        });
        ctx.request_repaint_after(Duration::from_millis(250));
    }
}
fn main()->eframe::Result<()> {
    eframe::run_native("RunPod Tunnel Manager",eframe::NativeOptions::default(),Box::new(|_|Ok(Box::new(App::new()))))
}
