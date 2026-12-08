#!/usr/bin/env bash
# Builds the ETS2 / ATS module for Linux (#93) the way the game will load
# it: inside Valve's SDK of the runtime the native game runs in. Steam
# starts ETS2 and ATS (scout games) in « Steam Linux Runtime 1.0
# (scout) » by default since November 2024: scout's libraries in a
# soldier container, whose glibc is 2.31 (pressure-vessel uses the
# host's glibc only when it is newer). Linked against a newer glibc
# (22.04's), the module needs symbols such a PC lacks (pthread_* moved
# to GLIBC_2.34) and the game cannot load it. The SDK links against its
# own glibc 2.28; the check then refuses anything above 2.31.
#
#   scripts/scs-module-linux.sh          build: target/soldier/release/libpadboard_scs.so
#   scripts/scs-module-linux.sh --test   also run its tests in the SDK
#
# Needs Docker and the host's rustup (mounted in the container: the
# toolchain runs on any glibc >= 2.17). Bump the image with its digest:
#   docker pull registry.gitlab.steamos.cloud/steamrt/soldier/sdk:<version>
#   docker inspect --format '{{index .RepoDigests 0}}' <that image>
# Versions: https://repo.steampowered.com/steamrt-images-soldier/snapshots/
set -euo pipefail

IMAGE="registry.gitlab.steamos.cloud/steamrt/soldier/sdk:2.0.20261021.266042@sha256:ec4672229f3b5039bab002aeb5c8b7b3385915618e46b6beafff8ec7575cca35"
MAX_GLIBC=2.31

test=false
case "${1:-}" in
  "") ;;
  --test) test=true ;;
  *) echo "usage: $0 [--test]" >&2; exit 2 ;;
esac

root=$(cd "$(dirname "$0")/.." && pwd)
cargo_home=${CARGO_HOME:-$HOME/.cargo}
rustup_home=${RUSTUP_HOME:-$HOME/.rustup}

work='cargo build --release --locked -p padboard-scs-plugin'
if $test; then
  work="$work && cargo test --locked -p padboard-scs-plugin"
fi
work="ldd --version | head -1 && $work"

docker run --rm \
  --user "$(id -u):$(id -g)" \
  -v "$root:/src" -w /src \
  -v "$cargo_home:/cargo" -v "$rustup_home:/rustup" \
  -e CARGO_HOME=/cargo -e RUSTUP_HOME=/rustup -e HOME=/tmp \
  -e CARGO_TARGET_DIR=/src/target/soldier \
  -e PATH=/cargo/bin:/usr/local/bin:/usr/bin:/bin \
  "$IMAGE" bash -c "$work"

"$root/scripts/check-glibc.sh" "$root/target/soldier/release/libpadboard_scs.so" "$MAX_GLIBC"
