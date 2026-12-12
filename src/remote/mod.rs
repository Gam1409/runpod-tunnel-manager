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
    net::Ipv4Addr,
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
    fn load() -> Self {
        Self::entry()
            .ok()
            .and_then(|e| e.get_password().ok())
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }
    fn save(&self) -> bool {
        let Ok(data) = serde_json::to_string(self) else {
            return false;
        };
        Self::entry().and_then(|e| e.set_password(&data)).is_ok()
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
        let auth = Credentials::load();
        Self {
            selected: auth.network.clone(),
            auth,
            server: None,
            pairing: None,
            interfaces: vec![],
            next_check: Instant::now(),
            last_seen: None,
            error: false,
            revision: secret(),
            snapshot: String::new(),
            issue: None,
        }
    }

    fn reconcile(&mut self, ctx: &egui::Context, showing_settings: bool) {
        if self.auth.network.is_none() && !showing_settings {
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
        if self.auth.phone.is_some()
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
        if !next.save() {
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
        self.auth.network = None;
        if revoke {
            self.auth = Credentials::default();
        }
        self.error = !self.auth.save();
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
                    enabled || self.selected.is_some(),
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
                    self.error = auth.init().is_err() || !auth.save();
                    if !self.error {
                        self.auth = auth;
                        self.next_check = Instant::now();
                    }
                } else {
                    self.disable(false);
                }
            }
            if self.error {
                ui.colored_label(style::AMBER, t(
                    "Cannot save mobile credentials. Check Credential Manager before restarting.",
                    "Не удалось сохранить доступ. Проверьте диспетчер учётных данных до перезапуска.",
                ));
                if ui.button(t("Retry", "Повторить")).clicked() {
                    self.error = !self.auth.save();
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
                    .add(style::danger(t("Revoke access", "Отозвать доступ")))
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
