#!/usr/bin/env bash
# Publish every glowkit crate to crates.io in dependency order.
#
#   ./scripts/publish.sh            publish for real (needs CARGO_REGISTRY_TOKEN or `cargo login`)
#   ./scripts/publish.sh --dry-run  package and verify each crate without uploading
#   FROM=glowkit-ai ./scripts/publish.sh   start from a crate
#
# Safe to run again after a failure: versions already on crates.io are skipped.
#
# crates.io lets an account create 5 new crates at once and then 1 every 10 minutes, so the first
# release waits between crates and takes a little over 2 hours. When crates.io says "too many
# requests" the script waits (WAIT seconds, default 630) and tries that crate again. New versions
# of existing crates have a much higher limit and go straight through.
#
# --dry-run uses `cargo publish --workspace --dry-run` (cargo 1.90+), which packages and verifies
# every crate against a local overlay of its unpublished siblings, so all of them can be checked
# before anything is on crates.io. On older cargo it falls back to one crate at a time, where
# crates whose glowkit dependencies are not published yet can only be packaged, not verified.
set -euo pipefail
cd "$(dirname "$0")/.."

DRY_RUN=0
for arg in "$@"; do
  case "$arg" in
    --dry-run) DRY_RUN=1 ;;
    -h|--help) sed -n '2,20p' "$0"; exit 0 ;;
    *) echo "unknown argument: $arg" >&2; exit 2 ;;
  esac
done
WAIT="${WAIT:-630}"

version_of() {
  cargo metadata --no-deps --format-version 1 --locked | jq -r --arg n "$1" '.packages[] | select(.name == $n) | .version'
}

# Whether crates.io already has this exact version (read from the index cargo itself uses).
is_published() {
  curl -fsS --retry 3 "https://index.crates.io/${1:0:2}/${1:2:2}/$1" 2>/dev/null \
    | jq -e --arg v "$2" 'select(.vers == $v)' > /dev/null
}

# Publish one crate, waiting out the new-crate limit.
publish() {
  local crate="$1" version log try
  version="$(version_of "$crate")"
  if is_published "$crate" "$version"; then
    echo "==> $crate $version is already on crates.io"
    return
  fi
  log="$(mktemp)"
  local flags=(--locked)
  # its sources.bundle is generated and gitignored, which cargo counts as an uncommitted change
  # (the check above already made sure everything else is committed)
  [[ "$crate" == glowkit-cli ]] && flags+=(--allow-dirty)
  for try in 1 2 3 4 5; do
    echo "==> cargo publish -p $crate ($version)"
    # cargo waits until the index has the crate, so the next one can depend on it
    if cargo publish "${flags[@]}" -p "$crate" 2>&1 | tee "$log"; then
      return
    fi
    if ! grep -qiE '429|too many requests|published too many' "$log"; then
      echo "publishing $crate failed; fix it and run the script again" >&2
      return 1
    fi
    echo "    crates.io's limit for new crates; trying again in ${WAIT}s"
    sleep "$WAIT"
  done
  return 1
}

# Dependency order (each crate only depends on crates above it):
#   glowkit-core
#   leaf UI crates that need only glowkit-core
#   crates that build on those
#   the umbrella crate
#   the tools (no glowkit dependencies; last so the docs they point at are live)
CRATES=(
  glowkit-core
  glowkit-text
  glowkit-backgrounds
  glowkit-effects
  glowkit-components
  glowkit-charts
  glowkit-ai
  glowkit-blocks
  glowkit-motion
  glowkit-3d
  glowkit-canvas
  glowkit-interactions   # core, effects
  glowkit-agents         # core, effects, ai, charts
  glowkit-templates      # core, components, charts, text, ai, effects, backgrounds
  glowkit-stream         # core, ai (optional)
  glowkit                # everything above
  glowkit-mcp
  glowkit-cli
)

# The READMEs and docs are published with the crates, so they have to name crates.io by now.
if [[ $DRY_RUN == 0 ]] && ! python3 scripts/install-source.py --check crates.io; then
  echo "run python3 scripts/install-source.py crates.io, rebuild the website, and commit" >&2
  exit 1
fi

if [[ -n "$(git status --porcelain 2>/dev/null)" ]]; then
  echo "warning: the working tree has uncommitted changes" >&2
  [[ $DRY_RUN == 1 ]] || { echo "commit or stash them before publishing" >&2; exit 1; }
fi

# glowkit-cli ships every component's source in sources.bundle (see crates/glowkit-cli/build.rs).
# Regenerated every run so it always matches the sources being published.
echo "==> generating crates/glowkit-cli/sources.bundle"
GLOWKIT_CLI_WRITE_BUNDLE=1 cargo build --locked -q -p glowkit-cli

if [[ $DRY_RUN == 1 && -z "${FROM:-}" ]]; then
  echo "==> cargo publish --workspace --dry-run"
  if cargo publish --workspace --dry-run --locked --allow-dirty; then
    echo
    echo "dry run passed for: ${CRATES[*]}"
    exit 0
  fi
  echo "workspace dry run failed or is unsupported (cargo < 1.90); checking crates one by one" >&2
fi

started=0
[[ -z "${FROM:-}" ]] && started=1
passed=()
packaged=()
failed=()
for crate in "${CRATES[@]}"; do
  if [[ $started == 0 ]]; then
    [[ "$crate" == "$FROM" ]] && started=1 || continue
  fi
  if [[ $DRY_RUN == 1 ]]; then
    echo "==> cargo publish --dry-run -p $crate"
    if cargo publish --dry-run --locked -p "$crate" --allow-dirty; then
      passed+=("$crate")
    else
      echo "    dry run failed (expected while its glowkit dependencies are unpublished); checking it packages"
      if cargo package --list --locked -p "$crate" --allow-dirty > /dev/null; then
        packaged+=("$crate")
      else
        failed+=("$crate")
      fi
    fi
  else
    publish "$crate"
  fi
done

if [[ $DRY_RUN == 1 ]]; then
  echo
  echo "dry run passed:         ${passed[*]:-none}"
  echo "packaged (deps unpublished): ${packaged[*]:-none}"
  echo "failed:                 ${failed[*]:-none}"
  [[ ${#failed[@]} == 0 ]]
else
  echo "all crates published"
fi
