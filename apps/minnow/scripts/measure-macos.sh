#!/usr/bin/env bash
# The numbers in apps/minnow/README.md: size on disk of Minnow, Docker Desktop and Podman Desktop,
# and idle memory of Minnow and Podman Desktop, all on the same Mac. Neither Docker Desktop nor its
# terms are touched: its disk image is only opened to weigh the app inside.
#
#   ./apps/minnow/scripts/bundle-macos.sh && ./apps/minnow/scripts/measure-macos.sh OUT_DIR
set -euo pipefail
out="${1:?output folder}"
mkdir -p "$out"
out="$(cd "$out" && pwd)"
minnow="$(cd "$(dirname "$0")/../../.." && pwd)/target/small/Minnow.app"
work="$(mktemp -d)"
arch="$(uname -m)"
[[ $arch == arm64 ]] && docker_arch=arm64 || { docker_arch=amd64; arch=x64; }

version() { defaults read "$1/Contents/Info" CFBundleShortVersionString; }
row() { echo "$1 | $2 | $3" | tee -a "$out/numbers.txt"; }

{
  sw_vers
  sysctl -n machdep.cpu.brand_string hw.memsize
} > "$out/machine.txt"

curl -fsSL --retry 3 -o "$work/docker.dmg" "https://desktop.docker.com/mac/main/$docker_arch/Docker.dmg"
podman_url="$(gh api repos/podman-desktop/podman-desktop/releases/latest --jq ".assets[].browser_download_url" \
  | grep -E "podman-desktop-[0-9.]+-$arch\.dmg$" | head -1)"
curl -fsSL --retry 3 -o "$work/podman.dmg" "$podman_url"
mkdir "$work/docker" "$work/podman"
hdiutil attach -quiet -nobrowse -readonly -mountpoint "$work/docker" "$work/docker.dmg"
hdiutil attach -quiet -nobrowse -readonly -mountpoint "$work/podman" "$work/podman.dmg"

row "app" "version" "size on disk (KB, du -sk)"
docker_app="$work/docker/Docker.app"
podman_app="$work/podman/Podman Desktop.app"
cp -R "$podman_app" "$work/"
row "Minnow" "$(version "$minnow")" "$(du -sk "$minnow" | cut -f1)"
row "Docker Desktop" "$(version "$docker_app")" "$(du -sk "$docker_app" | cut -f1)"
row "Podman Desktop" "$(version "$podman_app")" "$(du -sk "$podman_app" | cut -f1)"

# Memory as Activity Monitor counts it (physical footprint), over the app and all its helpers,
# a minute after opening, window in front, no container engine running for either.
memory() {
  local name="$1" bundle="$2" pids
  open -n "$bundle"
  sleep 60
  pids="$(pgrep -f "$bundle/Contents" | sort -u)"
  screencapture -x "$out/${name// /-}.png" || true
  # shellcheck disable=SC2086
  footprint $pids > "$out/${name// /-}-footprint.txt" 2>&1 || true
  # shellcheck disable=SC2086
  ps -o pid=,rss=,comm= -p "$(echo $pids | tr ' ' ',')" > "$out/${name// /-}-ps.txt"
  row "$name" "$(wc -w <<< "$pids" | tr -d ' ') processes" \
    "$(grep -E 'Footprint' "$out/${name// /-}-footprint.txt" | tail -1 | tr -s ' =')"
  # shellcheck disable=SC2086
  kill $pids 2> /dev/null || true
  sleep 3
}
row "app" "processes" "idle memory (footprint)"
memory "Minnow" "$minnow"
memory "Podman Desktop" "$work/Podman Desktop.app"

# the window must really have been drawn: look for the fish's orange in the picture of the screen
sips -s format bmp "$out/Minnow.png" --out "$work/screen.bmp" > /dev/null
row "Minnow window drawn" "orange pixels" "$(python3 - "$work/screen.bmp" <<'PY'
import struct, sys
b = open(sys.argv[1], "rb").read()
start, bits = struct.unpack_from("<I", b, 10)[0], struct.unpack_from("<H", b, 28)[0] // 8
px = b[start:]
print(sum(1 for i in range(0, len(px) - 2, bits) if px[i + 2] > 215 and 55 < px[i + 1] < 125 and px[i] < 70))
PY
)"

hdiutil detach -quiet "$work/docker" || true
hdiutil detach -quiet "$work/podman" || true
