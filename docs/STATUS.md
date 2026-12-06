# MVP scope
This first implementation uses native egui rather than Tauri/Svelte to reduce setup and dependencies. Windows credential storage, REST v1 Pod discovery, SSH forwarding, bounded retries, health checks and explicit stop are implemented. The API contract must be validated against a live account before release. No GPU is started by the app.

## First connection
Install Windows OpenSSH Client. Use the RunPod console to verify the direct SSH host fingerprint and enroll it in your local known_hosts via a normal interactive SSH connection. The app deliberately refuses unknown/changed host keys; it never disables verification. Use an agent or an accessible key; batch mode cannot prompt for passphrases.

## Pending
Automatic SSH bootstrap through an authorized exec/gateway channel, fresh mapping discovery on reconnect, balance display, tray, persistent profiles, authenticated embedding test, crash-safe process containment, installer and full integration tests. Current reconnect uses the last refreshed mapping. Stop may erase container data. No automatic stop on app exit. No claim of production readiness.
