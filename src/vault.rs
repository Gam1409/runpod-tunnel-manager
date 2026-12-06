//! Store SSH private key material in the OS credential vault, never in settings.
use std::{
    io::Write,
    path::Path,
    process::{Command, Stdio},
};
use zeroize::Zeroizing;
fn entry(name: &str) -> Result<keyring::Entry, String> {
    if name.is_empty()
        || name.len() > 80
        || !name
            .chars()
            .all(|c| c.is_alphanumeric() || c == '-' || c == '_' || c == ' ')
    {
        return Err("Invalid key name".into());
    }
    keyring::Entry::new("RunPodTunnelManager-SSH", name)
        .map_err(|_| "Credential vault unavailable".into())
}
#[derive(Clone, Debug)]
pub struct KeyInfo {
    pub algorithm: String,
    pub fingerprint: String,
}
fn normalize_public(public: &ssh_key::PublicKey) -> Result<String, String> {
    let text = public.to_openssh().map_err(|_| "Invalid public key")?;
    Ok(text
        .split_whitespace()
        .take(2)
        .collect::<Vec<_>>()
        .join(" "))
}
fn describe(public: &ssh_key::PublicKey) -> KeyInfo {
    KeyInfo {
        algorithm: public.algorithm().as_str().to_owned(),
        fingerprint: public.fingerprint(ssh_key::HashAlg::Sha256).to_string(),
    }
}
fn parse_pair(private: &str, companion: Option<&str>) -> Result<(String, KeyInfo), String> {
    let private = private.trim();
    if !private.starts_with("-----BEGIN OPENSSH PRIVATE KEY-----") {
        return Err("Expected OpenSSH private key".into());
    }
    let key = ssh_key::PrivateKey::from_openssh(private.as_bytes())
        .map_err(|_| "Invalid OpenSSH private key")?;
    if key.is_encrypted() {
        return Err("Encrypted key: load it into the system SSH agent interactively".into());
    }
    let public = key.public_key();
    if let Some(text) = companion {
        let supplied = ssh_key::PublicKey::from_openssh(text.trim())
            .map_err(|_| "Invalid companion public key")?;
        if normalize_public(&supplied)? != normalize_public(public)? {
            return Err("Public and private keys do not match".into());
        }
    }
    let normalized = normalize_public(public)?;
    let kind = normalized.split_whitespace().next().unwrap_or("");
    if !matches!(
        kind,
        "ssh-ed25519"
            | "ssh-rsa"
            | "ecdsa-sha2-nistp256"
            | "ecdsa-sha2-nistp384"
            | "ecdsa-sha2-nistp521"
    ) {
        return Err("Unsupported SSH key algorithm".into());
    }
    Ok((normalized, describe(public)))
}
fn private_path(path: &Path) -> std::path::PathBuf {
    if path
        .extension()
        .and_then(|v| v.to_str())
        .is_some_and(|s| s.eq_ignore_ascii_case("pub"))
    {
        path.with_extension("")
    } else {
        path.to_path_buf()
    }
}
fn read_key(path: &Path) -> Result<Zeroizing<String>, String> {
    use std::io::Read;
    let file = std::fs::File::open(path).map_err(|_| "Cannot read private key file")?;
    let mut data = Zeroizing::new(String::new());
    file.take(131073)
        .read_to_string(&mut data)
        .map_err(|_| "Cannot read private key file")?;
    if data.len() > 131072 {
        return Err("Key file exceeds size limit".into());
    }
    Ok(data)
}
fn read_pair(path: &str) -> Result<(Zeroizing<String>, Option<Zeroizing<String>>), String> {
    let path = Path::new(path.trim());
    let private_path = private_path(path);
    let selected_public = path != private_path.as_path();
    if selected_public && !private_path.is_file() {
        return Err("Selected public key has no matching private key".into());
    }
    let private = read_key(&private_path)?;
    let mut pub_path = private_path.as_os_str().to_os_string();
    pub_path.push(".pub");
    let pub_path = std::path::PathBuf::from(pub_path);
    let companion_path = if selected_public { path } else { &pub_path };
    let companion = if selected_public || companion_path.exists() {
        Some(read_key(companion_path).map_err(|_| "Cannot read companion public key")?)
    } else {
        None
    };
    Ok((private, companion))
}
pub fn import(name: &str, path: &str) -> Result<KeyInfo, String> {
    let (private, companion) = read_pair(path)?;
    store(name, &private, companion.as_deref().map(String::as_str))
}
pub fn verify_file(path: &str) -> Result<KeyInfo, String> {
    let (private, companion) = read_pair(path)?;
    parse_pair(&private, companion.as_deref().map(String::as_str)).map(|(_, info)| info)
}
pub fn verify_text(private: &str) -> Result<KeyInfo, String> {
    if private.len() > 131072 {
        return Err("Key file exceeds size limit".into());
    }
    parse_pair(private, None).map(|(_, info)| info)
}
pub fn import_text(name: &str, private: &str) -> Result<KeyInfo, String> {
    if private.len() > 131072 {
        return Err("Key file exceeds size limit".into());
    }
    store(name, private, None)
}
fn store(name: &str, private: &str, companion: Option<&str>) -> Result<KeyInfo, String> {
    let e = entry(name)?;
    match e.get_password() {
        Ok(existing) => {
            drop(Zeroizing::new(existing));
            return Err("Key name already exists".into());
        }
        Err(keyring::Error::NoEntry) => {}
        Err(_) => return Err("Credential vault unavailable".into()),
    }
    let (public, info) = parse_pair(private, companion)?;
    // Keep the existing credential format compatible with older versions.
    let normalized = Zeroizing::new(format!("{}\n", private.trim()));
    let serialized = Zeroizing::new(
        serde_json::to_string(&(normalized.as_str(), public)).map_err(|_| "Cannot encode key")?,
    );
    e.set_password(&serialized)
        .map_err(|_| "Cannot save key (credential vault size limit or access error)")?;
    Ok(info)
}
pub fn info(name: &str) -> Result<KeyInfo, String> {
    let (_, public) = load(name)?;
    let p = ssh_key::PublicKey::from_openssh(&public).map_err(|_| "Invalid saved public key")?;
    Ok(describe(&p))
}
fn load(name: &str) -> Result<(Zeroizing<String>, String), String> {
    let data = Zeroizing::new(
        entry(name)?
            .get_password()
            .map_err(|_| "Saved SSH key not found")?,
    );
    let (private, public): (String, String) =
        serde_json::from_str(&data).map_err(|_| "Invalid saved key")?;
    Ok((Zeroizing::new(private), public))
}
pub fn public(name: &str) -> Result<String, String> {
    load(name).map(|(_, p)| p)
}
pub fn delete(name: &str) -> Result<(), String> {
    entry(name)?
        .delete_credential()
        .map_err(|_| "Cannot delete saved key".into())
}
/// Use the system agent. No temporary private-key file is written.
pub fn add_to_agent(name: &str) -> Result<String, String> {
    let (private, public) = load(name)?;
    let mut c = Command::new("ssh-add");
    c.arg("-")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x08000000);
    }
    let mut child = c
        .spawn()
        .map_err(|_| "Cannot launch ssh-add; enable Windows OpenSSH Authentication Agent")?;
    let wrote = child
        .stdin
        .take()
        .ok_or("Missing ssh-add stdin")
        .and_then(|mut s| {
            s.write_all(private.as_bytes())
                .map_err(|_| "ssh-add closed stdin")
        });
    if wrote.is_err() {
        let _ = child.kill();
        let _ = child.wait();
        return Err("Could not load key into agent".into());
    }
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    loop {
        match child.try_wait() {
            Ok(Some(s)) => {
                return if s.success() {
                    Ok(public)
                } else {
                    Err("ssh-add failed: check agent service or encrypted key; load passphrase-protected keys interactively".into())
                }
            }
            Ok(None) if std::time::Instant::now() < deadline => {
                std::thread::sleep(std::time::Duration::from_millis(100))
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("ssh-add timed out".into());
            }
        }
    }
}

