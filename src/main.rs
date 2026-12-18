#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]
mod api;
mod bootstrap;
mod i18n;
mod job;
mod journal;
mod profile;
mod remote;
mod style;
mod tray;
mod tunnel;
mod vault;
use api::{Client, Pod};
use eframe::egui;
use i18n::{tr, Language};
use profile::{Forward, Profile, Settings};
use std::{
    sync::mpsc::{self, Receiver, Sender},
    thread,
    time::{Duration, Instant},
};
use tunnel::{HostTrust, Tunnel};
use zeroize::Zeroizing;
enum Event {
    Pods(Result<Vec<Pod>, String>),
    Connected(u64, Result<Tunnel, String>),
    Health(u64, Vec<(String, bool)>),
    Operation(Result<String, String>),
    SshConfigured(Result<(), String>),
    Started(Result<Pod, String>),
    Balance(Result<f64, String>),
    Agent(Result<bool, String>),
    KeyTest(Result<String, String>),
    ApiCheck(Result<(usize, bool), String>),
    HostApproval(u64, HostTrust),
    HostNotice(u64, String),
}
struct App {
    remote: remote::Remote,
    ssh_setup: Option<(&'static str, String, usize)>,
    settings: Settings,
    key: Zeroizing<String>,
    pods: Vec<Pod>,
    selected: String,
    section: usize,
    tunnel: Option<Tunnel>,
    wanted: bool,
    epoch: u64,
    retry: Instant,
    attempt: u32,
    connecting: bool,
    pending: bool,
    health_pending: bool,
    health_at: Instant,
    health: Vec<(String, bool)>,
    tx: Sender<Event>,
    rx: Receiver<Event>,
    logs: Vec<journal::Entry>,
    status: String,
    log_query: String,
    log_level: usize,
    key_name: String,
    key_path: String,
    key_paste: Zeroizing<String>,
    paste_mode: bool,
    key_feedback: Option<(bool, String)>,
    agent_pending: bool,
    api_check_pending: bool,
    api_feedback: Option<(bool, String)>,
    agent_status: Option<(bool, String)>,
    key_cache: std::collections::HashMap<String, Result<vault::KeyInfo, String>>,
    delete_key: Option<String>,
    confirm_stop: bool,
    confirm_bootstrap: bool,
    confirm_start: bool,
    new_tunnel: Option<Forward>,
    host_approval: Option<HostTrust>,
    balance: Option<f64>,
    balance_pending: bool,
    settings_dirty: bool,
    pods_loaded: bool,
    last_theme: Option<bool>,
    profile_json: String,
    next_refresh: Instant,
    #[cfg(windows)]
    tray: Option<tray::Tray>,
    #[cfg(windows)]
    tray_attempted: bool,
}
impl App {
    fn new() -> Self {
        let mut logs = vec![];
        let settings = Settings::load().unwrap_or_else(|e| {
            logs.push(journal::Entry::new(
                format!("Settings: {e}"),
                journal::Level::Warning,
            ));
            Settings::default()
        });
        let key = keyring::Entry::new("RunPodTunnelManager", "api")
            .ok()
            .and_then(|e| e.get_password().ok())
            .unwrap_or_default();
        Self::with_settings(settings, key, logs)
    }
    fn with_settings(settings: Settings, key: String, logs: Vec<journal::Entry>) -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            remote: remote::Remote::new(),
            ssh_setup: None,
            settings,
            key: Zeroizing::new(key),
            pods: vec![],
            selected: String::new(),
            section: 0,
            tunnel: None,
            wanted: false,
            epoch: 0,
            retry: Instant::now(),
            attempt: 0,
            connecting: false,
            pending: false,
            health_pending: false,
            health_at: Instant::now(),
            health: vec![],
            tx,
            rx,
            logs,
            status: "Ready. Refresh Pods to begin.".into(),
            log_query: String::new(),
            log_level: 0,
            key_name: String::new(),
            key_path: String::new(),
            key_paste: Zeroizing::new(String::new()),
            paste_mode: false,
            key_feedback: None,
            agent_pending: false,
            api_check_pending: false,
            api_feedback: None,
            agent_status: None,
            key_cache: std::collections::HashMap::new(),
            delete_key: None,
            confirm_stop: false,
            confirm_bootstrap: false,
            confirm_start: false,
            new_tunnel: None,
            host_approval: None,
            balance: None,
            balance_pending: false,
            settings_dirty: false,
            pods_loaded: false,
            last_theme: None,
            profile_json: String::new(),
            next_refresh: Instant::now(),
            #[cfg(windows)]
            tray: None,
            #[cfg(windows)]
            tray_attempted: false,
        }
    }
    fn note(&mut self, s: impl Into<String>) {
        let s = s.into();
        let level = journal::classify(&s);
        if self.logs.len() >= 500 {
            self.logs.remove(0);
        }
        self.logs.push(journal::Entry::new(s.clone(), level));
        self.status = s;
    }
    fn save(&mut self) {
        match self.settings.save() {
            Ok(()) => {
                self.settings_dirty = false;
                self.note("Settings saved.");
            }
            Err(e) => self.note(e),
        }
    }
    fn refresh(&mut self) {
        if self.pending {
            return;
        }
        self.pending = true;
        let key = self.key.clone();
        let tx = self.tx.clone();
        thread::spawn(move || {
            let _ = tx.send(Event::Pods(Client::new(&key).and_then(|c| c.pods())));
        });
    }
    fn refresh_balance(&mut self) {
        if self.balance_pending {
            return;
        }
        self.balance_pending = true;
        let key = self.key.clone();
        let tx = self.tx.clone();
        thread::spawn(move || {
            let _ = tx.send(Event::Balance(Client::new(&key).and_then(|c| c.balance())));
        });
    }
    fn request_connection(&mut self) {
        self.ssh_setup = None;
        self.remote.issue = None;
        self.wanted = true;
        self.attempt = 0;
        self.epoch = self.epoch.wrapping_add(1);
        self.retry = Instant::now();
    }
    fn disconnect(&mut self) {
        self.wanted = false;
        self.host_approval = None;
        self.epoch = self.epoch.wrapping_add(1);
        self.tunnel.take();
        self.health.clear();
        self.note("Disconnected. GPU billing is not stopped.");
    }
    fn retry(&mut self) {
        self.attempt += 1;
        if self.attempt >= 5 {
            self.wanted = false;
            self.note("Retry limit reached. Inspect the journal.");
        } else {
            self.retry = Instant::now() + Duration::from_secs(2u64.pow(self.attempt));
        }
    }
    fn connect(&mut self) {
        let profile = self.settings.profiles[self.settings.selected].clone();
        if let Err(e) = profile.validate() {
            self.wanted = false;
            self.note(e);
            return;
        }
        let key = self.key.clone();
        let id = self.selected.clone();
        let tx = self.tx.clone();
        let epoch = self.epoch;
        let approved = self
            .settings
            .trusted_hosts
            .iter()
            .find(|h| h.pod_id == id)
            .cloned();
        self.connecting = true;
        self.note("Resolving fresh Pod address...");
        thread::spawn(move || {
            let result = (|| {
                let client = Client::new(&key)?;
                let p = client.pod(&id)?;
                if p.id != id || p.status != "RUNNING" {
                    return Err("Pod must already be running".into());
                }
                let trust = match HostTrust::fetch(&client, &p) {
                    Ok(candidate) => {
                        if approved.as_ref() != Some(&candidate) {
                            let _ = tx.send(Event::HostApproval(epoch, candidate));
                            return Ok(None);
                        }
                        Some(candidate)
                    }
                    Err(e) => {
                        if let Some(old) = approved {
                            if !old.matches_endpoint(&p) {
                                return Err(format!(
                                    "SSH endpoint changed; cannot verify new host key: {e}"
                                ));
                            }
                            let _=tx.send(Event::HostNotice(epoch,format!("RunPod Exec host-key refresh unavailable; using existing approved pin: {e}")));
                            Some(old)
                        } else {
                            let _=tx.send(Event::HostNotice(epoch,format!("Cannot verify SSH host key through RunPod Exec: {e}. Using strict system known_hosts.")));
                            None
                        }
                    }
                };
                let public = if !profile.identity.is_empty() {
                    Some(vault::add_to_agent(&profile.identity)?)
                } else {
                    None
                };
                Tunnel::open(&p, &profile, public.as_deref(), trust.as_ref()).map(Some)
            })();
            match result {
                Ok(None) => {}
                Ok(Some(t)) => {
                    let _ = tx.send(Event::Connected(epoch, Ok(t)));
                }
                Err(e) => {
                    let _ = tx.send(Event::Connected(epoch, Err(e)));
                }
            }
        });
    }
    fn idle(&self) -> bool {
        !self.wanted
            && !self.connecting
            && !self.pending
            && !self.confirm_stop
            && !self.confirm_bootstrap
            && !self.confirm_start
            && !self.agent_pending
            && !self.api_check_pending
            && self.delete_key.is_none()
            && self.new_tunnel.is_none()
            && self.host_approval.is_none()
    }
    fn events(&mut self) {
        while let Ok(e) = self.rx.try_recv() {
            match e {
                Event::Pods(r) => {
                    if r.is_err() {
                        self.remote.issue = Some("refresh");
                    } else if self.remote.issue == Some("refresh") {
                        self.remote.issue = None;
                    }
                    self.pending = false;
                    match r {
                        Ok(p) => {
                            self.pods_loaded = true;
                            self.pods = p;
                            if !self.wanted
                                && !self.connecting
                                && !self.confirm_stop
                                && !self.confirm_bootstrap
                                && !self.confirm_start
                                && self.host_approval.is_none()
                                && !self.pods.iter().any(|p| p.id == self.selected)
                            {
                                self.selected =
                                    self.pods.first().map(|p| p.id.clone()).unwrap_or_default();
                            }
                            if !self.logs.iter().any(|e| e.message == "Pod list refreshed.") {
                                self.note("Pod list refreshed.");
                            }
                        }
                        Err(e) => self.note(e),
                    }
                }
                Event::Balance(r) => {
                    self.balance_pending = false;
                    match r {
                        Ok(v) => self.balance = Some(v),
                        Err(e) => {
                            self.balance = None;
                            self.note(e);
                        }
                    }
                }
                Event::HostApproval(epoch, h) => {
                    self.connecting = false;
                    if epoch == self.epoch && self.wanted && h.pod_id == self.selected {
                        self.host_approval = Some(h);
                        self.wanted = false;
                    }
                }
                Event::HostNotice(epoch, msg) => {
                    if epoch == self.epoch {
                        self.note(msg);
                    }
                }
                Event::Connected(epoch, r) => {
                    self.connecting = false;
                    if epoch == self.epoch && self.wanted {
                        match r {
                            Ok(t) => {
                                self.remote.issue = None;
                                self.tunnel = Some(t);
                                self.health_at = Instant::now();
                                self.note("SSH process started. Checking services...");
                            }
                            Err(e) => {
                                self.remote.issue = Some("ssh");
                                let permanent = tunnel::is_host_key_error(&e)
                                    || tunnel::is_config_error(&e)
                                    || e.contains("cannot verify new host key");
                                self.note(e);
                                if permanent {
                                    self.wanted = false;
                                } else {
                                    self.retry();
                                }
                            }
                        }
                    }
                }
                Event::Health(epoch, h) => {
                    self.health_pending = false;
                    if epoch == self.epoch && self.tunnel.is_some() {
                        if h.iter().all(|(_, ok)| *ok) {
                            self.attempt = 0;
                        }
                        self.health = h;
                    }
                }
                Event::Started(r) => {
                    self.remote.issue = r.as_ref().err().map(|_| "start");
                    self.pending = false;
                    match r {
                        Ok(p) => {
                            let status = p.status.clone();
                            if let Some(row) = self.pods.iter_mut().find(|row| row.id == p.id) {
                                *row = p;
                            } else {
                                self.pods.push(p);
                            }
                            self.note(format!("Start request accepted. Pod status: {status}"));
                        }
                        Err(e) => self.note(e),
                    }
                    self.next_refresh = Instant::now() + Duration::from_secs(3);
                    self.refresh();
                    self.refresh_balance();
                }
                Event::ApiCheck(r) => {
                    self.api_check_pending = false;
                    let ru = self.settings.language();
                    let (ok, msg) = match r {
                        Ok((count, billing)) => (
                            true,
                            format!(
                                "{}: {count}. {}",
                                tr(ru, "Pods accessible", "Доступ к Pods подтверждён"),
                                if billing {
                                    tr(ru, "Balance available.", "Баланс доступен.")
                                } else {
                                    tr(
                                        ru,
                                        "Balance unavailable; check billing permissions.",
                                        "Баланс недоступен: проверьте права billing:read.",
                                    )
                                }
                            ),
                        ),
                        Err(e) => (false, journal::localized(&e, ru).to_owned()),
                    };
                    self.api_feedback = Some((ok, msg.clone()));
                    self.note(msg);
                }
                Event::Agent(r) => {
                    self.agent_pending = false;
                    let (ok, msg) = match r {
                        Ok(true) => (true, "SSH agent is running and has keys".to_owned()),
                        Ok(false) => (true, "SSH agent is running, no keys loaded".to_owned()),
                        Err(e) => (false, e),
                    };
                    self.agent_status = Some((ok, msg.clone()));
                    self.note(msg);
                }
                Event::KeyTest(r) => {
                    self.agent_pending = false;
                    let (ok, msg) = match r {
                        Ok(_) => (true, "Selected key loaded into SSH agent".to_owned()),
                        Err(e) => (false, e),
                    };
                    self.agent_status = Some((ok, msg.clone()));
                    self.note(msg);
                }
                Event::SshConfigured(result) => {
                    self.pending = false;
                    if let Some((status, _, _)) = &mut self.ssh_setup {
                        *status = if result.is_ok() {
                            "done"
                        } else {
                            "unconfirmed"
                        };
                    }
                    match result {
                        Ok(()) => self
                            .note("Bootstrap complete. Verify direct host key before connecting."),
                        Err(error) => self.note(error),
                    }
                    self.refresh();
                }
                Event::Operation(r) => {
                    self.remote.issue = r.as_ref().err().map(|_| "operation");
                    self.pending = false;
                    match r {
                        Ok(s) => self.note(s),
                        Err(e) => self.note(e),
                    }
                    self.refresh();
                }
            }
        }
        let error = self
            .tunnel
            .as_mut()
            .and_then(|t| if t.alive() { None } else { Some(t.error()) });
        if let Some(e) = error {
            self.remote.issue = Some("ssh");
            self.tunnel.take();
            self.health.clear();
            let trust_error = tunnel::is_host_key_error(&e);
            self.note(e);
            if trust_error {
                self.wanted = false;
                self.note("Host key verification failed. Automatic reconnect paused; verify the host key before reconnecting.");
            } else if tunnel::is_config_error(&self.status) {
                self.wanted = false;
                self.note("SSH configuration access failed. Automatic reconnect paused.");
            } else {
                self.retry();
            }
        }
        if self.wanted
            && self.tunnel.is_none()
            && !self.connecting
            && !self.pending
            && !self.confirm_stop
            && !self.confirm_bootstrap
            && !self.confirm_start
            && self.host_approval.is_none()
            && Instant::now() >= self.retry
        {
            self.connect();
        }
        if self.tunnel.is_some() && !self.health_pending && Instant::now() >= self.health_at {
            self.health_pending = true;
            self.health_at = Instant::now() + Duration::from_secs(5);
            let epoch = self.epoch;
            let tx = self.tx.clone();
            let forwards = self.settings.profiles[self.settings.selected]
                .forwards
                .clone();
            thread::spawn(move || {
                let h = forwards
                    .iter()
                    .filter(|f| f.enabled)
                    .map(|f| (f.name.clone(), tunnel::health(f)))
                    .collect();
                let _ = tx.send(Event::Health(epoch, h));
            });
        }
    }
    fn dashboard(&mut self, ui: &mut egui::Ui) {
        let ru = self.settings.language();

        let total: f64 = self
            .pods
            .iter()
            .filter(|p| p.status == "RUNNING")
            .map(|p| p.cost)
            .sum::<f64>()
            .max(0.0);
        let balance = self
            .balance
            .map(|b| format!("${b:.2}"))
            .unwrap_or_else(|| tr(ru, "Not loaded", "Нет данных").into());
        let cost = if self.pods_loaded {
            format!("${total:.2}")
        } else {
            tr(ru, "Not loaded", "Нет данных").into()
        };
        let hours = match self.balance {
            Some(b) if total > 0.0 => format!(
                "~{:.1} {}",
                (b / total).max(0.0),
                tr(ru, "h, compute only", "ч, без хранения")
            ),
            _ => tr(ru, "Compute only", "Только вычисления").into(),
        };
        let connected = self.tunnel.is_some();
        let ready = self.health.iter().filter(|(_, ok)| *ok).count();
        let count = self.settings.profiles[self.settings.selected]
            .forwards
            .iter()
            .filter(|f| f.enabled)
            .count();
        let state = if connected {
            tr(ru, "SSH active", "SSH активен")
        } else if self.connecting || self.wanted {
            tr(ru, "Connecting", "Подключение")
        } else {
            tr(ru, "Disconnected", "Отключено")
        };
        let ready_text = format!(
            "{ready}/{count} {}",
            tr(ru, "checks passed", "проверок пройдено")
        );
        let metric_items = [
            (
                tr(ru, "Account balance", "Баланс аккаунта"),
                balance.as_str(),
                tr(ru, "RunPod prepaid", "RunPod, предоплата"),
            ),
            (
                tr(ru, "Compute / hour", "Расходы в час"),
                cost.as_str(),
                hours.as_str(),
            ),
            (
                tr(ru, "Connection", "Подключение"),
                state,
                ready_text.as_str(),
            ),
        ];
        if ui.available_width() >= 780.0 {
            ui.columns(3, |cols| {
                for (col, (label, value, detail)) in cols.iter_mut().zip(metric_items) {
                    style::metric(col, label, value, detail);
                }
            });
        } else {
            for (label, value, detail) in metric_items {
                style::metric(ui, label, value, detail);
            }
        }
        if self.balance.is_some_and(|b| b < 2.0) {
            ui.colored_label(
                style::AMBER,
                tr(
                    ru,
                    "Low balance: check running Pods.",
                    "Низкий баланс: проверьте активные Pods.",
                ),
            );
        }
        if self.key.trim().is_empty() {
            style::full_card(ui, |ui| {
                ui.label(
                    egui::RichText::new(tr(ru, "Get started", "Первое подключение"))
                        .strong()
                        .size(19.0),
                );
                ui.label(tr(
                    ru,
                    "Add the RunPod account API key in Settings to load your Pods.",
                    "Добавьте API-ключ аккаунта RunPod в настройках, чтобы загрузить список Pods.",
                ));
                if ui
                    .add(style::primary(tr(ru, "Open settings", "Открыть настройки")))
                    .clicked()
                {
                    self.section = 4;
                }
            });
        }
        let idle = self.idle();
        style::full_card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    egui::RichText::new(tr(ru, "Connection", "Подключение"))
                        .size(19.0)
                        .strong(),
                );
                if ui
                    .add_enabled(
                        !self.balance_pending && !self.key.is_empty(),
                        egui::Button::new(tr(ru, "Refresh balance", "Обновить баланс")),
                    )
                    .clicked()
                {
                    self.refresh_balance();
                }
                if ui
                    .add_enabled(
                        !self.pending
                            && !self.confirm_stop
                            && !self.confirm_bootstrap
                            && !self.confirm_start
                            && !self.key.is_empty(),
                        egui::Button::new(tr(ru, "Refresh Pods", "Обновить Pods")),
                    )
                    .clicked()
                {
                    self.refresh();
                }
            });
            ui.add_space(4.0);
            ui.columns(2, |cols| {
                cols[0].label(egui::RichText::new(tr(ru, "Pod", "Облачный Pod")).weak());
                let selected = self
                    .pods
                    .iter()
                    .find(|p| p.id == self.selected)
                    .map(|p| format!("{} | {}", p.name, p.status))
                    .unwrap_or_else(|| tr(ru, "Select a Pod", "Выберите Pod").into());
                cols[0].add_enabled_ui(idle, |ui| {
                    egui::ComboBox::from_id_salt("pod_select")
                        .width((ui.available_width() - 18.0).max(0.0))
                        .truncate()
                        .selected_text(selected)
                        .show_ui(ui, |ui| {
                            for p in &self.pods {
                                ui.selectable_value(
                                    &mut self.selected,
                                    p.id.clone(),
                                    format!("{} | {} | ${:.3}/h", p.name, p.status, p.cost),
                                );
                            }
                        });
                });
                if self.pods.is_empty() {
                    cols[0].label(
                        egui::RichText::new(if self.pending {
                            tr(ru, "Loading...", "Загрузка...")
                        } else {
                            tr(ru, "No Pods loaded", "Нет загруженных Pods")
                        })
                        .weak()
                        .small(),
                    );
                }
                cols[1].label(egui::RichText::new(tr(ru, "Profile", "Профиль туннелей")).weak());
                cols[1].add_enabled_ui(idle, |ui| {
                    egui::ComboBox::from_id_salt("profile_select")
                        .width((ui.available_width() - 18.0).max(0.0))
                        .truncate()
                        .selected_text(&self.settings.profiles[self.settings.selected].name)
                        .show_ui(ui, |ui| {
                            for (i, p) in self.settings.profiles.iter().enumerate() {
                                if ui
                                    .selectable_value(&mut self.settings.selected, i, &p.name)
                                    .changed()
                                {
                                    self.settings_dirty = true;
                                }
                            }
                        });
                });
            });
            ui.add_space(2.0);
            ui.horizontal_wrapped(|ui| {
                let running = self
                    .pods
                    .iter()
                    .any(|p| p.id == self.selected && p.status == "RUNNING");
                let exited = self
                    .pods
                    .iter()
                    .any(|p| p.id == self.selected && p.status == "EXITED");
                let can_start = self
                    .pods
                    .iter()
                    .any(|p| p.id == self.selected && p.can_start());
                if exited {
                    if ui
                        .add_enabled(
                            idle && can_start && !self.key.is_empty(),
                            style::primary(tr(ru, "Start Pod...", "Запустить Pod…")),
                        )
                        .on_hover_text(tr(
                            ru,
                            "Start existing Pod. Compute billing resumes.",
                            "Запуск существующего Pod возобновит оплату вычислений.",
                        ))
                        .clicked()
                    {
                        self.confirm_start = true;
                    }
                } else if ui
                    .add_enabled(
                        idle && running,
                        style::primary(tr(ru, "Connect", "Подключиться")),
                    )
                    .clicked()
                {
                    self.request_connection();
                }
                if ui
                    .add_enabled(
                        self.wanted || self.connecting || self.tunnel.is_some(),
                        egui::Button::new(tr(ru, "Disconnect tunnels", "Отключить туннели")),
                    )
                    .clicked()
                {
                    self.disconnect();
                }
                if ui
                    .add_enabled(
                        !self.pending
                            && !self.connecting
                            && !self.confirm_stop
                            && !self.confirm_bootstrap
                            && !self.confirm_start
                            && self.host_approval.is_none()
                            && running,
                        style::danger(tr(ru, "Stop Pod...", "Остановить Pod…")),
                    )
                    .clicked()
                {
                    self.confirm_stop = true;
                }
            });
            if let Some(p) = self.pods.iter().find(|p| p.id == self.selected) {
                if matches!(p.status.as_str(), "STARTING" | "PROVISIONING") {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(tr(
                            ru,
                            "Pod is starting. Connect when it is running.",
                            "Pod запускается. Подключение будет доступно после перехода в RUNNING.",
                        ));
                    });
                }
                if p.status == "EXITED" && !p.can_start() {
                    ui.label(tr(
                        ru,
                        "RunPod does not currently allow this Pod to start.",
                        "RunPod сейчас не разрешает запуск этого Pod.",
                    ));
                }
            }
            ui.label(
                egui::RichText::new(tr(
                    ru,
                    "Disconnecting tunnels does not stop cloud billing.",
                    "Отключение туннелей не останавливает оплату Pod.",
                ))
                .weak()
                .small(),
            );
        });
        style::full_card(ui, |ui| {
            let id = ui.make_persistent_id("dashboard_tunnels");
            let state = egui::collapsing_header::CollapsingState::load_with_default_open(
                ui.ctx(),
                id,
                false,
            );
            let (_toggle, header, _body) = state
                .show_header(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            egui::RichText::new(tr(ru, "Tunnels", "Туннели"))
                                .strong()
                                .size(18.0),
                        );
                        ui.label(
                            egui::RichText::new(format!(
                                "{ready}/{count} {}",
                                tr(ru, "Ready", "Готов")
                            ))
                            .weak()
                            .small(),
                        );
                        ui.add_enabled(
                            idle,
                            egui::Button::new(tr(ru, "+ Add tunnel", "+ Добавить туннель")),
                        )
                        .clicked()
                    })
                    .inner
                })
                .body_unindented(|ui| {
                    ui.add_space(6.0);
                    let forwards = &self.settings.profiles[self.settings.selected].forwards;
                    for f in forwards {
                        let (label, color) = if !f.enabled {
                            (
                                tr(ru, "Disabled", "Выключен"),
                                ui.visuals().weak_text_color(),
                            )
                        } else if let Some((_, ok)) = self.health.iter().find(|(n, _)| n == &f.name)
                        {
                            if *ok {
                                (tr(ru, "Ready", "Готов"), style::GREEN)
                            } else {
                                (tr(ru, "Not ready", "Не готов"), style::AMBER)
                            }
                        } else if connected || self.connecting {
                            (tr(ru, "Checking", "Проверка"), style::AMBER)
                        } else {
                            (
                                tr(ru, "Offline", "Отключён"),
                                ui.visuals().weak_text_color(),
                            )
                        };
                        ui.separator();
                        ui.add(egui::Label::new(egui::RichText::new(&f.name).strong()).wrap());
                        ui.horizontal_wrapped(|ui| {
                            ui.colored_label(color, label);
                            ui.monospace(format!("127.0.0.1:{} → {}", f.local, f.remote));
                            if ui
                                .add_enabled(
                                    f.enabled,
                                    egui::Button::new(tr(ru, "Copy URL", "Копировать")).small(),
                                )
                                .clicked()
                            {
                                ui.ctx().copy_text(format!("http://127.0.0.1:{}", f.local));
                            }
                        });
                    }
                    if forwards.is_empty() {
                        ui.label(tr(ru, "No active tunnels", "Нет активных туннелей"));
                    }
                });
            if header.inner {
                let p = &self.settings.profiles[self.settings.selected];
                let free = (18000_u16..=65535)
                    .find(|port| !p.forwards.iter().any(|f| f.local == *port))
                    .unwrap_or(18000);
                self.new_tunnel = Some(Forward::new("", free, 8000, ""));
            }
        });
        style::full_card(ui, |ui| {
            egui::CollapsingHeader::new(tr(
                ru,
                "Advanced SSH setup",
                "Дополнительно: настройка SSH",
            ))
            .show(ui, |ui| {
                ui.label(tr(
                    ru,
                    "Prepare containers without SSH using RunPod Exec.",
                    "Подготовка контейнера без SSH через RunPod Exec.",
                ));
                let running = self
                    .pods
                    .iter()
                    .any(|p| p.id == self.selected && p.status == "RUNNING");
                if ui
                    .add_enabled(
                        idle && running,
                        egui::Button::new(tr(ru, "Configure SSH...", "Настроить SSH…")),
                    )
                    .clicked()
                {
                    self.confirm_bootstrap = true;
                }
                if let Some(g) = self
                    .pods
                    .iter()
                    .find(|p| p.id == self.selected)
                    .and_then(|p| p.gateway.as_deref())
                {
                    ui.label(
                        egui::RichText::new(tr(
                            ru,
                            "Gateway detected automatically",
                            "Gateway получен автоматически",
                        ))
                        .weak(),
                    );
                    ui.add(egui::Label::new(format!("{g}@ssh.runpod.io")).wrap());
                    if ui
                        .small_button(tr(ru, "Copy Gateway", "Копировать Gateway"))
                        .clicked()
                    {
                        ui.ctx().copy_text(format!("{g}@ssh.runpod.io"));
                    }
                } else {
                    ui.label(tr(
                        ru,
                        "Gateway unavailable in API response",
                        "Gateway отсутствует в ответе API",
                    ));
                }
            });
        });
    }
    fn host_trust_dialog(&mut self, ctx: &egui::Context) {
        let Some(candidate) = self.host_approval.clone() else {
            return;
        };
        let ru = self.settings.language();
        let old = self
            .settings
            .trusted_hosts
            .iter()
            .find(|h| h.pod_id == candidate.pod_id);
        let changed = old.is_some();
        let modal=egui::Modal::new(egui::Id::new("host_trust")).frame(style::confirmation_frame(ctx)).show(ctx,|ui|{
   ui.set_width((ctx.screen_rect().width()-96.0).clamp(240.0,520.0));
   ui.style_mut().wrap_mode=Some(egui::TextWrapMode::Wrap);
   ui.spacing_mut().item_spacing.y=10.0;
   let title=if changed{tr(ru,"SSH host identity changed","Ключ SSH-хоста изменился")}else{tr(ru,"Verify SSH host","Проверка SSH-хоста")};
   ui.colored_label(style::AMBER,egui::RichText::new(title).size(23.0).strong());
   ui.label(format!("Pod: {}",candidate.pod_id));
   ui.monospace(format!("[{}]:{}",candidate.ip,candidate.port));
   ui.add_space(8.0);
   ui.label(tr(ru,"Host public key retrieved through authenticated RunPod Exec. This is the server identity, not your personal SSH key.","Публичный ключ сервера получен через авторизованный RunPod Exec. Это ключ сервера, а не ваш личный SSH-ключ."));
   if let Some(old)=old{ui.label(tr(ru,"Previous fingerprint","Прежний отпечаток"));ui.add(egui::Label::new(egui::RichText::new(&old.fingerprint).monospace()).wrap());}
   ui.label(tr(ru,"New fingerprint (Ed25519)","Новый отпечаток (Ed25519)"));
   ui.add(egui::Label::new(egui::RichText::new(&candidate.fingerprint).monospace().strong()).wrap());
   if ui.small_button(tr(ru,"Copy fingerprint","Копировать отпечаток")).clicked(){ui.ctx().copy_text(candidate.fingerprint.clone());}
   ui.colored_label(style::AMBER,tr(ru,"Confirm only if you recognize this Pod and expect its SSH identity. A changed key can indicate a recreated container or an attack.","Подтверждайте только если узнаёте этот Pod и ожидаете такой ключ. Изменение ключа может означать пересоздание контейнера или атаку."));
   ui.add_space(10.0);ui.separator();ui.add_space(10.0);
   let mut choice=0;
   ui.horizontal_wrapped(|ui|{
    if ui.button(tr(ru,"Cancel","Отмена")).clicked(){choice=1;}
    if ui.add_enabled(!self.pending&&candidate.pod_id==self.selected&&!self.confirm_stop&&!self.confirm_start&&!self.confirm_bootstrap,style::primary(tr(ru,"Trust and connect","Доверять и подключиться"))).clicked(){choice=2;}
   });
   choice
  });
        let choice = modal.inner;
        if choice == 0 && !modal.should_close() {
            return;
        }
        self.host_approval = None;
        if choice != 2 {
            return;
        }
        self.trust_and_connect(candidate);
    }
    fn trust_and_connect(&mut self, candidate: HostTrust) {
        let previous = self.settings.trusted_hosts.clone();
        self.settings
            .trusted_hosts
            .retain(|h| h.pod_id != candidate.pod_id);
        self.settings.trusted_hosts.push(candidate);
        match self.settings.save() {
            Ok(()) => {
                self.settings_dirty = false;
                self.request_connection();
                self.note("SSH host key approved.");
            }
            Err(e) => {
                self.remote.issue = Some("ssh");
                self.settings.trusted_hosts = previous;
                self.note(format!("Cannot save SSH host key: {e}"));
            }
        }
    }
    fn add_tunnel_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut draft) = self.new_tunnel.take() else {
            return;
        };
        let ru = self.settings.language();
        let selected = self.settings.selected;
        let p = &self.settings.profiles[selected];
        let modal = egui::Modal::new(egui::Id::new("new_tunnel"))
            .frame(style::confirmation_frame(ctx))
            .show(ctx, |ui| {
                ui.set_width((ctx.screen_rect().width() - 96.0).clamp(240.0, 480.0));
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
                ui.spacing_mut().item_spacing.y = 9.0;
                ui.label(
                    egui::RichText::new(tr(ru, "+ Add tunnel", "+ Добавить туннель"))
                        .size(24.0)
                        .strong(),
                );
                ui.label(egui::RichText::new(&p.name).weak());
                ui.add_space(8.0);
                ui.label(tr(ru, "Service name", "Название сервиса"));
                ui.add(
                    style::singleline(&mut draft.name)
                        .desired_width((ui.available_width() - 22.0).max(0.0)),
                );
                ui.horizontal_wrapped(|ui| {
                    ui.label(tr(ru, "Local port", "Локальный порт"));
                    ui.add(egui::DragValue::new(&mut draft.local).range(1..=65535));
                    ui.label("→");
                    ui.label(tr(ru, "Remote port", "Удалённый порт"));
                    ui.add(egui::DragValue::new(&mut draft.remote).range(1..=65535));
                });
                ui.label(tr(ru, "Health check path", "Путь проверки"));
                ui.add(
                    style::singleline(&mut draft.health_path)
                        .hint_text(tr(ru, "TCP if empty", "TCP, если пусто"))
                        .desired_width((ui.available_width() - 22.0).max(0.0)),
                );
                let valid = !draft.name.trim().is_empty()
                    && draft.local != 0
                    && draft.remote != 0
                    && !p
                        .forwards
                        .iter()
                        .any(|f| f.enabled && f.local == draft.local)
                    && (draft.health_path.is_empty()
                        || (draft.health_path.starts_with('/')
                            && !draft.health_path.starts_with("//")
                            && !draft.health_path.chars().any(|c| c.is_control())))
                    && p.forwards.len() < 64;
                if p.forwards
                    .iter()
                    .any(|f| f.enabled && f.local == draft.local)
                {
                    ui.colored_label(
                        style::AMBER,
                        tr(
                            ru,
                            "Local port already used",
                            "Локальный порт уже используется",
                        ),
                    );
                }
                ui.add_space(12.0);
                ui.separator();
                ui.add_space(10.0);
                let mut choice = 0;
                ui.with_layout(
                    egui::Layout::right_to_left(egui::Align::Center).with_main_wrap(true),
                    |ui| {
                        if ui
                            .add_enabled(
                                valid && self.idle(),
                                style::primary(if self.section == 1 {
                                    tr(ru, "Add tunnel", "Добавить туннель")
                                } else {
                                    tr(ru, "Save", "Сохранить")
                                }),
                            )
                            .clicked()
                        {
                            choice = 2;
                        }
                        if ui.button(tr(ru, "Cancel", "Отмена")).clicked() {
                            choice = 1;
                        }
                    },
                );
                choice
            });
        match modal.inner {
            2 => {
                self.settings.profiles[selected].forwards.push(draft);
                self.settings_dirty = true;
                if self.section == 0 {
                    self.save();
                }
            }
            1 => {}
            _ => {
                if !modal.should_close() {
                    self.new_tunnel = Some(draft);
                }
            }
        }
    }
    fn confirmations(&mut self, ctx: &egui::Context) {
        let ru = self.settings.language();
        if !(self.confirm_start || self.confirm_stop || self.confirm_bootstrap) {
            return;
        }
        let Some(p) = self.pods.iter().find(|p| p.id == self.selected).cloned() else {
            self.confirm_start = false;
            self.confirm_stop = false;
            self.confirm_bootstrap = false;
            return;
        };
        let start = self.confirm_start;
        let stop = self.confirm_stop;
        let title = if start {
            tr(ru, "Start Pod?", "Запустить Pod?")
        } else if stop {
            tr(ru, "Stop Pod?", "Остановить Pod?")
        } else {
            tr(ru, "Configure SSH?", "Настроить SSH?")
        };
        let modal=egui::Modal::new(egui::Id::new("pod_confirmation"))
   .frame(style::confirmation_frame(ctx))
   .backdrop_color(egui::Color32::from_black_alpha(155))
   .show(ctx,|ui|{
    let width=(ctx.screen_rect().width()-96.0).clamp(240.0,480.0);
    ui.set_width(width);
    ui.style_mut().wrap_mode=Some(egui::TextWrapMode::Wrap);
    ui.spacing_mut().item_spacing=egui::vec2(12.0,8.0);
    ui.spacing_mut().button_padding=egui::vec2(16.0,10.0);
    ui.label(egui::RichText::new(title).size(24.0).strong());
    ui.add_space(4.0);
    ui.label(egui::RichText::new(&p.name).size(16.0).strong());
    ui.label(egui::RichText::new(format!("ID: {}",p.id)).weak().small());
    ui.add_space(12.0);
    ui.separator();
    ui.add_space(12.0);
    if start{
     let metric_width=(ui.available_width()-30.0).max(0.0);
     egui::Frame::new().fill(ui.visuals().faint_bg_color).corner_radius(8).inner_margin(egui::Margin::same(14)).show(ui,|ui|{
      ui.set_min_width(metric_width);ui.set_max_width(metric_width);
      ui.label(egui::RichText::new(tr(ru,"Hourly compute rate","Стоимость вычислений в час")).weak().size(13.0));
      ui.label(egui::RichText::new(format!("${:.3}/{}",p.cost,tr(ru,"h","ч"))).size(28.0).strong());
      if let Some(balance)=self.balance{ui.label(egui::RichText::new(format!("{}: ${balance:.2}",tr(ru,"Last known balance","Последний известный баланс"))).size(14.0));}
     });
     ui.add_space(10.0);
     ui.colored_label(style::AMBER,tr(ru,"Compute billing will resume. GPU availability and final charges are determined by RunPod.","Оплата вычислений возобновится. Доступность GPU и окончательные расходы определяет RunPod."));
     ui.add_space(4.0);
     ui.label(tr(ru,"Models on an erased container disk may need to download again.","Модели на очищенном диске могут скачиваться заново."));
    }else if stop{
     ui.colored_label(style::AMBER,tr(ru,"Container disk data may be erased. Storage may still incur charges.","Данные диска контейнера могут быть удалены. Хранение данных может продолжать тарифицироваться."));
    }else{
     ui.label(tr(ru,"SSH setup installs or configures sshd in the selected container. REST Exec is preferred; Gateway is a manual fallback.","Настройка SSH устанавливает или настраивает sshd в выбранном контейнере. Основной способ: REST Exec; резервный: Gateway."));
     if let Some(g)=&p.gateway{ui.add_space(4.0);ui.label(egui::RichText::new(format!("{g}@ssh.runpod.io")).weak().small());}
    }
    let allowed=!self.pending&&!self.connecting&&if start{p.can_start()}else{p.status=="RUNNING"};
    let mut choice=0;
    ui.add_space(12.0);
    ui.separator();
    ui.add_space(12.0);
    let cancel=tr(ru,"Cancel","Отмена");
    let confirm=if start{tr(ru,"Start Pod","Запустить Pod")}else if stop{tr(ru,"Stop Pod","Остановить Pod")}else{tr(ru,"Configure SSH","Настроить SSH")};
    let button=if stop{style::danger(confirm)}else{style::primary(confirm)};
    // Keep the optional fallback out of the primary button row, so longer translations fit.
    if !start&&!stop&&p.gateway.is_some(){
     if ui.add_enabled(allowed,egui::Button::new(tr(ru,"Use Gateway","Через Gateway"))).clicked(){choice=3;}
     ui.add_space(6.0);
    }
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center).with_main_wrap(true),|ui|{
     if ui.add_enabled(allowed,button.min_size(egui::vec2(140.0,42.0))).clicked(){choice=2;}
     if ui.add(egui::Button::new(cancel).min_size(egui::vec2(100.0,42.0))).clicked(){choice=1;}
    });
    choice
   });
        let choice = modal.inner;
        if choice == 0 && !modal.should_close() {
            return;
        }
        self.confirm_start = false;
        self.confirm_stop = false;
        self.confirm_bootstrap = false;
        if choice < 2 {
            return;
        }
        if start || stop {
            self.pod_action(&p, start);
            return;
        }
        self.configure_ssh(p.id, self.settings.selected, choice == 3);
    }

    // The local confirmation and a paired phone both dispatch this fixed operation.
    fn configure_ssh(&mut self, id: String, profile: usize, via_gateway: bool) {
        let key = self.key.clone();
        let tx = self.tx.clone();
        let identity = self.settings.profiles[profile].identity.clone();
        self.pending = true;
        self.remote.issue = None;
        self.ssh_setup = Some(("running", id.clone(), profile));
        self.note(format!("Configuring SSH for Pod {id}..."));
        thread::spawn(move || {
            let result = Client::new(&key).and_then(|c| {
                if via_gateway {
                    bootstrap::run_gateway(&c, &id, &identity)
                } else {
                    bootstrap::run_exec(&c, &id, &identity)
                }
            });
            let _ = tx.send(Event::SshConfigured(result));
        });
    }
    fn pod_action(&mut self, p: &Pod, start: bool) {
        self.ssh_setup = None;
        self.remote.issue = None;
        let id = p.id.clone();
        let key = self.key.clone();
        let tx = self.tx.clone();
        if !start {
            self.disconnect();
        }
        self.pending = true;
        if start {
            let rate = p.cost;
            self.note("Sending paid start request...");
            thread::spawn(move || {
                let _ = tx.send(Event::Started(
                    Client::new(&key).and_then(|c| c.start(&id, rate)),
                ));
            });
        } else {
            thread::spawn(move || {
                let _ = tx.send(Event::Operation(
                    Client::new(&key)
                        .and_then(|c| c.stop(&id))
                        .map(|_| "Stop request accepted. Verify refreshed status.".into()),
                ));
            });
        }
    }
    fn profiles(&mut self, ui: &mut egui::Ui) {
        let ru = self.settings.language();
        let idle = self.idle();
        ui.spacing_mut().item_spacing.y = 8.0;
        style::full_card(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            ui.label(
                egui::RichText::new(tr(ru, "Profile", "Профиль"))
                    .weak()
                    .size(13.0),
            );
            egui::ComboBox::from_id_salt("library_dropdown")
                .width((ui.available_width() - 18.0).clamp(0.0, 540.0))
                .truncate()
                .selected_text(&self.settings.profiles[self.settings.selected].name)
                .show_ui(ui, |ui| {
                    ui.add_enabled_ui(idle, |ui| {
                        for (i, p) in self.settings.profiles.iter().enumerate() {
                            if ui
                                .selectable_value(&mut self.settings.selected, i, &p.name)
                                .changed()
                            {
                                self.settings_dirty = true;
                            }
                        }
                    });
                });
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(idle, egui::Button::new(tr(ru, "+ New", "+ Создать")))
                    .clicked()
                {
                    self.settings.profiles.push(Profile {
                        name: tr(ru, "New profile", "Новый профиль").into(),
                        identity: String::new(),
                        forwards: vec![Forward::new("Service", 18000, 8000, "")],
                    });
                    self.settings.selected = self.settings.profiles.len() - 1;
                    self.settings_dirty = true;
                }
                if ui
                    .add_enabled(idle, egui::Button::new(tr(ru, "Duplicate", "Копировать")))
                    .clicked()
                {
                    let mut p = self.settings.profiles[self.settings.selected].clone();
                    p.name.push_str(tr(ru, " copy", " (копия)"));
                    self.settings.profiles.push(p);
                    self.settings.selected = self.settings.profiles.len() - 1;
                    self.settings_dirty = true;
                }
                if ui
                    .add_enabled(
                        idle && self.settings.profiles.len() > 1,
                        egui::Button::new(tr(ru, "Delete profile", "Удалить профиль")),
                    )
                    .clicked()
                {
                    self.settings.profiles.remove(self.settings.selected);
                    self.settings.selected = 0;
                    self.settings_dirty = true;
                }
                if ui
                    .add_enabled(
                        idle && self.settings_dirty
                            && self.settings.profiles[self.settings.selected]
                                .validate()
                                .is_ok(),
                        style::primary(tr(ru, "Save", "Сохранить")),
                    )
                    .clicked()
                {
                    self.save();
                }
            });
        });
        if !idle {
            ui.label(
                egui::RichText::new(tr(
                    ru,
                    "Disconnect to edit the profile.",
                    "Отключите туннели, чтобы изменить профиль.",
                ))
                .weak(),
            );
        }
        ui.add_enabled_ui(idle, |ui| {
            let p = &mut self.settings.profiles[self.settings.selected];
            style::full_card(ui, |ui| {
                style::section(ui, tr(ru, "Connection settings", "Параметры подключения"));
                ui.columns(2, |cols| {
                    cols[0].label(
                        egui::RichText::new(tr(ru, "Profile name", "Название профиля"))
                            .weak()
                            .size(13.0),
                    );
                    self.settings_dirty |= cols[0]
                        .add(
                            style::singleline(&mut p.name)
                                .desired_width((cols[0].available_width() - 18.0).max(0.0)),
                        )
                        .changed();
                    cols[1].label(
                        egui::RichText::new(tr(ru, "SSH identity", "SSH-ключ"))
                            .weak()
                            .size(13.0),
                    );
                    egui::ComboBox::from_id_salt("key_select")
                        .width((cols[1].available_width() - 18.0).max(0.0))
                        .truncate()
                        .selected_text(if p.identity.is_empty() {
                            tr(ru, "System SSH agent", "Системный SSH-агент")
                        } else {
                            &p.identity
                        })
                        .show_ui(&mut cols[1], |ui| {
                            self.settings_dirty |= ui
                                .selectable_value(
                                    &mut p.identity,
                                    String::new(),
                                    tr(ru, "System SSH agent", "Системный SSH-агент"),
                                )
                                .changed();
                            for k in &self.settings.keys {
                                self.settings_dirty |=
                                    ui.selectable_value(&mut p.identity, k.clone(), k).changed();
                            }
                        });
                });
            });
        });
        let selected = self.settings.selected;
        let p = &mut self.settings.profiles[selected];
        let total = p.forwards.len();
        let enabled = p.forwards.iter().filter(|f| f.enabled).count();
        let mut add = false;
        let mut remove = None;
        style::full_card(ui, |ui| {
            let id = ui.make_persistent_id(("profile_tunnels", selected));
            let state = egui::collapsing_header::CollapsingState::load_with_default_open(
                ui.ctx(),
                id,
                true,
            );
            let header = state.show_header(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    let toggle = ui
                        .add(
                            egui::Label::new(
                                egui::RichText::new(format!(
                                    "{} ({total})",
                                    tr(ru, "Tunnels", "Туннели")
                                ))
                                .strong()
                                .size(18.0),
                            )
                            .sense(egui::Sense::click()),
                        )
                        .clicked();
                    ui.label(
                        egui::RichText::new(format!(
                            "{enabled}/{total} {}",
                            tr(ru, "Enabled", "Включено")
                        ))
                        .weak()
                        .small(),
                    );
                    if ui
                        .add_enabled(
                            idle && total < 64,
                            egui::Button::new(tr(ru, "+ Add tunnel", "+ Добавить туннель")),
                        )
                        .clicked()
                    {
                        add = true;
                    }
                    toggle
                })
                .inner
            });
            let (_arrow, heading, _body) = header.body_unindented(|ui| {
                ui.add_space(5.0);
                if p.forwards.is_empty() {
                    ui.label(tr(ru, "No active tunnels", "Нет активных туннелей"));
                }
                for (i, f) in p.forwards.iter_mut().enumerate() {
                    ui.push_id((selected, i), |ui| {
                        ui.add_space(4.0);
                        egui::Frame::new()
                            .fill(ui.visuals().faint_bg_color)
                            .corner_radius(8)
                            .inner_margin(egui::Margin::same(10))
                            .show(ui, |ui| {
                                let name = if f.name.trim().is_empty() {
                                    tr(ru, "Service", "Сервис")
                                } else {
                                    f.name.as_str()
                                };
                                let status = if f.enabled {
                                    tr(ru, "Enabled", "Включён")
                                } else {
                                    tr(ru, "Disabled", "Выключен")
                                };
                                let title =
                                    format!("{name}  ·  {} → {}  ·  {status}", f.local, f.remote);
                                egui::CollapsingHeader::new(
                                    egui::RichText::new(title).size(15.0).strong(),
                                )
                                .id_salt("tunnel_details")
                                .default_open(false)
                                .show(ui, |ui| {
                                    ui.add_space(7.0);
                                    ui.add_enabled_ui(idle, |ui| {
                                        self.settings_dirty |= ui
                                            .checkbox(&mut f.enabled, tr(ru, "Enabled", "Включён"))
                                            .changed();
                                        ui.add_space(4.0);
                                        ui.columns(2, |cols| {
                                            cols[0].label(
                                                egui::RichText::new(tr(
                                                    ru,
                                                    "Service name",
                                                    "Название сервиса",
                                                ))
                                                .weak()
                                                .size(13.0),
                                            );
                                            self.settings_dirty |= cols[0]
                                                .add(style::singleline(&mut f.name).desired_width(
                                                    (cols[0].available_width() - 22.0).max(0.0),
                                                ))
                                                .changed();
                                            cols[1].label(
                                                egui::RichText::new(tr(
                                                    ru,
                                                    "Health check path",
                                                    "Путь проверки",
                                                ))
                                                .weak()
                                                .size(13.0),
                                            );
                                            self.settings_dirty |= cols[1]
                                                .add(
                                                    style::singleline(&mut f.health_path)
                                                        .hint_text(tr(
                                                            ru,
                                                            "TCP if empty",
                                                            "TCP, если пусто",
                                                        ))
                                                        .desired_width(
                                                            (cols[1].available_width() - 22.0)
                                                                .max(0.0),
                                                        ),
                                                )
                                                .changed();
                                        });
                                        ui.add_space(4.0);
                                        ui.horizontal_wrapped(|ui| {
                                            ui.label(tr(ru, "Local port", "Локальный порт"));
                                            self.settings_dirty |= ui
                                                .add(
                                                    egui::DragValue::new(&mut f.local)
                                                        .range(1..=65535),
                                                )
                                                .changed();
                                            ui.label("→");
                                            ui.label(tr(ru, "Remote port", "Удалённый порт"));
                                            self.settings_dirty |= ui
                                                .add(
                                                    egui::DragValue::new(&mut f.remote)
                                                        .range(1..=65535),
                                                )
                                                .changed();
                                        });
                                        ui.add_space(6.0);
                                        if ui.small_button(tr(ru, "Remove", "Удалить")).clicked()
                                        {
                                            remove = Some(i);
                                        }
                                    });
                                });
                            });
                    });
                }
            });
            if heading.inner {
                let mut state = egui::collapsing_header::CollapsingState::load_with_default_open(
                    ui.ctx(),
                    id,
                    true,
                );
                state.toggle(ui);
                state.store(ui.ctx());
            }
        });
        if let Some(i) = remove {
            p.forwards.remove(i);
            self.settings_dirty = true;
        }
        if let Err(e) = p.validate() {
            ui.colored_label(style::AMBER, e);
        }
        if add {
            let free = (18000_u16..=65535)
                .find(|port| !p.forwards.iter().any(|f| f.local == *port))
                .unwrap_or(18000);
            self.new_tunnel = Some(Forward::new("", free, 8000, ""));
        }

        egui::CollapsingHeader::new(tr(ru, "JSON import and export", "Импорт и экспорт JSON"))
            .show(ui, |ui| {
                if ui
                    .button(tr(ru, "Export and copy", "Экспортировать и копировать"))
                    .clicked()
                {
                    match profile::export_profile(&self.settings.profiles[self.settings.selected]) {
                        Ok(s) => {
                            self.profile_json = s.clone();
                            ui.ctx().copy_text(s);
                        }
                        Err(e) => self.note(e),
                    }
                }
                ui.add(
                    style::multiline(&mut self.profile_json)
                        .desired_rows(5)
                        .desired_width((ui.available_width() - 18.0).max(0.0))
                        .hint_text("JSON"),
                );
                if ui
                    .add_enabled(
                        idle,
                        egui::Button::new(tr(
                            ru,
                            "Import as new profile",
                            "Импортировать как новый профиль",
                        )),
                    )
                    .clicked()
                {
                    match profile::import_profile(&self.profile_json) {
                        Ok(p) => {
                            self.settings.profiles.push(p);
                            self.settings.selected = self.settings.profiles.len() - 1;
                            self.save();
                        }
                        Err(e) => self.note(e),
                    }
                }
            });
    }
    fn journal(&mut self, ui: &mut egui::Ui) {
        let ru = self.settings.language();
        ui.horizontal_wrapped(|ui| {
            ui.label(tr(ru, "Filter", "Фильтр"));
            ui.add(
                style::singleline(&mut self.log_query)
                    .desired_width(220.0)
                    .hint_text(tr(ru, "Search messages", "Поиск по сообщениям")),
            );
            egui::ComboBox::from_id_salt("log_level")
                .selected_text([tr(ru, "All", "Все"), "INFO", "WARN", "ERROR"][self.log_level])
                .show_ui(ui, |ui| {
                    for (i, label) in [tr(ru, "All", "Все"), "INFO", "WARN", "ERROR"]
                        .iter()
                        .enumerate()
                    {
                        ui.selectable_value(&mut self.log_level, i, *label);
                    }
                });
            if ui.button(tr(ru, "Copy log", "Копировать журнал")).clicked() {
                ui.ctx().copy_text(
                    self.logs
                        .iter()
                        .map(|e| {
                            format!(
                                "{} [{}] {}",
                                e.time,
                                e.level.label(),
                                journal::localized(&e.message, ru)
                            )
                        })
                        .collect::<Vec<_>>()
                        .join("\n"),
                );
            }
            if ui.button(tr(ru, "Clear", "Очистить")).clicked() {
                self.logs.clear();
            }
        });
        let q = self.log_query.to_lowercase();
        let entries: Vec<_> = self
            .logs
            .iter()
            .rev()
            .filter(|e| {
                (self.log_level == 0 || self.log_level == e.level.index())
                    && (q.is_empty()
                        || journal::localized(&e.message, ru)
                            .to_lowercase()
                            .contains(&q)
                        || e.message.to_lowercase().contains(&q))
            })
            .collect();
        ui.label(
            egui::RichText::new(format!("{} / {}", entries.len(), self.logs.len()))
                .weak()
                .small(),
        );
        style::full_card(ui, |ui| {
            if entries.is_empty() {
                ui.add_space(16.0);
                ui.label(tr(ru, "No matching events", "Нет подходящих событий"));
                ui.add_space(16.0);
            } else {
                ui.horizontal(|ui| {
                    ui.add_sized(
                        [85.0, 22.0],
                        egui::Label::new(egui::RichText::new(tr(ru, "Time", "Время")).weak()),
                    );
                    ui.add_sized(
                        [80.0, 22.0],
                        egui::Label::new(egui::RichText::new(tr(ru, "Level", "Уровень")).weak()),
                    );
                    ui.label(egui::RichText::new(tr(ru, "Message", "Сообщение")).weak());
                });
                for e in entries {
                    ui.separator();
                    ui.horizontal_top(|ui| {
                        ui.add_sized(
                            [85.0, 24.0],
                            egui::Label::new(egui::RichText::new(&e.time).monospace().small()),
                        );
                        let color = match e.level {
                            journal::Level::Info => ui.visuals().text_color(),
                            journal::Level::Warning => style::AMBER,
                            journal::Level::Error => egui::Color32::from_rgb(235, 110, 125),
                        };
                        ui.add_sized(
                            [80.0, 24.0],
                            egui::Label::new(
                                egui::RichText::new(e.level.label())
                                    .color(color)
                                    .strong()
                                    .small(),
                            ),
                        );
                        ui.add(egui::Label::new(journal::localized(&e.message, ru)).wrap());
                    });
                }
            }
        });
    }
    fn keys(&mut self, ui: &mut egui::Ui) {
        let ru = self.settings.language();
        let idle = self.idle();
        let saved_count = self.settings.keys.len();
        style::full_card(ui, |ui| {
            ui.horizontal_wrapped(|ui|{
    style::section(ui,tr(ru,"SSH agent","SSH-агент Windows"));
    if ui.add_enabled(!self.agent_pending,egui::Button::new(tr(ru,"Check agent","Проверить агент"))).clicked(){self.agent_pending=true;let tx=self.tx.clone();thread::spawn(move||{let _=tx.send(Event::Agent(vault::check_agent()));});}
    #[cfg(windows)] if style::admin_button(ui,!self.agent_pending,tr(ru,"Start","Запустить")).on_hover_text(tr(ru,"UAC required. Disabled service becomes Manual.","Потребуются права администратора. Отключённая служба будет переведена в ручной режим.")).clicked(){self.agent_pending=true;let tx=self.tx.clone();thread::spawn(move||{let _=tx.send(Event::Agent(vault::start_agent()));});}
    if self.agent_pending{ui.spinner();}
   });
            if let Some((ok, msg)) = &self.agent_status {
                ui.colored_label(
                    if *ok { style::GREEN } else { style::AMBER },
                    journal::localized(msg, ru),
                );
            } else {
                ui.label(
                    egui::RichText::new(tr(
                        ru,
                        "Required to use stored private keys.",
                        "Необходим для использования сохранённых приватных ключей.",
                    ))
                    .weak(),
                );
            }
            ui.label(egui::RichText::new(tr(ru,"If unavailable, enable OpenSSH Authentication Agent in Windows Services.","Если агент недоступен, запустите службу OpenSSH Authentication Agent в Windows.")).weak().small());
        });
        style::full_card(ui, |ui| {
            style::section(ui, tr(ru, "Import SSH key", "Добавить SSH-ключ"));
            ui.label(egui::RichText::new(tr(ru,"Keys are stored in Windows Credential Manager. Nothing is sent to RunPod during import.","Ключи хранятся в диспетчере учётных данных Windows. При импорте ничего не отправляется в RunPod.")).weak());
            ui.add_enabled_ui(idle,|ui|{
    ui.label(tr(ru,"Key name","Название ключа"));
    ui.add(style::singleline(&mut self.key_name).desired_width(300.0).hint_text("Main"));
    ui.horizontal_wrapped(|ui|{
     if ui.selectable_value(&mut self.paste_mode,false,tr(ru,"From file","Из файла")).changed(){use zeroize::Zeroize;self.key_paste.zeroize();self.key_feedback=None;}
     if ui.selectable_value(&mut self.paste_mode,true,tr(ru,"Paste private key","Вставить приватный ключ")).changed(){self.key_feedback=None;}
    });
    if self.paste_mode{
     ui.label(tr(ru,"OpenSSH private key text (hidden)","Содержимое приватного ключа OpenSSH (скрыто)"));
     ui.add(style::multiline(&mut *self.key_paste).password(true).desired_width((ui.available_width()-18.0).max(0.0)).desired_rows(4).hint_text("-----BEGIN OPENSSH PRIVATE KEY-----"));
     if ui.button(tr(ru,"Clear input","Очистить поле")).clicked(){use zeroize::Zeroize;self.key_paste.zeroize();}
    }else{
     ui.label(tr(ru,"Private key or matching .pub file","Приватный ключ или соответствующий файл .pub"));
     ui.horizontal(|ui|{
      ui.add(style::singleline(&mut self.key_path).desired_width((ui.available_width()-115.0).max(100.0)).hint_text("id_ed25519 / id_ed25519.pub"));
      #[cfg(windows)] if ui.button(tr(ru,"Browse…","Обзор…")).clicked(){
       let mut dialog=rfd::FileDialog::new().set_title(tr(ru,"Select SSH key","Выберите SSH-ключ"));
       if let Some(home)=directories::UserDirs::new(){let ssh=home.home_dir().join(".ssh");if ssh.is_dir(){dialog=dialog.set_directory(ssh);}}
       if let Some(path)=dialog.pick_file(){self.key_path=path.to_string_lossy().into_owned();self.key_feedback=None;}
      }
     });
     ui.label(egui::RichText::new(tr(ru,"Selecting .pub automatically finds the private key next to it. A public key can also be derived from an unencrypted private key.","Если выбран .pub, приватный ключ ищется рядом. Публичный ключ также можно извлечь из незашифрованного приватного ключа.")).weak().small());
    }
    let valid=!self.key_name.trim().is_empty()&&if self.paste_mode{!self.key_paste.trim().is_empty()}else{!self.key_path.trim().is_empty()};
    let has_input=if self.paste_mode{!self.key_paste.trim().is_empty()}else{!self.key_path.trim().is_empty()};
    if ui.add_enabled(has_input,egui::Button::new(tr(ru,"Verify key","Проверить ключ"))).clicked(){
     let result=if self.paste_mode{vault::verify_text(&self.key_paste)}else{vault::verify_file(&self.key_path)};
     self.key_feedback=Some(match result{Ok(info)=>(true,format!("{}: {} · {}",tr(ru,"Key validated","Ключ проверен"),info.algorithm,info.fingerprint)),Err(e)=>(false,journal::localized(&e,ru).to_owned())});
    }
    if ui.add_enabled(valid,style::primary(tr(ru,"Import key","Импортировать ключ"))).clicked(){
     let name=self.key_name.trim().to_owned();
     let result=if self.settings.keys.iter().any(|k|k.eq_ignore_ascii_case(&name)){Err("Key name already exists".to_owned())}else if self.paste_mode{vault::import_text(&name,&self.key_paste)}else{vault::import(&name,&self.key_path)};
     match result{
      Ok(info)=>{
       use zeroize::Zeroize;self.key_paste.zeroize();self.key_path.clear();self.key_name.clear();
       self.key_cache.insert(name.clone(),Ok(info));self.settings.keys.push(name.clone());
       let p=&mut self.settings.profiles[self.settings.selected];if p.identity.is_empty(){p.identity=name.clone();}
       self.settings_dirty=true;
       match self.settings.save(){Ok(())=>{self.settings_dirty=false;self.key_feedback=Some((true,tr(ru,"Key imported and available in profiles.","Ключ импортирован и доступен в профилях.").into()));self.note("SSH key imported.");},Err(e)=>{self.key_feedback=Some((false,format!("{}: {e}",tr(ru,"Key saved, but profile settings could not be saved","Ключ сохранён, но не удалось записать настройки профиля"))));self.note(e);}}
      },
      Err(e)=>{self.key_feedback=Some((false,journal::localized(&e,ru).to_owned()));self.note(e);}
     }
    }
   });
            if let Some((ok, msg)) = &self.key_feedback {
                ui.colored_label(if *ok { style::GREEN } else { style::AMBER }, msg);
            }
        });
        style::full_card(ui, |ui| {
            ui.horizontal(|ui| {
                style::section(ui, tr(ru, "Saved keys", "Сохранённые ключи"));
                ui.label(egui::RichText::new(saved_count.to_string()).weak());
            });
            if self.settings.keys.is_empty() {
                ui.label(tr(ru,"No saved keys. Import one above or use the system agent in a profile.","Нет сохранённых ключей. Импортируйте ключ выше или выберите системный агент в профиле."));
            }
            for k in self.settings.keys.clone() {
                let info = self
                    .key_cache
                    .entry(k.clone())
                    .or_insert_with(|| vault::info(&k))
                    .clone();
                ui.separator();
                ui.push_id(&k,|ui|{
     ui.label(egui::RichText::new(&k).strong().size(17.0));
     match info{
      Ok(meta)=>{ui.label(meta.algorithm);ui.add(egui::Label::new(egui::RichText::new(meta.fingerprint).monospace().small()).wrap());},
      Err(e)=>{ui.colored_label(style::AMBER,journal::localized(&e,ru));}
     }
     ui.horizontal_wrapped(|ui|{
      if ui.button(tr(ru,"Copy public key","Копировать публичный ключ")).clicked(){match vault::public(&k){Ok(s)=>{ui.ctx().copy_text(s);self.key_feedback=Some((true,tr(ru,"Public key copied.","Публичный ключ скопирован.").into()));},Err(e)=>self.key_feedback=Some((false,journal::localized(&e,ru).to_owned()))}}
      if ui.add_enabled(idle,egui::Button::new(tr(ru,"Load into agent","Загрузить в агент"))).clicked(){self.agent_pending=true;let name=k.clone();let tx=self.tx.clone();thread::spawn(move||{let _=tx.send(Event::KeyTest(vault::add_to_agent(&name)));});}
      if ui.add_enabled(idle,egui::Button::new(tr(ru,"Use in current profile","Назначить текущему профилю"))).clicked(){self.settings.profiles[self.settings.selected].identity=k.clone();self.settings_dirty=true;self.save();self.key_feedback=Some((true,tr(ru,"Key assigned to current profile.","Ключ назначен текущему профилю.").into()));}
      if ui.add_enabled(idle,egui::Button::new(tr(ru,"Delete…","Удалить…"))).clicked(){self.delete_key=Some(k.clone());}
     });
     if self.delete_key.as_deref()==Some(k.as_str()){
      ui.label(tr(ru,"Delete this saved credential? The original file and agent keys are not deleted.","Удалить ключ из хранилища? Исходный файл и ключи в агенте не удаляются."));
      ui.horizontal(|ui|{
       if ui.add(style::danger(tr(ru,"Confirm delete","Подтвердить удаление"))).clicked(){
        self.delete_key=None;match vault::delete(&k){Ok(())=>{self.key_cache.remove(&k);self.settings.keys.retain(|v|v!=&k);for p in &mut self.settings.profiles{if p.identity==k{p.identity.clear();}}self.settings_dirty=true;self.save();},Err(e)=>self.key_feedback=Some((false,journal::localized(&e,ru).to_owned()))}
       }
       if ui.button(tr(ru,"Cancel","Отмена")).clicked(){self.delete_key=None;}
      });
     }
    });
            }
        });
        if let Some((ok, msg)) = &self.key_feedback {
            ui.colored_label(if *ok { style::GREEN } else { style::AMBER }, msg);
        }
    }
}
impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.events();
        self.mobile_requests(ctx);
        let ru = self.settings.language();
        #[cfg(windows)]
        {
            if !self.tray_attempted {
                self.tray_attempted = true;
                match tray::Tray::new(ctx.clone()) {
                    Ok(t) => self.tray = Some(t),
                    Err(e) => self.note(format!("Tray unavailable: {e}")),
                }
            }
            let actions = self.tray.as_ref().map(|t| t.poll()).unwrap_or_default();
            for a in actions {
                match a {
                    tray::Action::Show => {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                    }
                    tray::Action::Disconnect => self.disconnect(),
                    tray::Action::Quit => {
                        self.disconnect();
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                }
            }
        }
        if !self.key.is_empty() && Instant::now() >= self.next_refresh {
            self.next_refresh = Instant::now()
                + Duration::from_secs(
                    if self
                        .pods
                        .iter()
                        .any(|p| matches!(p.status.as_str(), "STARTING" | "PROVISIONING"))
                    {
                        5
                    } else {
                        60
                    },
                );
            if !self.pending
                && !self.connecting
                && !self.confirm_stop
                && !self.confirm_bootstrap
                && !self.confirm_start
                && self.host_approval.is_none()
            {
                self.refresh();
            }
            self.refresh_balance();
        }
        if self.last_theme != Some(self.settings.dark) {
            style::apply(ctx, self.settings.dark);
            self.last_theme = Some(self.settings.dark);
        }
        egui::SidePanel::left("nav")
            .exact_width(218.0)
            .resizable(false)
            .frame(
                egui::Frame::new()
                    .fill(ctx.style().visuals.window_fill())
                    .inner_margin(egui::Margin::same(16)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    style::cube(ui, 40.0);
                    ui.vertical(|ui| {
                        ui.label(egui::RichText::new("RunPod").strong().size(21.0));
                        ui.label(egui::RichText::new("Tunnel Manager").size(14.0));
                    });
                });
                ui.label(
                    egui::RichText::new(concat!("v", env!("CARGO_PKG_VERSION")))
                        .weak()
                        .small(),
                );
                ui.add_space(18.0);
                for (i, n) in [
                    tr(ru, "Overview", "Обзор"),
                    tr(ru, "Profiles", "Профили"),
                    tr(ru, "SSH keys", "SSH-ключи"),
                    tr(ru, "Journal", "Журнал"),
                    tr(ru, "Settings", "Настройки"),
                ]
                .iter()
                .enumerate()
                {
                    let active = self.section == i;
                    let label = egui::RichText::new(*n).size(15.0).color(if active {
                        egui::Color32::WHITE
                    } else {
                        ui.visuals().text_color()
                    });
                    let button = egui::Button::new(label)
                        .fill(if active {
                            style::PURPLE
                        } else {
                            ui.visuals().window_fill()
                        })
                        .stroke(egui::Stroke::NONE);
                    if ui.add_sized([ui.available_width(), 38.0], button).clicked() {
                        self.section = i;
                    }
                }
                ui.add_space(15.0);
                ui.separator();
                ui.label(
                    egui::RichText::new(if self.wanted {
                        tr(ru, "Session active", "Сессия активна")
                    } else {
                        tr(ru, "No active tunnels", "Нет активных туннелей")
                    })
                    .weak(),
                );
                #[cfg(windows)]
                if self.tray.is_some()
                    && ui
                        .button(tr(ru, "Minimize to tray", "Свернуть в трей"))
                        .clicked()
                {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                }
                ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
                    ui.label(egui::RichText::new("RunPod REST API v2").weak().small());
                });
            });
        egui::TopBottomPanel::bottom("status")
            .frame(
                egui::Frame::new()
                    .fill(ctx.style().visuals.window_fill())
                    .inner_margin(egui::Margin::same(10)),
            )
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(egui::RichText::new(tr(ru, "Status:", "Статус:")).weak());
                    ui.label(journal::localized(&self.status, ru));
                    if self.settings_dirty {
                        ui.colored_label(
                            style::AMBER,
                            tr(ru, "Unsaved settings", "Настройки не сохранены"),
                        );
                    }
                });
            });
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(ctx.style().visuals.panel_fill)
                    .inner_margin(egui::Margin::same(18)),
            )
            .show(ctx, |ui| {
                let (heading, subtitle) = match self.section {
                    0 => (
                        tr(ru, "Overview", "Обзор"),
                        tr(
                            ru,
                            "Manage cloud services and secure local connections",
                            "Облачные сервисы и локальные подключения",
                        ),
                    ),
                    1 => (
                        tr(ru, "Profiles", "Профили подключения"),
                        tr(
                            ru,
                            "Reusable SSH forwarding templates",
                            "Именованные шаблоны перенаправления портов",
                        ),
                    ),
                    2 => (
                        tr(ru, "SSH keys", "SSH-ключи"),
                        tr(
                            ru,
                            "Windows credential vault",
                            "Защищённое хранилище ключей Windows",
                        ),
                    ),
                    3 => (
                        tr(ru, "Event journal", "Журнал событий"),
                        tr(
                            ru,
                            "Connection and account diagnostics",
                            "Диагностика подключения и аккаунта",
                        ),
                    ),
                    _ => (
                        tr(ru, "Settings", "Настройки"),
                        tr(
                            ru,
                            "Account and appearance",
                            "Доступ к аккаунту и внешний вид",
                        ),
                    ),
                };
                style::title(ui, heading, subtitle);
                ui.separator();
                let page_width = (ui.available_width() - 18.0).max(0.0);
                egui::ScrollArea::vertical()
                    .id_salt(("page_scroll", self.section))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.set_max_width(page_width);
                        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
                        match self.section {
                            0 => self.dashboard(ui),
                            1 => self.profiles(ui),
                            2 => self.keys(ui),
                            3 => self.journal(ui),
                            _ => {
                                style::full_card(ui, |ui| {
                                    style::section(ui, tr(ru, "RunPod account", "Аккаунт RunPod"));
                                    ui.label(tr(ru, "Account API key", "API-ключ аккаунта RunPod"));
                                    if ui
                                        .add_enabled(
                                            self.idle(),
                                            style::singleline(&mut *self.key)
                                                .password(true)
                                                .desired_width(
                                                    (ui.available_width() - 18.0).clamp(0.0, 440.0),
                                                ),
                                        )
                                        .changed()
                                    {
                                        self.api_feedback = None;
                                    }
                                    if ui
                                        .add_enabled(
                                            self.idle() && !self.key.trim().is_empty(),
                                            egui::Button::new(tr(
                                                ru,
                                                "Verify API key",
                                                "Проверить",
                                            )),
                                        )
                                        .clicked()
                                    {
                                        self.api_check_pending = true;
                                        self.api_feedback = None;
                                        let k = self.key.clone();
                                        let tx = self.tx.clone();
                                        thread::spawn(move || {
                                            let r = Client::new(&k).and_then(|c| {
                                                let count = c.pods()?.len();
                                                Ok((count, c.balance().is_ok()))
                                            });
                                            let _ = tx.send(Event::ApiCheck(r));
                                        });
                                    }
                                    if self.api_check_pending {
                                        ui.spinner();
                                    }
                                    if let Some((ok, msg)) = &self.api_feedback {
                                        ui.colored_label(
                                            if *ok { style::GREEN } else { style::AMBER },
                                            msg,
                                        );
                                    }
                                    if ui
                                        .add_enabled(
                                            self.idle() && !self.key.trim().is_empty(),
                                            egui::Button::new(tr(
                                                ru,
                                                "Save API key",
                                                "Сохранить API-ключ",
                                            )),
                                        )
                                        .clicked()
                                    {
                                        match keyring::Entry::new("RunPodTunnelManager", "api")
                                            .and_then(|e| e.set_password(&self.key))
                                        {
                                            Ok(()) => self.note("API credential saved."),
                                            Err(_) => self.note("Cannot save API credential."),
                                        }
                                    }
                                });
                                self.remote.settings(ui, ru);
                                style::full_card(ui, |ui| {
                                    style::section(ui, tr(ru, "Appearance", "Внешний вид"));
                                    ui.label(
                                        egui::RichText::new(tr(
                                            ru,
                                            "Interface language",
                                            "Язык интерфейса",
                                        ))
                                        .weak()
                                        .size(13.0),
                                    );
                                    let language_width =
                                        (ui.available_width() - 18.0).clamp(0.0, 280.0);
                                    egui::ComboBox::from_id_salt("interface_language")
                                        .width(language_width)
                                        .selected_text(self.settings.language().name())
                                        .show_ui(ui, |ui| {
                                            let mut selected = self.settings.language();
                                            for lang in Language::ALL {
                                                if ui
                                                    .selectable_value(
                                                        &mut selected,
                                                        lang,
                                                        lang.name(),
                                                    )
                                                    .changed()
                                                {
                                                    self.settings.set_language(lang);
                                                    style::fonts_for_language(ui.ctx(), lang);
                                                    self.settings_dirty = true;
                                                    self.key_feedback = None;
                                                    self.api_feedback = None;
                                                    ui.ctx().request_repaint();
                                                }
                                            }
                                        });
                                    if ui
                                        .checkbox(
                                            &mut self.settings.dark,
                                            tr(ru, "Dark theme", "Тёмная тема"),
                                        )
                                        .changed()
                                    {
                                        self.settings_dirty = true;
                                    }
                                    if ui
                                        .add(style::primary(tr(
                                            ru,
                                            "Save settings",
                                            "Сохранить настройки",
                                        )))
                                        .clicked()
                                    {
                                        self.save();
                                    }
                                });
                            }
                        }
                    });
            });
        self.confirmations(ctx);
        self.add_tunnel_dialog(ctx);
        self.host_trust_dialog(ctx);
        ctx.request_repaint_after(Duration::from_millis(250));
    }
}
fn main() -> eframe::Result<()> {
    eframe::run_native(
        "RunPod Tunnel Manager",
        eframe::NativeOptions {
            viewport: egui::ViewportBuilder::default()
                .with_inner_size([1220.0, 860.0])
                .with_min_inner_size([1000.0, 650.0])
                .with_icon(style::icon()),
            ..Default::default()
        },
        Box::new(|cc| {
            let app = App::new();
            style::fonts_for_language(&cc.egui_ctx, app.settings.language());
            Ok(Box::new(app))
        }),
    )
}
