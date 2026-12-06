use serde::{Deserialize, Serialize};
use std::{collections::HashSet, fs, path::PathBuf};
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Forward {
    pub name: String,
    pub local: u16,
    pub remote: u16,
    pub enabled: bool,
    pub health_path: String,
}
impl Forward {
    pub fn new(name: &str, local: u16, remote: u16, health: &str) -> Self {
        Self {
            name: name.into(),
            local,
            remote,
            enabled: true,
            health_path: health.into(),
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Profile {
    pub name: String,
    pub identity: String,
    pub forwards: Vec<Forward>,
}
impl Profile {
    pub fn validate(&self) -> Result<(), String> {
        if self.name.trim().is_empty() {
            return Err("Profile name is empty".into());
        }
        let mut ports = HashSet::new();
        for f in self.forwards.iter().filter(|f| f.enabled) {
            if f.name.trim().is_empty() || f.local == 0 || f.remote == 0 {
                return Err("Tunnel needs a name and nonzero ports".into());
            }
            if !ports.insert(f.local) {
                return Err(format!("Duplicate local port {}", f.local));
            }
            if !f.health_path.is_empty()
                && (!f.health_path.starts_with('/')
                    || f.health_path.starts_with("//")
                    || f.health_path.chars().any(|c| c.is_control()))
            {
                return Err("Health path must be a relative HTTP path starting with /".into());
            }
        }
        if ports.is_empty() {
            return Err("Enable at least one tunnel".into());
        }
        Ok(())
    }
}
#[derive(Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub profiles: Vec<Profile>,
    pub keys: Vec<String>,
    pub selected: usize,
    pub dark: bool,
    pub russian: bool,
    pub language: Option<crate::i18n::Language>,
    pub trusted_hosts: Vec<crate::tunnel::HostTrust>,
}
impl Default for Settings {
    fn default() -> Self {
        let p = |name: &str, forwards: Vec<Forward>| Profile {
            name: name.into(),
            identity: String::new(),
            forwards,
        };
        Self {
            profiles: vec![
                p(
                    "llama.cpp + Embeddings",
                    vec![
                        Forward::new("LLM", 18000, 8000, "/health"),
                        Forward::new("Embeddings", 18001, 8001, "/health"),
                    ],
                ),
                p(
                    "llama.cpp",
                    vec![Forward::new("LLM", 18000, 8000, "/health")],
                ),
                p("KoboldCpp", vec![Forward::new("Kobold", 15001, 5001, "")]),
                p("ComfyUI", vec![Forward::new("ComfyUI", 18188, 8188, "")]),
                p(
                    "Ollama",
                    vec![Forward::new("Ollama", 11434, 11434, "/api/tags")],
                ),
                p("JupyterLab", vec![Forward::new("Jupyter", 18888, 8888, "")]),
            ],
            keys: vec![],
            selected: 0,
            dark: true,
            russian: true,
            language: None,
            trusted_hosts: vec![],
        }
    }
}
fn path() -> Result<PathBuf, String> {
    directories::ProjectDirs::from("io", "RunPodTunnelManager", "RunPodTunnelManager")
        .map(|p| p.config_dir().join("settings.json"))
        .ok_or("Cannot locate configuration directory".into())
}
impl Settings {
    pub fn language(&self) -> crate::i18n::Language {
        self.language.unwrap_or(if self.russian {
            crate::i18n::Language::Russian
        } else {
            crate::i18n::Language::English
        })
    }
    pub fn set_language(&mut self, language: crate::i18n::Language) {
        self.language = Some(language);
        self.russian = language == crate::i18n::Language::Russian;
    }
    pub fn load() -> Result<Self, String> {
        let p = path()?;
        match fs::read_to_string(p) {
            Ok(s) => {
                let mut v: Self = serde_json::from_str(&s).map_err(|_| "Invalid settings JSON")?;
                if v.profiles.is_empty() {
                    v.profiles = Self::default().profiles;
                }
                v.selected = v.selected.min(v.profiles.len() - 1);
                Ok(v)
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e.to_string()),
        }
    }
    pub fn save(&self) -> Result<(), String> {
        let p = path()?;
        fs::create_dir_all(p.parent().ok_or("Invalid settings path")?)
            .map_err(|e| e.to_string())?;
        let data = serde_json::to_vec_pretty(self).map_err(|e| e.to_string())?;
        let mut tmp = tempfile::NamedTempFile::new_in(p.parent().ok_or("Invalid settings path")?)
            .map_err(|e| e.to_string())?;
        use std::io::Write;
        tmp.write_all(&data).map_err(|e| e.to_string())?;
        tmp.as_file().sync_all().map_err(|e| e.to_string())?;
        tmp.persist(p).map_err(|e| e.error.to_string())?;
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn duplicate_ports() {
        let mut p = Settings::default().profiles.remove(0);
        p.forwards[1].local = p.forwards[0].local;
        assert!(p.validate().is_err());
        p.forwards[1].enabled = false;
        assert!(p.validate().is_ok());
    }
    #[test]
    fn roundtrip() {
        let s = Settings::default();
        let v: Settings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(v.profiles[0].forwards.len(), 2);
    }
}

pub fn import_profile(data: &str) -> Result<Profile, String> {
    if data.len() > 131072 {
        return Err("Profile JSON exceeds 128 KiB".into());
    }
    let mut p: Profile = serde_json::from_str(data).map_err(|_| "Invalid profile JSON")?;
    if p.forwards.len() > 64 {
        return Err("At most 64 forwards per profile".into());
    }
    p.identity.clear();
    p.validate()?;
    Ok(p)
}
pub fn export_profile(p: &Profile) -> Result<String, String> {
    let mut p = p.clone();
    p.identity.clear();
    serde_json::to_string_pretty(&p).map_err(|e| e.to_string())
}
#[cfg(test)]
mod exchange_tests {
    use super::*;
    #[test]
    fn never_export_identity() {
        let mut p = Settings::default().profiles.remove(0);
        p.identity = "secret-key-name".into();
        let s = export_profile(&p).unwrap();
        assert!(!s.contains("secret-key-name"));
        assert!(import_profile(&s).unwrap().identity.is_empty());
    }
    #[test]
    fn reject_zero() {
        let mut p = Settings::default().profiles.remove(0);
        p.forwards[0].local = 0;
        assert!(p.validate().is_err());
    }
}

#[cfg(test)]
mod language_tests {
    use super::*;
    use crate::i18n::Language;
    #[test]
    fn legacy_migration() {
        let mut s: Settings = serde_json::from_str(r#"{"russian":false}"#).unwrap();
        assert_eq!(s.language(), Language::English);
        s.set_language(Language::Korean);
        let restored: Settings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(restored.language(), Language::Korean);
    }
}
