#!/usr/bin/env bash
# Pins Virtual Display Driver (Windows extended screen, #20) to a release
# of VirtualDrivers/Virtual-Display-Driver: version, URL, SHA-256 and size
# in apps/desktop/src-tauri/src/vdd/mod.rs. The x64 driver is the asset
# named VirtualDisplayDriver-x86.Driver.Only.zip (sic, release 25.7.23).
#
#   scripts/vdd-pin.sh --check   # is the pinned asset still the one GitHub serves?
#   scripts/vdd-pin.sh <tag>     # pin another release (prints its DriverVer)
#
# --check fails when the pinned release or asset is gone, or when the asset
# changed (size, GitHub's digest, or the SHA-256 of the download). A newer
# release is only reported: moving to it needs the Windows tests first
# (docs/windows-test-plan.md, the extended screen). Run weekly by
# .github/workflows/vdd.yml. After pinning, update DRIVER_VERSION by hand
# from the DriverVer printed, and check the signatures on Windows.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
file="$root/apps/desktop/src-tauri/src/vdd/mod.rs"
repo="VirtualDrivers/Virtual-Display-Driver"
asset="VirtualDisplayDriver-x86.Driver.Only.zip"
api="https://api.github.com/repos/$repo/releases"
work="$(mktemp -d)"
trap 'rm -rf -- "$work"' EXIT

auth=()
if [[ -n "${GITHUB_TOKEN:-}" ]]; then auth=(-H "Authorization: Bearer $GITHUB_TOKEN"); fi
pinned() { sed -n "s/^pub const $1: [^=]* = \"\\{0,1\\}\\([^\";]*\\)\"\\{0,1\\};/\\1/p" "$file"; }

mode="${1:-}"
if [[ -z "$mode" ]]; then
  echo "usage: $0 --check | <tag>" >&2
  exit 2
fi
tag="$(pinned VERSION)"
[[ "$mode" == "--check" ]] || tag="$mode"

curl -sSfL "${auth[@]}" -o "$work/release.json" "$api/tags/$tag" \
  || { echo "GONE: release $tag not found on GitHub" >&2; exit 1; }
curl -sSfL "${auth[@]}" -o "$work/latest.json" "$api/latest" || true
read -r url size digest latest < <(python3 -I - "$work/release.json" "$work/latest.json" "$asset" <<'PY'
import json, sys
release = json.load(open(sys.argv[1], encoding="utf-8"))
try:
    latest = json.load(open(sys.argv[2], encoding="utf-8")).get("tag_name", "?")
except Exception:
    latest = "?"
for a in release.get("assets", []):
    if a["name"] == sys.argv[3]:
        digest = (a.get("digest") or "-").removeprefix("sha256:")
        print(a["browser_download_url"], a["size"], digest, latest)
        break
else:
    print("- 0 - " + latest)
PY
)
echo "Release $tag: $asset, $size bytes, digest $digest; GitHub's latest release: $latest"
[[ "$url" != "-" ]] || { echo "GONE: release $tag has no $asset" >&2; exit 1; }
[[ "$url" == "https://github.com/$repo/releases/download/$tag/$asset" ]] \
  || { echo "unexpected URL: $url" >&2; exit 1; }

curl -sSfL -o "$work/vdd.zip" "$url"
sha256="$(sha256sum "$work/vdd.zip" | cut -d' ' -f1)"
[[ "$(stat -c %s "$work/vdd.zip")" == "$size" ]] || { echo "the download's size differs from GitHub's" >&2; exit 1; }
[[ "$digest" == "-" || "$digest" == "$sha256" ]] || { echo "the download's SHA-256 differs from GitHub's digest" >&2; exit 1; }

if [[ "$mode" == "--check" ]]; then
  ok=1
  [[ "$(pinned URL)" == "$url" ]] || { echo "CHANGED: the URL is now $url" >&2; ok=0; }
  pinned_size="$(pinned SIZE)"; pinned_size="${pinned_size//_/}"
  [[ "$pinned_size" == "$size" ]] || { echo "CHANGED: GitHub says $size bytes, $pinned_size are pinned" >&2; ok=0; }
  [[ "$(pinned SHA256)" == "$sha256" ]] || { echo "CHANGED: the asset's SHA-256 is $sha256, $(pinned SHA256) is pinned" >&2; ok=0; }
  [[ "$latest" == "$tag" || "$latest" == "?" ]] || echo "Note: a newer release exists ($latest); moving to it needs the Windows tests."
  if (( ok )); then
    echo "The pin is GitHub's current asset (size, digest and SHA-256 checked)."
    exit 0
  fi
  echo "Every extended screen install is refused: pin again, check the signatures on Windows, release." >&2
  exit 1
fi

unzip -p "$work/vdd.zip" 'VirtualDisplayDriver/MttVDD.inf' | iconv -f utf-16 -t utf-8 2>/dev/null \
  | grep -i '^DriverVer' || echo "DriverVer not found: read MttVDD.inf by hand" >&2
python3 -I - "$file" "$tag" "$url" "$sha256" "$size" <<'PY'
import re, sys
path, version, url, sha256, size = sys.argv[1:]
text = open(path, encoding="utf-8").read()
for pattern, value in [
    (r'(pub const VERSION: &str = ")[^"]*(";)', version),
    (r'(pub const URL: &str = ")[^"]*(";)', url),
    (r'(pub const SHA256: &str = ")[^"]*(";)', sha256),
    (r"(pub const SIZE: u64 = )[0-9_]+(;)", f"{int(size):_}"),
]:
    text, n = re.subn(pattern, lambda m: m.group(1) + value + m.group(2), text)
    if n != 1:
        sys.exit(f"cannot update {pattern} in {path}")
open(path, "w", encoding="utf-8").write(text)
print(f"Pinned {version}: {url}, {size} bytes, SHA-256 {sha256}. Update DRIVER_VERSION by hand.")
PY
