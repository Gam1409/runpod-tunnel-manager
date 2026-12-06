# RunPod Tunnel Manager
Native Rust desktop app for Windows 10/11. v0.5 development build.
Named configurable tunnel profiles, credential vault, SSH agent, direct SSH with fresh RunPod REST v2 discovery, approved Exec bootstrap, gateway fallback, balance, bilingual UI, tray, JSON import/export and Windows installer CI.
Build: `cargo build --release`. See [setup and limitations](docs/STATUS.md).

Version 0.5: refreshed purple-cube visual identity, readable dashboard, onboarding, status table and matching application/tray/setup icons.

0.5.1: fixed page headings and independent scroll positions, compact dashboard, split-view profile library/editor, timestamped searchable journal, improved localization. Existing purple cube identity retained.

0.5.2: explicitly confirmed start of an existing stopped Pod. Fresh state and compute-rate checks before the paid action; no automatic start or paid retries. Refreshes provisioning status.

0.5.3: native key file picker, .pub companion resolution, private-key paste, validated public/private pair, SHA256 fingerprints, agent status and inline import feedback.
