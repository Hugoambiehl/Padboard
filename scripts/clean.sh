#!/usr/bin/env bash
# Keeps the project's build outputs small (the dev PC is short on disk):
# removes Rust build files not used for 7 days (cargo-sweep, installed on
# first use) in target/ and target/e2e/, and every Android build output
# (Gradle rebuilds them). Sources, keystores and tracked files are never
# touched: only folders git ignores are deleted.
#
#   scripts/clean.sh            sweep Rust (7 days) + Android build outputs
#   scripts/clean.sh --all      cargo clean instead of the sweep
#
# Refuses to run while cargo, rustc or Gradle builds.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"
# shellcheck source=/dev/null
[[ -f "$HOME/.cargo/env" ]] && source "$HOME/.cargo/env"

all=0
case "${1:-}" in
  "") ;;
  --all) all=1 ;;
  *) echo "usage: scripts/clean.sh [--all]" >&2; exit 2 ;;
esac

if pgrep -x cargo >/dev/null || pgrep -x rustc >/dev/null \
  || pgrep -f 'org.gradle.wrapper.GradleWrapperMain' >/dev/null; then
  echo "clean: a build is running (cargo, rustc or Gradle): try again once it ends" >&2
  exit 1
fi

before=$(du -sh . | cut -f1)

if ((all)); then
  cargo clean
else
  if ! command -v cargo-sweep >/dev/null; then
    echo "clean: installing cargo-sweep (MIT)"
    cargo install cargo-sweep --locked
  fi
  cargo sweep --time 7
  # The e2e build has its own target directory (scripts/desktop-e2e.sh).
  if [[ -d target/e2e ]]; then
    CARGO_TARGET_DIR="$ROOT/target/e2e" cargo sweep --time 7
  fi
fi

# Android build outputs, only where git ignores them.
for dir in apps/android/build apps/android/.gradle apps/android/.kotlin \
  apps/android/app/build; do
  if [[ -e "$dir" ]] && git check-ignore -q "$dir/"; then
    rm -rf "${dir:?}"
    echo "clean: removed $dir"
  fi
done

echo "clean: $before -> $(du -sh . | cut -f1)"
