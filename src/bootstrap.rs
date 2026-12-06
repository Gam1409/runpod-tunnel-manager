//! Explicit, bounded bootstrap via an already trusted RunPod SSH gateway.
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom, Write},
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
const COMPLETE: &str = "RUNPOD_SSH_SETUP_COMPLETE";
const OUTPUT_LIMIT: u64 = 4096;

fn require_direct_port(port: Option<u16>) -> Result<(), String> {
    if port.is_none() {
        return Err(
            "Expose TCP port 22 in RunPod first; modifying mapping may restart the container"
                .into(),
        );
    }
    Ok(())
}

pub fn run_gateway(client: &crate::api::Client, id: &str, key_name: &str) -> Result<(), String> {
    let p = client.pod(id)?;
    run(gateway_login(&p, id)?, key_name)
}

fn gateway_login<'a>(p: &'a crate::api::Pod, id: &str) -> Result<&'a str, String> {
    if p.id != id || p.status != "RUNNING" {
        return Err("Pod must already be running".into());
    }
    require_direct_port(p.port)?;
    p.gateway
        .as_deref()
        .ok_or_else(|| "RunPod did not provide a supported SSH Gateway address".into())
}

fn has_completion_marker(stdout: &str) -> bool {
    stdout.lines().any(|line| line == COMPLETE)
}

