# MVP scope
This first implementation uses native egui rather than Tauri/Svelte to reduce setup and dependencies. Windows credential storage, REST v1 Pod discovery, SSH forwarding, bounded retries, health checks and explicit stop are implemented. The API contract must be validated against a live account before release. No GPU is started by the app.

## First connection
Install Windows OpenSSH Client. Use the RunPod console to verify the direct SSH host fingerprint and enroll it in your local known_hosts via a normal interactive SSH connection. The app deliberately refuses unknown/changed host keys; it never disables verification. Use an agent or an accessible key; batch mode cannot prompt for passphrases.

## Pending
Automatic SSH bootstrap through an authorized exec/gateway channel, fresh mapping discovery on reconnect, balance display, tray, persistent profiles, authenticated embedding test, crash-safe process containment, installer and full integration tests. Current reconnect uses the last refreshed mapping. Stop may erase container data. No automatic stop on app exit. No claim of production readiness.

## v0.2 gateway bootstrap
Explicit confirmation, trusted gateway host key, matching local public key, Debian/Ubuntu apt support, no systemd requirement, bounded local SSH execution. The gateway login must be copied from the selected Pod's Connect panel. This path requires gateway support for noninteractive remote commands; some gateways may only support interactive shells. No direct Exec REST endpoint is assumed. The public TCP port 22 mapping and direct host fingerprint enrollment remain prerequisites. Existing sshd configuration is preserved. A timeout cannot guarantee cancellation of remote package installation. Reconnect refreshes Pod mappings. Live bootstrap is not yet tested.
