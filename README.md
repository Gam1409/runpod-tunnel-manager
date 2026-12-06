# RunPod Tunnel Manager
Native Rust/egui desktop app for Windows 10/11. v0.3 development build.

- Named profiles with arbitrary localhost forwards and per-service probes.
- SSH keys in Windows Credential Manager, loaded via ssh-add into Windows OpenSSH Agent.
- RunPod Pod discovery, bounded reconnect with fresh mapping, explicit stop confirmation.
- Opt-in gateway bootstrap for Debian/Ubuntu containers without sshd.

Build: `cargo build --release`. See [setup and limitations](docs/STATUS.md).
