#!/usr/bin/env bash
# Checks the ViGEmBus installer pinned for the Windows virtual game
# controller (#41) in apps/desktop/src-tauri/src/vigem/mod.rs: the release
# of nefarius/ViGEmBus, the asset's URL and size, GitHub's digest when it
# has one, and the SHA-256 of the download.
#
#   scripts/vigem-pin.sh --check
#
# Fails when the pinned release or asset is gone, or when the asset changed:
# every install would then be refused. The project is archived (November
# 2023): no newer release is expected; one would only be reported, moving
# to it needs the Windows tests first (docs/windows-test-plan.md, ViGEmBus),
# and a new pin is written by hand (VERSION, FILE_NAME, URL, SHA256, SIZE,
# DRIVER_VERSION). Run weekly by .github/workflows/vigem.yml.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
file="$root/apps/desktop/src-tauri/src/vigem/mod.rs"
repo="nefarius/ViGEmBus"
api="https://api.github.com/repos/$repo/releases"
work="$(mktemp -d)"
trap 'rm -rf -- "$work"' EXIT

[[ "${1:-}" == "--check" ]] || { echo "usage: $0 --check" >&2; exit 2; }

auth=()
if [[ -n "${GITHUB_TOKEN:-}" ]]; then auth=(-H "Authorization: Bearer $GITHUB_TOKEN"); fi
# `pub const NAME: type = value;`, the value on the same line or the next.
pinned() {
  python3 -I - "$file" "$1" <<'PY'
import re, sys
text = open(sys.argv[1], encoding="utf-8").read()
m = re.search(rf"pub const {sys.argv[2]}: [^=]+=\s*\"?([^\";]+)\"?;", text)
print(m.group(1).strip() if m else "")
PY
}

version="$(pinned VERSION)"
name="$(pinned FILE_NAME)"
pinned_url="$(pinned URL)"
pinned_sha="$(pinned SHA256)"
pinned_size="$(pinned SIZE)"; pinned_size="${pinned_size//_/}"
tag="v$version"

curl -sSfL "${auth[@]}" -o "$work/release.json" "$api/tags/$tag" \
  || { echo "GONE: release $tag not found on GitHub" >&2; exit 1; }
curl -sSfL "${auth[@]}" -o "$work/latest.json" "$api/latest" || true
read -r url size digest latest < <(python3 -I - "$work/release.json" "$work/latest.json" "$name" <<'PY'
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
echo "Release $tag: $name, $size bytes, digest $digest; GitHub's latest release: $latest"
[[ "$url" != "-" ]] || { echo "GONE: release $tag has no $name" >&2; exit 1; }

curl -sSfL -o "$work/vigem.exe" "$url"
sha256="$(sha256sum "$work/vigem.exe" | cut -d' ' -f1)"
[[ "$(stat -c %s "$work/vigem.exe")" == "$size" ]] || { echo "the download's size differs from GitHub's" >&2; exit 1; }
[[ "$digest" == "-" || "$digest" == "$sha256" ]] || { echo "the download's SHA-256 differs from GitHub's digest" >&2; exit 1; }

ok=1
[[ "$pinned_url" == "$url" ]] || { echo "CHANGED: the URL is now $url, $pinned_url is pinned" >&2; ok=0; }
[[ "$pinned_size" == "$size" ]] || { echo "CHANGED: GitHub says $size bytes, $pinned_size are pinned" >&2; ok=0; }
[[ "$pinned_sha" == "$sha256" ]] || { echo "CHANGED: the installer's SHA-256 is $sha256, $pinned_sha is pinned" >&2; ok=0; }
[[ "$latest" == "$tag" || "$latest" == "?" ]] || echo "Note: a newer release exists ($latest); moving to it needs the Windows tests."
if (( ok )); then
  echo "The pin is GitHub's current asset (size and SHA-256 checked)."
  exit 0
fi
echo "Every game controller driver install is refused: pin again, check on Windows, release." >&2
exit 1
