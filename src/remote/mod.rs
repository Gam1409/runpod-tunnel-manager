mod control;
mod server;

use crate::i18n::{tr, Language};
use crate::style;
use axum::{http::StatusCode, Json};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD as B64, Engine};
use eframe::egui;
use ring::{
    digest::{digest, SHA256},
    rand::{SecureRandom, SystemRandom},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use server::{Response, Server};
use std::{
    fs,
    io::{self, Write},
    net::Ipv4Addr,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

const PORT: u16 = 18443;
const LIFETIME: Duration = Duration::from_secs(120);

fn secret() -> String {
    let mut bytes = [0u8; 32];
    SystemRandom::new()
        .fill(&mut bytes)
        .expect("OS randomness unavailable");
    B64.encode(bytes)
}
fn hash(data: impl AsRef<[u8]>) -> String {
    B64.encode(digest(&SHA256, data.as_ref()).as_ref())
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
struct Network {
    name: String,
    adapter: String,
    ip: Ipv4Addr,
    mask: Ipv4Addr,
}
impl Network {
    fn contains(&self, other: Ipv4Addr) -> bool {
        other.is_private()
            && self.ip.is_private()
            && u32::from(self.mask).leading_ones() >= 8
            && (u32::from(other) ^ u32::from(self.ip)) & u32::from(self.mask) == 0
    }
    fn available() -> Vec<Self> {
        if_addrs::get_if_addrs()
            .unwrap_or_default()
            .into_iter()
            .filter_map(|i| {
                if let if_addrs::IfAddr::V4(v) = i.addr {
                    let net = Self {
                        #[cfg(windows)]
                        adapter: i.adapter_name,
                        #[cfg(not(windows))]
                        adapter: i.name.clone(),
                        name: i.name,
                        ip: v.ip,
                        mask: v.netmask,
                    };
                    if net.contains(net.ip) {
                        return Some(net);
                    }
                }
                None
            })
            .collect()
    }
}

// One credential record so a failed rotation cannot leave two phones authorized.
#[derive(Serialize, Deserialize, Default, Clone)]
struct Credentials {
    id: String,
    key: String,
    network: Option<Network>,
    phone: Option<String>,
    token_hash: Option<String>,
}
impl Credentials {
    fn entry() -> keyring::Result<keyring::Entry> {
        #[cfg(not(test))]
        {
            keyring::Entry::new("RunPodTunnelManager", "mobile-v1")
        }
        #[cfg(test)]
        {
            Ok(keyring::Entry::new_with_credential(Box::<
                keyring::mock::MockCredential,
            >::default(
            )))
        }
    }
    fn init(&mut self) -> Result<(), rcgen::Error> {
        if self.key.is_empty() {
            self.key = B64.encode(rcgen::KeyPair::generate()?.serialize_der());
            self.id = secret()[..12].to_ascii_lowercase().replace(['_', '-'], "x");
        }
        Ok(())
    }
    fn key_pair(&self) -> Result<rcgen::KeyPair, Box<dyn std::error::Error>> {
        Ok(rcgen::KeyPair::try_from(B64.decode(&self.key)?.as_slice())?)
    }
    fn authorized(&self, token: &str) -> bool {
        token.len() == 43 && self.token_hash.as_deref() == Some(hash(token).as_str())
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum DisableMode {
    Pause,
    Revoke,
}
impl DisableMode {
    fn apply(self, auth: &mut Credentials) {
        auth.network = None;
        if self == Self::Revoke {
            *auth = Credentials::default();
        }
    }

    fn bytes(self) -> &'static [u8] {
        match self {
            Self::Pause => b"pause",
            Self::Revoke => b"revoke",
        }
    }
}

// A non-secret write-ahead marker independent of Credential Manager. A pending
// disable must take precedence over a stale credential record on restart.
struct CredentialStore {
    marker: Option<PathBuf>,
    #[cfg(test)]
    _dir: tempfile::TempDir,
    #[cfg(test)]
    entry: keyring::Entry,
    #[cfg(test)]
    fail_save: bool,
    #[cfg(test)]
    fail_load: bool,
}
impl CredentialStore {
    fn new() -> Self {
        #[cfg(not(test))]
        {
            Self {
                marker: directories::ProjectDirs::from(
                    "io",
                    "RunPodTunnelManager",
                    "RunPodTunnelManager",
                )
                .map(|p| p.config_dir().join("mobile-disable.pending")),
            }
        }
        #[cfg(test)]
        {
            let dir = tempfile::tempdir().unwrap();
            Self {
                marker: Some(dir.path().join("mobile-disable.pending")),
                _dir: dir,
                entry: Credentials::entry().unwrap(),
                fail_save: false,
                fail_load: false,
            }
        }
    }

    fn with_entry<T>(
        &self,
        f: impl FnOnce(&keyring::Entry) -> keyring::Result<T>,
    ) -> keyring::Result<T> {
        #[cfg(not(test))]
        {
            f(&Credentials::entry()?)
        }
        #[cfg(test)]
        {
            f(&self.entry)
        }
    }

    fn load(&self) -> Option<Credentials> {
        #[cfg(test)]
        if self.fail_load {
            return None;
        }
        match self.with_entry(keyring::Entry::get_password) {
            Ok(data) => serde_json::from_str(&data).ok(),
            Err(keyring::Error::NoEntry) => Some(Credentials::default()),
            Err(_) => None,
        }
    }

    fn save(&self, auth: &Credentials) -> bool {
        #[cfg(test)]
        if self.fail_save {
            return false;
        }
        let Ok(data) = serde_json::to_string(auth) else {
            return false;
        };
        self.with_entry(|entry| entry.set_password(&data)).is_ok()
    }

    fn marker(&self) -> io::Result<&Path> {
        self.marker
            .as_deref()
            .ok_or_else(|| io::Error::other("Cannot locate configuration directory"))
    }

    fn read_pending(&self) -> io::Result<Option<DisableMode>> {
        match fs::read(self.marker()?) {
            Ok(data) if data == DisableMode::Pause.bytes() => Ok(Some(DisableMode::Pause)),
            Ok(data) if data == DisableMode::Revoke.bytes() => Ok(Some(DisableMode::Revoke)),
            Ok(_) => Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Invalid mobile disable marker",
            )),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    fn write_pending(&self, mode: DisableMode) -> io::Result<()> {
        let path = self.marker()?;
        let parent = path
            .parent()
            .ok_or_else(|| io::Error::other("Invalid mobile disable marker path"))?;
        fs::create_dir_all(parent)?;
        let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
        tmp.write_all(mode.bytes())?;
        tmp.as_file().sync_all()?;
        tmp.persist(path).map_err(|e| e.error)?;
        Ok(())
    }

    fn clear_pending(&self) -> io::Result<()> {
        match fs::remove_file(self.marker()?) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
            result => result,
        }
    }

    fn restore(&self) -> Option<(Credentials, Option<DisableMode>)> {
        let pending = self.read_pending().ok()?;
        let mut auth = if pending == Some(DisableMode::Revoke) {
            Credentials::default()
        } else {
            self.load()?
        };
        if let Some(mode) = pending {
            mode.apply(&mut auth);
        }
        Some((auth, pending))
    }

    fn save_disabled(&self, mode: DisableMode, auth: &Credentials) -> bool {
        // Even if the marker cannot be written, still attempt the keyring write.
        // If neither succeeds, the caller must keep access blocked and warn.
        let _ = self.write_pending(mode);
        self.save(auth) && self.clear_pending().is_ok()
    }
}

struct Pairing {
    code: String,
    expires: Instant,
    texture: egui::TextureHandle,
}
impl Pairing {
    fn new(ctx: &egui::Context, auth: &Credentials, ip: Ipv4Addr) -> Option<Self> {
        let code = secret();
        let data = json!({"v":1,"id":auth.id,"ip":ip,"pin":hash(auth.key_pair().ok()?.public_key_der()),"code":code});
        let qr = qrcode::QrCode::new(data.to_string()).ok()?;
        let n = qr.width() + 8;
        let mut pixels = vec![255u8; n * n];
        for y in 4..n - 4 {
            for x in 4..n - 4 {
                if qr[(x - 4, y - 4)] == qrcode::Color::Dark {
                    pixels[y * n + x] = 0;
                }
            }
        }
        let texture = ctx.load_texture(
            "mobile-pair",
            egui::ColorImage::from_gray([n, n], &pixels),
            egui::TextureOptions::NEAREST,
        );
        Some(Self {
            code,
            expires: Instant::now() + LIFETIME,
            texture,
        })
    }
}

pub struct Remote {
    auth: Credentials,
    store: CredentialStore,
    pending_disable: Option<DisableMode>,
    recovery_blocked: bool,
    server: Option<Server>,
    pairing: Option<Pairing>,
    selected: Option<Network>,
    interfaces: Vec<Network>,
    next_check: Instant,
    last_seen: Option<Instant>,
    error: bool,
    revision: String,
    snapshot: String,
    pub issue: Option<&'static str>,
}
impl Remote {
    pub fn new() -> Self {
        Self::with_store(CredentialStore::new())
    }

    fn with_store(store: CredentialStore) -> Self {
        let mut remote = Self {
            selected: None,
            auth: Credentials::default(),
            store,
            pending_disable: None,
            recovery_blocked: false,
            server: None,
            pairing: None,
            interfaces: vec![],
            next_check: Instant::now(),
            last_seen: None,
            error: false,
            revision: secret(),
            snapshot: String::new(),
            issue: None,
        };
        remote.restore();
        remote
    }

    fn restore(&mut self) {
        if let Some((auth, pending)) = self.store.restore() {
            self.selected = auth.network.clone();
            self.auth = auth;
            self.pending_disable = pending;
            self.recovery_blocked = false;
            self.error = pending.is_some();
            self.next_check = Instant::now();
        } else {
            self.recovery_blocked = true;
            self.error = true;
        }
    }

    fn storage_blocked(&self) -> bool {
        self.recovery_blocked || self.pending_disable.is_some()
    }

    fn retry_save(&mut self) {
        if self.recovery_blocked {
            self.restore();
            if self.recovery_blocked || self.pending_disable.is_none() {
                return;
            }
        }
        if let Some(mode) = self.pending_disable {
            self.error = !self.store.save_disabled(mode, &self.auth);
            if !self.error {
                self.pending_disable = None;
            }
        } else {
            self.error = !self.store.save(&self.auth);
        }
    }

    fn reconcile(&mut self, ctx: &egui::Context, showing_settings: bool) {
        if self.storage_blocked() || (self.auth.network.is_none() && !showing_settings) {
            return;
        }
        if self
            .pairing
            .as_ref()
            .is_some_and(|p| Instant::now() >= p.expires)
        {
            self.pairing = None;
        }
        if Instant::now() < self.next_check {
            return;
        }
        self.next_check = Instant::now() + Duration::from_secs(5);
        self.interfaces = Network::available();
        let Some(saved) = &self.auth.network else {
            if !self
                .selected
                .as_ref()
                .is_some_and(|s| self.interfaces.contains(s))
            {
                self.selected = self.interfaces.first().cloned();
            }
            return;
        };
        let current = self
            .interfaces
            .iter()
            .find(|i| i.adapter == saved.adapter && i.mask == saved.mask && saved.contains(i.ip))
            .cloned();
        if self.server.as_ref().map(|s| &s.network) != current.as_ref() {
            self.server = None;
            self.pairing = None;
            if let Some(net) = current {
                self.selected = Some(net.clone());
                self.server = Server::start(net, &self.auth, ctx.clone()).ok();
            }
        }
    }

    fn pair(&mut self, body: &Value) -> Response {
        let code = body["code"].as_str().ok_or(StatusCode::BAD_REQUEST)?;
        if self.storage_blocked()
            || self.auth.phone.is_some()
            || !self
                .pairing
                .as_ref()
                .is_some_and(|p| Instant::now() < p.expires && hash(&p.code) == hash(code))
        {
            return Err(StatusCode::UNAUTHORIZED);
        }
        let name = body["name"]
            .as_str()
            .unwrap_or("Android")
            .chars()
            .filter(|c| !c.is_control())
            .take(48)
            .collect();
        let token = secret();
        let mut next = self.auth.clone();
        next.phone = Some(name);
        next.token_hash = Some(hash(&token));
        if !self.store.save(&next) {
            self.error = true;
            return Err(StatusCode::INTERNAL_SERVER_ERROR);
        }
        self.error = false;
        self.auth = next;
        self.last_seen = Some(Instant::now());
        self.pairing = None;
        Ok(Json(json!({"token":token})))
    }

    fn disable(&mut self, revoke: bool) {
        self.pairing = None;
        self.server = None;
        self.last_seen = None;
        let mode = if revoke {
            DisableMode::Revoke
        } else {
            DisableMode::Pause
        };
        mode.apply(&mut self.auth);
        self.pending_disable = Some(mode);
        self.retry_save();
        self.next_check = Instant::now();
    }

    pub fn settings(&mut self, ui: &mut egui::Ui, lang: Language) {
        let t = |en, ru| tr(lang, en, ru);
        style::full_card(ui, |ui| {
            style::section(ui, t("Mobile control", "Мобильное управление"));
            let enabled = self.auth.network.is_some();
            if !enabled {
                egui::ComboBox::from_id_salt("network")
                    .selected_text(
                        self.selected
                            .as_ref()
                            .map(|i| i.ip.to_string())
                            .unwrap_or_else(|| t("No private IPv4", "Нет частного IPv4").into()),
                    )
                    .show_ui(ui, |ui| {
                        for i in &self.interfaces {
                            ui.selectable_value(
                                &mut self.selected,
                                Some(i.clone()),
                                format!("{} · {}", i.ip, i.name),
                            );
                        }
                    });
            }
            let mut active = enabled;
            if ui
                .add_enabled(
                    !self.storage_blocked() && (enabled || self.selected.is_some()),
                    egui::Checkbox::new(
                        &mut active,
                        t("Allow on home network", "Разрешить в домашней сети"),
                    ),
                )
                .changed()
            {
                if active {
                    let mut auth = self.auth.clone();
                    auth.network = self.selected.clone();
                    self.error = auth.init().is_err() || !self.store.save(&auth);
                    if !self.error {
                        self.auth = auth;
                        self.next_check = Instant::now();
                    }
                } else {
                    self.disable(false);
                }
            }
            if self.error {
                let message = if self.storage_blocked() {
                    t(
                        "Mobile access is blocked. Storage is unavailable or disable is not confirmed. Do not restart until Retry succeeds.",
                        "Мобильный доступ заблокирован. Хранилище недоступно или отключение не подтверждено. Не перезапускайте до успешного повтора.",
                    )
                } else {
                    t(
                        "Cannot save mobile credentials. Check Credential Manager before restarting.",
                        "Не удалось сохранить доступ. Проверьте диспетчер учётных данных до перезапуска.",
                    )
                };
                ui.colored_label(style::AMBER, message);
                if ui.button(t("Retry", "Повторить")).clicked() {
                    self.retry_save();
                }
            }
            if let Some(server) = &self.server {
                let ip = server.network.ip;
                ui.monospace(format!("{ip}:{PORT}"));
                if self.auth.phone.is_none() {
                    ui.label(t(
                        "Scan only with your phone. The paired device can start paid Pods.",
                        "Сканируйте только своим телефоном. Он сможет запускать платные Pods.",
                    ));
                    if ui.button(t("New QR code", "Новый QR-код")).clicked() {
                        self.pairing = Pairing::new(ui.ctx(), &self.auth, ip);
                    }
                    if let Some(p) = &self.pairing {
                        let scale = (ui.available_width() / p.texture.size_vec2().x)
                            .floor()
                            .clamp(1., 4.);
                        ui.image((p.texture.id(), p.texture.size_vec2() * scale));
                        ui.label(format!(
                            "{} {} {}",
                            t("Expires in", "Осталось"),
                            p.expires
                                .saturating_duration_since(Instant::now())
                                .as_secs(),
                            t("s", "с")
                        ));
                        if ui.button(t("Cancel", "Отмена")).clicked() {
                            self.pairing = None;
                        }
                    }
                }
            } else if enabled {
                ui.colored_label(
                    style::AMBER,
                    t(
                        "Waiting for private interface or free port 18443",
                        "Ожидание сети или свободного порта 18443",
                    ),
                );
            }
            if let Some(name) = &self.auth.phone {
                ui.label(format!("{} · {name}", t("Paired", "Сопряжено")));
                if let Some(last) = self.last_seen {
                    ui.label(format!(
                        "{} {} {}",
                        t("Last request", "Последний запрос"),
                        last.elapsed().as_secs(),
                        t("s", "с")
                    ));
                }
                if ui
                    .add_enabled(
                        !self.storage_blocked(),
                        style::danger(t("Revoke access", "Отозвать доступ")),
                    )
                    .clicked()
                {
                    self.disable(true);
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn paired_remote() -> (Remote, String) {
        let mut remote = Remote::new();
        remote.auth.init().unwrap();
        remote.auth.network = Some(Network {
            name: "home".into(),
            adapter: "home".into(),
            ip: Ipv4Addr::new(192, 168, 7, 10),
            mask: Ipv4Addr::new(255, 255, 255, 0),
        });
        let token = secret();
        remote.auth.phone = Some("Android".into());
        remote.auth.token_hash = Some(hash(&token));
        assert!(remote.store.save(&remote.auth));
        (remote, token)
    }

    #[test]
    fn failed_revoke_cannot_restore_old_pairing_after_restart() {
        let (mut remote, token) = paired_remote();
        remote.store.fail_save = true;
        remote.disable(true);
        assert!(remote.error && remote.storage_blocked());
        assert!(!remote.auth.authorized(&token));
        assert!(remote.store.load().unwrap().authorized(&token));
        assert!(remote.store.read_pending().unwrap() == Some(DisableMode::Revoke));

        // Recreate the application with the same on-disk marker and keyring.
        let mut remote = Remote::with_store(remote.store);
        assert!(remote.error && remote.storage_blocked());
        assert!(remote.auth.network.is_none());
        assert!(remote.auth.key.is_empty());
        assert!(!remote.auth.authorized(&token));
        remote.reconcile(&egui::Context::default(), true);
        assert!(remote.server.is_none());
        remote.retry_save();
        assert!(remote.storage_blocked());

        remote.store.fail_save = false;
        remote.retry_save();
        assert!(!remote.error && !remote.storage_blocked());
        assert!(remote.store.read_pending().unwrap().is_none());
        let remote = Remote::with_store(remote.store);
        assert!(!remote.auth.authorized(&token));
        assert!(remote.auth.network.is_none());
    }

    #[test]
    fn failed_pause_preserves_pairing_but_blocks_network_after_restart() {
        let (remote, token) = paired_remote();
        let key = remote.auth.key.clone();
        let mut remote = Remote::with_store(remote.store);
        assert!(remote.auth.authorized(&token));
        assert_eq!(remote.auth.key, key);
        assert!(remote.auth.network.is_some());

        remote.store.fail_save = true;
        remote.disable(false);
        assert!(remote.storage_blocked());
        assert!(remote.store.load().unwrap().network.is_some());
        remote.store.fail_load = true;
        let mut remote = Remote::with_store(remote.store);
        assert!(remote.storage_blocked());
        assert!(remote.auth.network.is_none());
        remote.retry_save();
        assert!(remote.storage_blocked());

        remote.store.fail_load = false;
        remote.store.fail_save = false;
        remote.retry_save();
        assert!(!remote.error && !remote.storage_blocked());
        let remote = Remote::with_store(remote.store);
        assert!(remote.auth.network.is_none());
        assert!(remote.auth.authorized(&token));
        assert_eq!(remote.auth.key, key);
    }

    #[test]
    fn unreadable_disable_marker_blocks_startup_without_overwriting_keyring() {
        let (remote, token) = paired_remote();
        fs::write(remote.store.marker().unwrap(), b"invalid").unwrap();
        let mut remote = Remote::with_store(remote.store);
        assert!(remote.storage_blocked());
        assert!(!remote.auth.authorized(&token));
        remote.retry_save();
        assert!(remote.storage_blocked());
        assert!(remote.store.load().unwrap().authorized(&token));
    }

    #[test]
    fn restrict_to_selected_private_subnet() {
        let net = Network {
            name: "home".into(),
            adapter: "home".into(),
            ip: Ipv4Addr::new(192, 168, 7, 10),
            mask: Ipv4Addr::new(255, 255, 255, 0),
        };
        assert!(net.contains(Ipv4Addr::new(192, 168, 7, 5)));
        for ip in ["192.168.8.5", "127.0.0.1", "8.8.8.8", "10.0.0.1"] {
            assert!(!net.contains(ip.parse().unwrap()));
        }
    }

    #[test]
    fn pairing_expires_is_single_use_and_revocable() {
        let mut remote = Remote::new();
        remote.auth.init().unwrap();
        let generate = || {
            Pairing::new(
                &egui::Context::default(),
                &remote.auth,
                Ipv4Addr::new(10, 0, 0, 1),
            )
            .unwrap()
        };
        let mut expired = generate();
        let fresh = generate();
        expired.expires = Instant::now();
        let old = json!({"code":expired.code});
        remote.pairing = Some(expired);
        assert_eq!(remote.pair(&old).unwrap_err(), StatusCode::UNAUTHORIZED);
        let body = json!({"code":fresh.code,"name":"Android"});
        remote.pairing = Some(fresh);
        assert!(remote.pair(&old).is_err());
        let reply = remote.pair(&body).unwrap().0;
        let token = reply["token"].as_str().unwrap();
        assert!(remote.auth.authorized(token));
        assert!(!remote.auth.authorized(&secret()));
        assert!(remote.pair(&body).is_err());
        let persisted = serde_json::to_string(&remote.auth).unwrap();
        assert!(!persisted.contains(token));
        let restored: Credentials = serde_json::from_str(&persisted).unwrap();
        assert!(restored.authorized(token));
        assert_eq!(
            remote.auth.key_pair().unwrap().public_key_der(),
            restored.key_pair().unwrap().public_key_der()
        );
        remote.disable(true);
        assert!(!remote.auth.authorized(token));
    }
}
