#!/usr/bin/env bash
# Fails when an ELF file needs a glibc symbol version newer than MAX, or
# glibc's private symbols. Used on the ETS2 / ATS module (#93): the game
# loads it inside Steam's runtime, whose glibc can be older than the one
# of the PC that built it.
#
#   scripts/check-glibc.sh FILE MAX     e.g. scripts/check-glibc.sh libpadboard_scs.so 2.31
set -euo pipefail

file=${1:?usage: check-glibc.sh FILE MAX}
max=${2:?usage: check-glibc.sh FILE MAX}

needs=$(readelf -W -V "$file" | grep -oE 'GLIBC_[A-Z0-9_.]+' | sort -u || true)
if [ -z "$needs" ]; then
  echo "::error::$file needs no glibc version: not a dynamically linked glibc file?"
  exit 1
fi
if grep -qx GLIBC_PRIVATE <<<"$needs"; then
  echo "::error::$file needs GLIBC_PRIVATE symbols"
  exit 1
fi
versions=$(sed 's/^GLIBC_//' <<<"$needs" | sort -V)
newest=$(tail -1 <<<"$versions")
echo "$file needs glibc $(paste -sd ' ' <<<"$versions") (newest $newest, allowed $max)"
if [ "$(printf '%s\n%s\n' "$newest" "$max" | sort -V | tail -1)" != "$max" ]; then
  echo "::error::$file needs glibc $newest, newer than $max:"
  readelf -W --dyn-syms "$file" | awk '{print $8}' | grep -E "@GLIBC_" |
    while read -r sym; do
      v=${sym##*@GLIBC_}
      if [ "$(printf '%s\n%s\n' "$v" "$max" | sort -V | tail -1)" != "$max" ]; then
        echo "  $sym"
      fi
    done
  exit 1
fi
