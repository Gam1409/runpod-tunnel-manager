# v0.4 development build
Migrated from retired REST v1 to documented v2: https://docs.runpod.io/api-reference-v2/overview ; list pagination, direct SSH mapping, stop action, prepaid balance, authorized Pod Exec bootstrap. No paid Pod creation/start or automatic stop.

## Setup
Install Windows OpenSSH Client and start OpenSSH Authentication Agent. Use scoped account API key with Pod read and billing read; stop requires Pod action permission, bootstrap requires Terminal permission. Import OpenSSH private key plus matching .pub, select key in profile. The private key stays in Windows Credential Manager and is passed to ssh-add over stdin. For direct SSH a temporary PUBLIC key file selects the identity in the agent; this file is deleted when the tunnel drops. Encrypted keys require interactive ssh-add. Verify host fingerprints via trusted RunPod access before enrolling in known_hosts. Never disable host verification. Port 22/tcp must be mapped. Bootstrap via Exec is explicit, does not depend on existing SSH, may return timedOut while remote installation continues. Do not retry blindly. Gateway fallback needs manually verified login and remote shell support.

## Features
Named editable profiles; configurable ports, health paths and enabled forwards; JSON exchange (identity reference deliberately omitted); atomic settings persistence; bilingual primary UI (diagnostics still English); dark/light; tray menu and minimize; periodic read-only balance; Windows Job Object for SSH and gateway children; bounded reconnect with fresh Pod detail; explicit stop; portable EXE and Inno Setup installer workflow.

## Limitations and acceptance
CI must pass for this commit. Windows tray, agent identity selection, job object assignment, installer and real REST/API/SSH tests have not been verified interactively. Some locked-down environments reject nested jobs; app fails closed. Job assignment occurs just after process creation. Health TCP checks only local listener; HTTP checks stronger. Existing sshd configuration preserved; bootstrap cannot guarantee installation completion after an API timeout. No automatic port mapping edits, automatic host-key trust, idle auto-stop, signed releases or fully localized error messages. Real cloud smoke test requires user approval. Test both a preconfigured SSH container and a clean Debian/Ubuntu image, no systemd, missing mapping, wrong key, host-key change, exhausted API permissions, reconnection, stopped Pod, duplicate ports, profile import/export, agent failure, and closing app with active SSH. A stopped Pod may still incur storage costs.

## Local contract tests
CI now tests REST v2 pagination, balance, stop request body, Exec timeout and permission errors against a loopback mock HTTP server. No account credentials or GPU required. Dashboard refreshes running Pod costs while connected, and allows explicit stop during a tunnel session. These tests are not a replacement for a real RunPod/Windows interactive smoke test.

## v0.5 UI refresh
Native egui theme, larger typography, Windows Segoe UI fallback, purple cube brand assets (SVG, multiresolution ICO and RGBA), window/taskbar/tray/setup integration, dashboard metric cards, Pod/profile pickers, tunnel table, first-run API-key onboarding. Windows visual smoke test still pending. No new paid actions.

## v0.5.1 UI polish
User screenshot feedback: headings previously scrolled away; profile list occupied full width and pushed editor down; journal lacked timestamps and filters. Page headings now stay above independent scroll areas; profiles have a compact library and editor; journal has timestamps, severity (heuristic for legacy messages), search and copy; dashboard uses smaller cards and collapsible SSH tools. Purple cube assets unchanged. No cloud actions added. Visual verification on Windows is pending.

## v0.5.2 start existing Pod
Uses documented POST /v2/pods/{id}/action with action=start and the API's actions/status fields. User confirms last known compute tariff; a fresh Pod lookup rejects rate increases or invalid status before the request. RunPod determines admission and final charges. The returned state is displayed; no automatic start on reconnect, no repeated paid action. Local mock tests cover accepted start, invalid lifecycle, price increase and 409 conflict. Live paid start is not tested.

## v0.5.3 key import UX
OpenSSH private keys are parsed locally; .pub selection resolves a neighboring private key, optional companion public key is checked against the parsed private key, and fingerprints are computed locally. Encrypted private keys require interactive ssh-add and system-agent profiles; Windows Credential Manager size constraints still apply. The private key input is masked and zeroized on successful import/clear/mode change; clipboard ownership is managed by Windows, so file import is preferable. Keys are never sent to RunPod during import. The first imported key is assigned to the selected profile if that profile was using the system agent. Agent checks do not contact a Pod. Deletion requires confirmation and leaves original files and existing agent identities intact. CI and live Windows smoke tests pending.

## CI quality policy
Compiler warnings are denied for this package via Cargo lints; fixes use explicit f32 stroke widths and remove obsolete, unused SSH helpers. Checkout and artifact actions use verified Node 24 versions. rustfmt check is advisory until the existing source is formatted; Clippy findings are initially advisory (cap-lints warn), while compiler errors and failed tests/builds still fail CI. Do not blanket-suppress new compiler warnings. A later formatting/lint baseline cleanup is required before making rustfmt and Clippy strict gates.

