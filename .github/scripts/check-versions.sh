#!/usr/bin/env bash
# Prints the shared version of every workspace crate and tauri.conf.json.
# Fails if they don't all match.
set -euo pipefail

versions=$(cargo metadata --no-deps --format-version 1 \
  | jq -r '.packages[] | "\(.name) \(.version)"')
versions+=$'\n'"tauri.conf.json $(jq -r .version crates/rulibre-gui/tauri.conf.json)"
echo "$versions" >&2

if [ "$(awk '{print $2}' <<<"$versions" | sort -u | wc -l)" -ne 1 ]; then
  echo "::error::Crate and tauri.conf.json versions differ" >&2
  exit 1
fi
awk 'NR==1 {print $2}' <<<"$versions"
