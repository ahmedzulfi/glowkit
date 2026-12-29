# Minnow

A small native window for the Docker you already run. Start, stop, restart and remove containers,
follow their logs, and watch CPU and memory live.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../../assets/readme/minnow-night.webp">
  <img src="../../assets/readme/minnow-day.webp" alt="Minnow showing a Compose project with live CPU charts on the left, and the memory, CPU and logs of one container on the right">
</picture>

It is one Rust program built with [glowkit](../../README.md) and egui. There is no web view, no
account and no telemetry. It talks to the Docker API on your machine and to nothing else.

## Get it

```bash
cargo install --git https://github.com/ahmedzulfi/glowkit minnow
```

You need an engine that is already running: Docker, OrbStack, Colima, Rancher Desktop or Podman.
Minnow looks at `DOCKER_HOST`, then your current `docker context`, then the usual sockets.

## Size

| On the same Mac | Version | Size on disk | Memory when idle |
|---|---|---|---|
| **Minnow** | 0.1.0 | **3.9 MB** | **38 MB** |
| Podman Desktop | 1.31.0 | 526 MB | 606 MB |
| Docker Desktop | 4.103.0 | 2.28 GB | not measured |

This is not a like for like race. **Docker Desktop includes the engine, a Linux virtual machine,
Kubernetes, builds, volumes, extensions and much more.** Minnow is only the window, so you still
need an engine next to it. Podman Desktop is the closer comparison, since its app does not include
the engine either.

How it was measured: 29 December 2026, on a GitHub Actions Mac (Apple M1, virtual, 7 GB, macOS 15.8). Size is
`du -sk` on each `.app`. Memory is the footprint that Activity Monitor shows, added up over every
process of the app, one minute after opening, with no engine running for either app. With five
containers streaming stats and logs, Minnow used about 3 MB more (checked on Linux). Docker Desktop
was only weighed, not opened, because running it needs a virtual machine, which these Macs don't offer. The script is
[`scripts/measure-macos.sh`](scripts/measure-macos.sh) and it runs in
[CI](../../.github/workflows/minnow.yml), so you can check it.

## What it does not do

- No image pulls or builds, volumes, networks, `exec` or Compose up and down. Use the `docker`
  command for those.
- Images are listed, not managed.
- It does not start an engine for you.
- Tested by hand on Linux with Docker 29. It builds and passes its tests on macOS and Windows, but
  has had little real use there yet. Please open an issue if something is off.

## Build it

```bash
cargo run --release -p minnow                 # run it
cargo build --profile small -p minnow         # the small build measured above
./apps/minnow/scripts/bundle-macos.sh         # Minnow.app, on a Mac
```

The code is about 1,700 lines: `engine.rs` speaks HTTP to the Docker API with the standard library,
`hub.rs` keeps the lists, stats and logs fresh in the background, `look.rs` is the theme and
`view.rs` is the window.

Minnow is not affiliated with Docker, Inc. Docker is their trademark. Claude helped build it.
The fonts are Schibsted Grotesk and JetBrains Mono, both under the SIL Open Font License.
