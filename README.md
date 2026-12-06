# RunPod Tunnel Manager

Desktop utility for Windows 10/11 to connect local AI clients to existing RunPod Pods via OpenSSH. Rust MVP. No automatic GPU provisioning.

Design: discover the public SSH mapping, forward localhost 18000 to remote 8000 and localhost 18001 to remote 8001, verify API health, reconnect on failures. SSH bootstrap for images without sshd must be explicitly authorized. See docs for limitations.
