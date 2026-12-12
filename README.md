# RunPod Tunnel Manager

[English](README.md) · [Русский](README.ru.md) · [GPL-3.0](LICENSE)

<p align="center"><img src="assets/cube.svg" alt="Purple cube application icon" width="92"></p>

## About

A lightweight native Windows desktop application for managing secure SSH tunnels to RunPod GPU Pods. Connect local AI tools to remote model servers through stable localhost ports, reuse named connection profiles, and manage cloud spending without changing client settings every time a Pod is restarted.

Built with Rust and egui. Designed for Windows 10 and 11.

## Features

- Discover existing RunPod Pods using REST API v2; display state, hourly compute rates and prepaid balance.
- Explicitly start or stop an existing Pod, with confirmation before paid start and a fresh rate check.
- Named, editable tunnel profiles, configurable local/remote ports, optional service health probes, JSON import/export.
- Direct OpenSSH forwarding bound to localhost, fresh address discovery and bounded reconnect attempts.
- Import OpenSSH private keys (including selection of a matching .pub file), inspect SHA256 fingerprints, and use Windows Credential Manager and the system SSH agent.
- Prepare a container without sshd through authorized RunPod Exec; gateway fallback automatically resolves the selected Pod’s proxy username via REST v2 when available.
- Dark/light themes, Russian/English primary interface, timestamped journal and tray controls.
- Portable Windows executable and Inno Setup installer through GitHub Actions.

## Quick start

1. Download the portable archive or installer from a successful [Windows build](https://github.com/Gam1409/runpod-tunnel-manager/actions). GitHub authentication may be required.
2. Install the Windows OpenSSH Client and enable the OpenSSH Authentication Agent service if you plan to use saved keys.
3. Enter the **RunPod account API key** in Settings. It is not the inference server API key. Grant only the required permissions (Pod read, billing read; Pod actions and Terminal/Exec access when needed).
4. Import your SSH key or select the system agent. Register the corresponding public key with RunPod. Never upload the private key to RunPod.
5. Select a Pod and a profile. Make sure a direct public SSH mapping for 22/tcp is available. If sshd is missing, use the authorized SSH setup operation.
6. Verify the remote SSH host fingerprint through a trusted channel and enroll it in your local known_hosts. The app deliberately refuses unknown or changed host keys.
7. Click Connect once the Pod is running. Check service readiness, then configure the local AI client.

### Android remote control

Use RunPod Remote on Android 8+ and a desktop build with **Settings → Mobile control**. Connect the phone over Wi-Fi to the PC’s trusted home subnet. Select the private IPv4 interface on the PC, enable access, generate a QR code and scan it on the phone within two minutes. Keep a single desktop instance running. It can be minimized to the tray.

Anyone with the unlocked paired phone can approve billed starts, stop Pods and trust SSH keys. Verify fingerprints independently. Disconnecting tunnels does not stop billing. Use **Revoke access** on the PC to remove a lost phone. See [Android build and LAN setup](android/README.md).

### Example profiles

| Profile | Local → remote |
| --- | --- |
| llama.cpp + Embeddings | 18000 → 8000, 18001 → 8001 |
| llama.cpp | 18000 → 8000 |
| KoboldCpp | 15001 → 5001 |
| Ollama | 11434 → 11434 |
| ComfyUI | 18188 → 8188 |
| JupyterLab | 18888 → 8888 |

For the default llama.cpp profile, use `http://127.0.0.1:18000/v1` for OpenAI-compatible generation and `http://127.0.0.1:18001` for llama.cpp embeddings (append `/v1` when your client expects an OpenAI-compatible base URL).

## Security and billing

- Private credentials are stored in Windows Credential Manager, not profile JSON. Password-protected private keys currently require interactive loading into the system agent.
- Disconnecting SSH does **not** stop GPU billing. Stopped Pods may still incur storage charges.
- Starting a stopped Pod is a paid operation; available capacity and actual charges are determined by RunPod. No automatic GPU creation or paid start on reconnect.
- SSH bootstrap modifies a container after explicit approval. An Exec timeout does not guarantee cancellation of the remote command. Do not repeat an installation blindly.
- Stopping/recreating a Pod can erase its container disk. Persistent storage has separate billing.

## Build from source

Install the stable Rust toolchain, Windows MSVC build tools and Windows SDK.

```powershell
cargo test
cargo build --release
```

The executable is under `target/release/runpod-tunnel-manager.exe`. The CI also builds an Inno Setup installer. Compiler warnings are denied; formatting and Clippy are currently advisory while the existing baseline is cleaned up.

## Project status

Development build. Automated compilation and local tests do not replace interactive Windows and live RunPod testing. See [technical status and limitations](docs/STATUS.md) and [RunPod REST API v2 documentation](https://docs.runpod.io/api-reference-v2/overview).

## Interface languages
Russian, English, German, French, Italian, Simplified Chinese, Japanese, Thai and Korean. Asian scripts use installed Windows fonts; if missing, install the corresponding Windows language fonts. Technical diagnostics may remain in English; Thai text shaping is subject to the egui renderer.

## License

RunPod Tunnel Manager is licensed under the GNU General Public License, version 3 only (SPDX: `GPL-3.0-only`). See [LICENSE](LICENSE) for the complete terms. You may use, study, modify and redistribute the program under those terms. When conveying binaries, comply with the applicable corresponding-source requirements of GPLv3. Third-party components retain their respective licenses.

## Release compliance
The Windows CI runs mandatory cargo-deny license checks, cargo-about notices, and CycloneDX SBOM generation before packaging. The build uses a single generated Cargo.lock and includes it in release assets. Bundled egui default fonts are disabled; the application loads installed OS fonts. Generated reports do not replace manual review of third-party resources and the installer tooling before public distribution.