## v0.5.4 Gateway discovery
Reads ssh.proxy.username, host and port from REST v2. The fallback uses a fresh selected-Pod lookup; only the documented ssh.runpod.io:22 endpoint and a validated username are accepted. API-supplied shell command strings are never executed. Missing proxy metadata disables the fallback. Gateway shell support and trusted host-key enrollment still apply; direct SSH is required for local forwarding.

## v0.5.5
Compact profile editor with paired labels and fields, narrower picker, combined profile toolbar, and clearer tunnel terminology. Pod start, stop and SSH setup now use blocking egui modal confirmations; cancellation or Escape/backdrop closes without executing an action. Existing paid action rate and lifecycle checks remain. Visual Windows verification pending.

## Language selection
The Settings page uses a language dropdown with native names Русский and English. Existing settings remain compatible; selection updates the UI immediately and is persisted by Save settings.

## v0.5.7 multilingual interface
150 existing interface keys translated into German, French, Italian, Simplified Chinese, Japanese, Thai and Korean; Russian and English preserved. Dedicated localization module, backward compatible legacy russian boolean, language-specific Windows font fallback. Journal diagnostics still use Russian/English fallback and raw server messages; user-entered names unchanged. Native translation review, Windows glyph coverage and Thai complex-script shaping require visual verification.

## v0.5.8 dialog polish
Explicit 24-point modal frame padding (instead of the default compact popup), 12-point section separation, dedicated rate card with 14-point padding, right-aligned 42-point action buttons and a stronger backdrop. Gateway fallback has its own row for translated labels. Adds regression test for frame padding. Windows visual verification pending.

## v0.5.9 dashboard refinements
Collapsed-by-default dashboard tunnel section with status count and Add Tunnel action. A modal validates name, ports and health path before saving into the current profile; edits blocked during active connection. Metric cards stack at narrower widths. Text input padding standardized to 8 horizontal / 5 vertical egui points. Windows visual verification pending.

## v0.5.10 profile editor accordion
The profile tunnel group can be collapsed, and each individual tunnel is collapsed by default with a summary of its name, ports and enabled configuration state (not a live connection status). Add Tunnel stays in the group header and uses the existing validated modal; additions in Profiles are staged until Save, while dashboard additions retain immediate persistence. Editing remains disabled during active connections; inspection stays available. Nine languages and legacy profile data retained. Windows visual verification pending.

## v0.5.11 licensing
Project licensed GPL-3.0-only. Root LICENSE, Cargo SPDX metadata, bilingual README notices, installer license page and installed copy. Release workflow includes a project source snapshot from the build revision with Cargo.lock, license and checksums. Third-party license notices, GPL compatibility and corresponding-source completeness must be reviewed before external binary distribution; repository visibility is unchanged.

## v0.5.12 license gate
Mandatory pinned-tool license checks and generated notices/SBOM for Windows x64 including build dependencies. The same generated lock is used for audit/tests/build; release includes it. Cargo.lock is not yet committed. Embedded egui default fonts disabled; OS font fallback replaces them, including monospace. No blanket license exceptions; unexpected licensing blocks CI for review. Inno Setup and other non-Cargo resources require manual review. HTTP capacity failure is WARN, other 4xx/5xx errors ERROR; host-key failure stops automatic retries. Strict SSH host verification retained.

## v0.5.13
Host identity registration retrieves the Ed25519 public key through authenticated RunPod Exec and requests explicit approval for new or changed identity/endpoint. Approval is saved per Pod; OpenSSH uses an isolated temporary pinned known_hosts and empty config with strict checking. The system known_hosts is untouched. If Exec is unavailable, an already approved matching endpoint pin is retained; without a pin only strict system known_hosts may be used. Failed identity checks stop retries. License gate exceptions limited to reviewed option-ext 0.2.0 and webpki-roots 1.0.12; see LICENSE-AUDIT.md. CI and live Windows verification pending.

## v0.5.14 Windows OpenSSH session files
Fix reported `Can't open user config file ... Permission denied`. Replaced open NamedTempFile handles with closed, ordinary files in a per-session TempDir. Directory lifetime is retained until the child exits; strict host-key pinning remains unchanged. Windows-native OpenSSH regression test verifies config parsing (`ssh -G`), known_hosts lookup and public key readability without contacting a remote host. Deterministic config-access failures stop automatic reconnect. Actual user-machine connection remains to be verified.

## v0.5.15 Clippy cleanup
Applied verified rustfmt diffs from CI to 12 Rust files. Fixed possible_missing_else, op_ref, items_after_test_module and manual_clamp warnings from v0.5.13. Clippy is now mandatory with -D warnings; no lint suppression. Formatting check is mandatory. Compilation and Windows verification pending.
