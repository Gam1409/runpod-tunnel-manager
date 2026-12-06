//! Explicit, bounded bootstrap via an already trusted RunPod SSH gateway.
use std::{
    io::Write,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};
const SCRIPT: &str = r#"set -eu
[ "$(id -u)" = 0 ] || { echo 'Bootstrap requires root'; exit 11; }
if ! command -v sshd >/dev/null 2>&1 && [ ! -x /usr/sbin/sshd ]; then
  command -v apt-get >/dev/null 2>&1 || { echo 'Unsupported image: no apt-get'; exit 12; }
  export DEBIAN_FRONTEND=noninteractive
  apt-get -o Acquire::Retries=1 update
  apt-get -y -o Acquire::Retries=1 install openssh-server
fi
umask 077
mkdir -p /root/.ssh /run/sshd
chmod 700 /root/.ssh
touch /root/.ssh/authorized_keys
chmod 600 /root/.ssh/authorized_keys
grep -qxF "$BOOTSTRAP_PUBLIC_KEY" /root/.ssh/authorized_keys || printf '%s\n' "$BOOTSTRAP_PUBLIC_KEY" >> /root/.ssh/authorized_keys
ssh-keygen -A
SSHD=/usr/sbin/sshd
[ -x "$SSHD" ] || SSHD="$(command -v sshd)"
# Dedicated validated configuration; preserve the image's existing config.
cat > /run/runpod-tunnel-sshd.conf <<'SSHD_CONFIG'
Port 22
ListenAddress 0.0.0.0
PermitRootLogin prohibit-password
PubkeyAuthentication yes
PasswordAuthentication no
KbdInteractiveAuthentication no
AllowTcpForwarding local
AuthorizedKeysFile .ssh/authorized_keys
PidFile /run/runpod-tunnel-sshd.pid
SSHD_CONFIG
"$SSHD" -t -f /run/runpod-tunnel-sshd.conf
if command -v pgrep >/dev/null 2>&1 && pgrep -x sshd >/dev/null; then
  echo 'Existing sshd preserved; verify direct SSH and authentication.'
else
  "$SSHD" -f /run/runpod-tunnel-sshd.conf
fi
echo 'RUNPOD_SSH_SETUP_COMPLETE'
"#;
pub fn validate_login(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 256
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        && !s.starts_with('-')
}
pub fn run_gateway(client: &crate::api::Client, id: &str, key_name: &str) -> Result<(), String> {
    let p = client.pod(id)?;
    if p.id != id || p.status != "RUNNING" {
        return Err("Pod must already be running".into());
    }
    let login = p
        .gateway
        .as_deref()
        .ok_or("RunPod did not provide a supported SSH Gateway address")?;
    run(login, key_name)
}
fn run(login: &str, key_name: &str) -> Result<(), String> {
    if !validate_login(login) {
        return Err(
            "Enter the gateway username from RunPod Connect (before @ssh.runpod.io).".into(),
        );
    }
    let key = crate::vault::add_to_agent(key_name)?;
    let script = format!("export BOOTSTRAP_PUBLIC_KEY='{key}'\n{SCRIPT}\n");
    let mut c = Command::new("ssh");
    c.args([
        "-T",
        "-o",
        "BatchMode=yes",
        "-o",
        "StrictHostKeyChecking=yes",
        "-o",
        "ConnectTimeout=10",
        "-o",
        "ServerAliveInterval=15",
        "-o",
        "ServerAliveCountMax=3",
    ])
    .arg(format!("{login}@ssh.runpod.io"))
    .arg("sh -s")
    .stdin(Stdio::piped())
    .stdout(Stdio::null())
    .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x08000000);
    }
    let mut child = c.spawn().map_err(|_| "Cannot launch gateway SSH")?;
    #[cfg(windows)]
    let _job = match crate::job::Job::attach(&child) {
        Ok(j) => j,
        Err(e) => {
            let _ = child.kill();
            let _ = child.wait();
            return Err(e);
        }
    };
    let write_result = child
        .stdin
        .take()
        .ok_or("Missing SSH stdin")
        .and_then(|mut s| {
            s.write_all(script.as_bytes())
                .map_err(|_| "Gateway closed stdin")
        });
    if write_result.is_err() {
        let _ = child.kill();
        let _ = child.wait();
        return Err("Could not send bootstrap script".into());
    }
    let deadline = Instant::now() + Duration::from_secs(180);
    loop {
        match child.try_wait() {
            Ok(Some(s)) => {
                return if s.success() {
                    Ok(())
                } else {
                    Err(format!("Gateway bootstrap exited: {s}. Check gateway shell support, host key, root and apt."))
                }
            }
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(250)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("Bootstrap timed out or failed; remote operation may still be running. Inspect Pod before retrying.".into());
            }
        }
    }
}
pub fn run_exec(client: &crate::api::Client, id: &str, key_name: &str) -> Result<(), String> {
    let public = crate::vault::public(key_name)?;
    let p = client.pod(id)?;
    if p.status != "RUNNING" {
        return Err("Pod must already be running".into());
    }
    if p.port.is_none() {
        return Err(
            "Expose TCP port 22 in RunPod first; modifying mapping may restart the container"
                .into(),
        );
    }
    let v = client.exec(
        id,
        &["sh", "-c", SCRIPT],
        Some(serde_json::json!({"BOOTSTRAP_PUBLIC_KEY":public})),
    )?;
    if v["timedOut"].as_bool() == Some(true) {
        return Err("Bootstrap may still be running remotely. Inspect the Pod and try Connect once SSH is ready; do not repeat installation blindly.".into());
    }
    if v["exitCode"].as_i64() != Some(0)
        || !v["stdout"]
            .as_str()
            .unwrap_or("")
            .contains("RUNPOD_SSH_SETUP_COMPLETE")
    {
        return Err(format!(
            "SSH bootstrap failed (exit {:?}); inspect Pod logs or use gateway fallback",
            v["exitCode"]
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn login_validation() {
        assert!(validate_login("pod-abc_123"));
        assert!(!validate_login("-oProxyCommand"));
        assert!(!validate_login("a@b"));
        assert!(!validate_login("a;id"));
    }
}
