#!/usr/bin/env bash
# Downloads the bundled cinematic / entertainment fonts via the Google Fonts CSS API.
# Requesting css2 without a browser UA returns TTF urls (no key needed).
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
DIRS=("$ROOT/src-tauri/assets/fonts" "$ROOT/public/fonts")

fetch() {
  local family="$1" weight="$2" out="$3"
  echo ">> Fetching $out ..."
  local css url
  css="$(curl -fsSL "https://fonts.googleapis.com/css2?family=${family}:wght@${weight}&display=swap")"
  url="$(printf '%s' "$css" | grep -oE 'https://fonts\.gstatic\.com/[^)]+\.ttf' | head -n1)"
  if [ -z "$url" ]; then echo "!! no ttf url for $out" >&2; exit 1; fi
  local tmp; tmp="$(mktemp --suffix=.ttf)"
  curl -fsSL -o "$tmp" "$url"
  for d in "${DIRS[@]}"; do mkdir -p "$d"; cp "$tmp" "$d/$out"; done
  rm -f "$tmp"
  echo "   ok -> $out ($(du -h "$ROOT/src-tauri/assets/fonts/$out" | cut -f1))"
}

fetch "Cinzel"        700 Cinzel-Bold.ttf
fetch "Montserrat"    700 Montserrat-Bold.ttf
fetch "Bebas+Neue"    400 BebasNeue-Regular.ttf
fetch "Poppins"       800 Poppins-ExtraBold.ttf
fetch "Luckiest+Guy"  400 LuckiestGuy-Regular.ttf
fetch "Oswald"        600 Oswald-SemiBold.ttf

echo "All fonts installed into src-tauri/assets/fonts and public/fonts"