// Use files rather than undrained pipes: apt and SSH can produce more than a
// pipe buffer while we poll the child. Only the last few KiB enter the journal.
fn read_tail(file: &mut File) -> std::io::Result<String> {
    let len = file.metadata()?.len();
    let start = len.saturating_sub(OUTPUT_LIMIT);
    let mut bytes = Vec::new();
    if start > 0 {
        // Read one preceding byte to avoid accepting a truncated line as a marker.
        file.seek(SeekFrom::Start(start - 1))?;
        let mut previous = [0];
        file.read_exact(&mut previous)?;
        file.take(OUTPUT_LIMIT).read_to_end(&mut bytes)?;
        if previous[0] != b'\n' {
            let skip = bytes
                .iter()
                .position(|&b| b == b'\n')
                .map_or(bytes.len(), |i| i + 1);
            bytes.drain(..skip);
        }
    } else {
        file.seek(SeekFrom::Start(0))?;
        file.take(OUTPUT_LIMIT).read_to_end(&mut bytes)?;
    }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

fn captured_tail(file: &mut File) -> String {
    read_tail(file).unwrap_or_else(|e| format!("[Cannot read SSH output: {e}]"))
}

fn gateway_error(reason: &str, stdout: &str, stderr: &str) -> String {
    fn clean(s: &str) -> String {
        let s: String = s
            .chars()
            .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
            .collect();
        if s.trim().is_empty() {
            "(empty)".into()
        } else {
            s.trim().into()
        }
    }
    format!(
        "{reason}\nSSH stderr (tail): {}\nSSH stdout (tail): {}",
        clean(stderr),
        clean(stdout)
    )
}

fn gateway_result(success: bool, status: &str, stdout: &str, stderr: &str) -> Result<(), String> {
    if !success {
        return Err(gateway_error(
            &format!("Gateway bootstrap failed ({status}). Check gateway shell support, host key, root and apt."),
            stdout,
            stderr,
        ));
    }
    if !has_completion_marker(stdout) {
        return Err(gateway_error(
            &format!("Gateway bootstrap failed ({status}): missing {COMPLETE}. Inspect Pod before retrying."),
            stdout,
            stderr,
        ));
    }
    Ok(())
}
fn run(login: &str, key_name: &str) -> Result<(), String> {
    if !validate_login(login) {
        return Err(
            "Enter the gateway username from RunPod Connect (before @ssh.runpod.io).".into(),
        );
    }
    let key = crate::vault::add_to_agent(key_name)?;
    let script = format!("export BOOTSTRAP_PUBLIC_KEY='{key}'\n{SCRIPT}\n");
    let mut stdout = tempfile::tempfile().map_err(|e| format!("Cannot capture SSH stdout: {e}"))?;
    let mut stderr = tempfile::tempfile().map_err(|e| format!("Cannot capture SSH stderr: {e}"))?;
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
    .stdout(Stdio::from(
        stdout
            .try_clone()
            .map_err(|e| format!("Cannot capture SSH stdout: {e}"))?,
    ))
    .stderr(Stdio::from(
        stderr
            .try_clone()
            .map_err(|e| format!("Cannot capture SSH stderr: {e}"))?,
    ));
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x08000000);
    }
    let mut child = c
        .spawn()
        .map_err(|e| format!("Cannot launch gateway SSH: {e}"))?;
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
    let outcome = if let Err(e) = write_result {
        Err(format!("Could not send bootstrap script: {e}"))
    } else {
        let deadline = Instant::now() + Duration::from_secs(180);
        loop {
            match child.try_wait() {
                Ok(Some(s)) => break Ok(s),
                Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(250)),
                Ok(None) => {
                    break Err("Gateway bootstrap timed out; remote operation may still be running. Inspect Pod before retrying.".into());
                }
                Err(e) => {
                    break Err(format!("Gateway bootstrap failed while waiting for SSH: {e}. Inspect Pod before retrying."));
                }
            }
        }
    };
    if outcome.is_err() {
        let _ = child.kill();
        let _ = child.wait();
    }
    #[cfg(windows)]
    drop(_job);
    let stdout = captured_tail(&mut stdout);
    let stderr = captured_tail(&mut stderr);
    match outcome {
        Ok(status) => gateway_result(status.success(), &status.to_string(), &stdout, &stderr),
        Err(reason) => Err(gateway_error(&reason, &stdout, &stderr)),
    }
}
pub fn run_exec(client: &crate::api::Client, id: &str, key_name: &str) -> Result<(), String> {
    let public = crate::vault::public(key_name)?;
    let p = client.pod(id)?;
    if p.status != "RUNNING" {
        return Err("Pod must already be running".into());
    }
    require_direct_port(p.port)?;
    let v = client.exec(
        id,
        &["sh", "-c", SCRIPT],
        Some(serde_json::json!({"BOOTSTRAP_PUBLIC_KEY":public})),
    )?;
    if v["timedOut"].as_bool() == Some(true) {
        return Err("Bootstrap may still be running remotely. Inspect the Pod and try Connect once SSH is ready; do not repeat installation blindly.".into());
    }
    if v["exitCode"].as_i64() != Some(0)
        || !has_completion_marker(v["stdout"].as_str().unwrap_or(""))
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
    fn running_pod() -> crate::api::Pod {
        crate::api::Pod {
            id: "pod".into(),
            name: "test".into(),
            status: "RUNNING".into(),
            cost: 0.0,
            host: Some("192.0.2.1".into()),
            port: Some(22022),
            actions: Vec::new(),
            gateway: Some("pod-abc_123".into()),
        }
    }

    #[test]
    fn gateway_requires_direct_port_before_ssh() {
        let mut p = running_pod();
        assert_eq!(gateway_login(&p, "pod").unwrap(), "pod-abc_123");
        p.port = None;
        assert!(gateway_login(&p, "pod")
            .unwrap_err()
            .contains("TCP port 22"));
    }

    #[test]
    fn gateway_requires_running_matching_pod_and_login() {
        let mut p = running_pod();
        assert!(gateway_login(&p, "other").is_err());
        p.status = "EXITED".into();
        assert!(gateway_login(&p, "pod").is_err());
        p.status = "RUNNING".into();
        p.gateway = None;
        assert!(gateway_login(&p, "pod").is_err());
    }

    #[test]
    fn gateway_success_requires_exit_zero_and_stdout_marker() {
        assert!(gateway_result(
            true,
            "0",
            "apt output\r\nRUNPOD_SSH_SETUP_COMPLETE\r\n",
            ""
        )
        .is_ok());
        let err = gateway_result(true, "0", "gateway banner", COMPLETE).unwrap_err();
        assert!(err.contains("missing RUNPOD_SSH_SETUP_COMPLETE"));
        assert!(err.contains("gateway banner"));
        assert!(gateway_result(true, "0", "not RUNPOD_SSH_SETUP_COMPLETE", "").is_err());
        let err =
            gateway_result(false, "255", COMPLETE, "Host key verification failed.").unwrap_err();
        assert!(err.contains("255"));
        assert!(err.contains("Host key verification failed."));
    }

    #[test]
    fn capture_keeps_tail_and_does_not_accept_truncated_marker() {
        let mut f = tempfile::tempfile().unwrap();
        f.write_all(&[b'x'; OUTPUT_LIMIT as usize * 2])
            .unwrap();
        writeln!(f, "\n{COMPLETE}").unwrap();
        let tail = read_tail(&mut f).unwrap();
        assert!(tail.len() <= OUTPUT_LIMIT as usize);
        assert!(has_completion_marker(&tail));

        let mut f = tempfile::tempfile().unwrap();
        f.write_all(b"prefix").unwrap();
        writeln!(f, "{COMPLETE}").unwrap();
        f.write_all(&[b'x'; OUTPUT_LIMIT as usize - COMPLETE.len() - 1])
            .unwrap();
        assert!(!has_completion_marker(&read_tail(&mut f).unwrap()));
    }

    #[test]
    fn login_validation() {
        assert!(validate_login("pod-abc_123"));
        assert!(!validate_login("-oProxyCommand"));
        assert!(!validate_login("a@b"));
        assert!(!validate_login("a;id"));
    }
}
