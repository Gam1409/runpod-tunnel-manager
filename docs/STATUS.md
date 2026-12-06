# v0.3 development status

## Setup
Install Windows OpenSSH Client and enable/start the OpenSSH Authentication Agent service. In Settings enter the RunPod account API key (not the model API key). Refresh Pods in Overview. Import a local OpenSSH private key and matching .pub file in SSH keys, select that saved key in a profile, and save profiles. For encrypted private keys, load them interactively in the system agent instead and choose System SSH agent. Credential Manager has size limits; oversized keys can be used via system agent. The program does not write private keys into profiles or temporary files. Agent-loaded keys remain available to the system agent until removed by the user.

Verify the SSH host key through a trusted channel and enroll it in known_hosts before first connection; unknown/changed keys fail closed. For bootstrap, manually copy the exact gateway username from the selected Pod's Connect panel, ensure the trusted gateway supports noninteractive shell commands, and confirm the operation. Existing sshd configuration is preserved. Public TCP port 22 mapping is required for direct tunneling. Timeout does not guarantee remote installation cancellation.

## Implemented
Profile editing, cloning, deletion, JSON persistence, named forwards, configurable ports, optional HTTP probe paths, TCP probes, SSH key vault and agent loading, separate Overview/Profiles/Keys/Journal/Settings navigation, dark/light themes, fresh discovery and bounded retries, explicit stop, account balance request and estimated compute-only runtime, gateway bootstrap. Disconnect is not stop. No automatic GPU creation/start.

## Limitations
REST v1 balance endpoint is provisional and may return unavailable; the UI never invents a balance. API contract and gateway bootstrap need a real account test. TCP probe checks local forwarding socket only, not remote application readiness; HTTP probes are stronger. SSH agent can contain other keys; this build does not enforce exclusive use of the chosen key. Settings save is explicit, not atomic. No tray, installer, import/export UI, automatic host-key enrollment, remote Exec fallback, crash-safe Windows job object, or idle auto-stop yet. No production-ready claim. Windows CI must pass before use.

## REST v2 migration
RunPod retired REST v1 in November 2026. Migrated to https://api.runpod.io/v2 with paginated Pod listing, direct Pod detail, billing balance, Pod action and authenticated Exec bootstrap. Exec can time out while the remote install continues; do not retry blindly. Existing direct host-key verification and explicit gateway fallback remain. No paid Pod is started automatically. API contract: https://docs.runpod.io/api-reference-v2/overview and https://docs.runpod.io/api-reference-v2/pods/run-a-command-in-a-pod . Real account test pending.