pub fn check_agent() -> Result<bool, String> {
    let mut c = Command::new("ssh-add");
    c.arg("-l")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x08000000);
    }
    let mut child = c
        .spawn()
        .map_err(|_| "Cannot launch ssh-add; install Windows OpenSSH Client")?;
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(8);
    loop {
        match child.try_wait() {
            Ok(Some(s)) => {
                return match s.code() {
                    Some(0) => Ok(true),
                    Some(1) => Ok(false),
                    _ => Err("SSH agent unavailable; start OpenSSH Authentication Agent".into()),
                }
            }
            Ok(None) if std::time::Instant::now() < deadline => {
                std::thread::sleep(std::time::Duration::from_millis(100))
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("SSH agent check timed out".into());
            }
        }
    }
}
#[cfg(windows)]
pub fn start_agent() -> Result<bool, String> {
    use std::os::windows::process::CommandExt;
    let root = std::env::var_os("WINDIR").unwrap_or_else(|| "C:\\Windows".into());
    let powershell = std::path::PathBuf::from(root)
        .join("System32")
        .join("WindowsPowerShell")
        .join("v1.0")
        .join("powershell.exe");
    let command = r#"$ErrorActionPreference='Stop'
 try {
 $argsLine = '-NoProfile -NonInteractive -Command "$ErrorActionPreference=''Stop''; if ((Get-Service -Name ssh-agent).StartType -eq ''Disabled'') { Set-Service -Name ssh-agent -StartupType Manual }; Start-Service -Name ssh-agent"'
 $p=Start-Process -FilePath "$PSHOME\powershell.exe" -ArgumentList $argsLine -Verb RunAs -Wait -PassThru -ErrorAction Stop
 exit $p.ExitCode
 } catch { exit 1 }"#;
    let mut child = Command::new(powershell)
        .args(["-NoProfile", "-NonInteractive", "-Command", command])
        .creation_flags(0x08000000)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "Cannot request administrator privileges")?;
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(120);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                if !status.success() {
                    return Err("SSH agent start failed or UAC was cancelled".into());
                }
                return check_agent();
            }
            Ok(None) if std::time::Instant::now() < deadline => {
                std::thread::sleep(std::time::Duration::from_millis(200))
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("SSH agent start timed out; check the service manually".into());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pub_extension() {
        assert_eq!(
            private_path(Path::new("id_ed25519.pub")),
            Path::new("id_ed25519")
        );
        assert_eq!(
            private_path(Path::new("id_ed25519")),
            Path::new("id_ed25519")
        );
        assert_eq!(
            private_path(Path::new("test.key.PUB")),
            Path::new("test.key")
        );
    }
    #[test]
    fn reject_public_input() {
        assert!(parse_pair("ssh-ed25519 invalid", None).is_err());
    }
    #[test]
    fn malformed_private() {
        assert!(parse_pair("-----BEGIN OPENSSH PRIVATE KEY-----\ninvalid", None).is_err());
    }
    #[test]
    fn parse_pair_and_fingerprint() {
        use ssh_key::{private::Ed25519Keypair, private::KeypairData, LineEnding, PrivateKey};
        let key = PrivateKey::new(
            KeypairData::Ed25519(Ed25519Keypair::from_seed(&[7u8; 32])),
            "test",
        )
        .unwrap();
        let other = PrivateKey::new(
            KeypairData::Ed25519(Ed25519Keypair::from_seed(&[8u8; 32])),
            "other",
        )
        .unwrap();
        let private = key.to_openssh(LineEnding::LF).unwrap();
        let public = key.public_key().to_openssh().unwrap();
        let (_, info) = parse_pair(&private, Some(&public)).unwrap();
        assert_eq!(info.algorithm, "ssh-ed25519");
        assert!(info.fingerprint.starts_with("SHA256:"));
        assert!(parse_pair(&private, Some(&other.public_key().to_openssh().unwrap())).is_err());
        assert!(parse_pair(&private, None).is_ok());
    }
}
