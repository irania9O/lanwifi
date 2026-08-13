#!/bin/sh
set -eu
ROOT="$(CDPATH= cd -- "$(dirname "$0")" && pwd)"
cd "$ROOT"

BIN="$ROOT/target/release/lanwifi"
DEBUG_BIN="$ROOT/target/debug/lanwifi"

if [ -x "$BIN" ]; then
  APP="$BIN"
elif [ -x "$DEBUG_BIN" ]; then
  APP="$DEBUG_BIN"
else
  echo "building…"
  cargo build --release
  APP="$BIN"
fi

if [ "$(id -u)" -ne 0 ]; then
  exec sudo -E LANWIFI_ROOT="$ROOT" "$APP" "$@"
fi

exec env LANWIFI_ROOT="$ROOT" "$APP" "$@"
