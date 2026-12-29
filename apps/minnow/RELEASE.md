Minnow is a small window for the Docker you already run: start, stop, restart and remove containers, follow their logs, and see CPU and memory live.

It needs an engine (Docker, OrbStack, Colima, Rancher Desktop or Podman). It does not include one.

- **macOS (Apple silicon):** unzip and move Minnow to Applications. The app is not signed with an Apple developer account yet, so the first time macOS will refuse to open it: go to System Settings, Privacy & Security, and choose Open Anyway.
- **Windows:** unzip and run `minnow.exe`. SmartScreen may warn for the same reason.
- **Linux:** untar and run `./minnow`.

Or build it yourself: `cargo install --git https://github.com/ahmedzulfi/glowkit minnow`
