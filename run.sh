#!/bin/sh
set -eu
ROOT="$(CDPATH= cd -- "$(dirname "$0")" && pwd)"
cd "$ROOT"

MODE=tui
if [ "${1:-}" = "--gui" ] || [ "${1:-}" = "gui" ]; then
  MODE=gui
  shift
fi

if [ "$MODE" = "gui" ]; then
  BIN="$ROOT/target/release/lanwifi-gui"
else
  BIN="$ROOT/target/release/lanwifi"
fi

need_build=0
if [ ! -x "$BIN" ]; then
  need_build=1
elif find "$ROOT/src" "$ROOT/Cargo.toml" "$ROOT/Cargo.lock" -newer "$BIN" 2>/dev/null | grep -q .; then
  need_build=1
fi

if [ "$need_build" = 1 ]; then
  echo "building…"
  cargo build --release
fi
APP="$BIN"

SCHEME=
if [ "$MODE" = "gui" ] && [ -z "${LANWIFI_COLOR_SCHEME:-}" ]; then
  if command -v gsettings >/dev/null 2>&1; then
    gscheme=$(gsettings get org.gnome.desktop.interface color-scheme 2>/dev/null || true)
    case "$gscheme" in
      *dark*) SCHEME=dark ;;
      *light*) SCHEME=light ;;
    esac
  fi
  if [ -z "$SCHEME" ] && command -v gdbus >/dev/null 2>&1; then
    portal=$(gdbus call --session --dest org.freedesktop.portal.Desktop \
      --object-path /org/freedesktop/portal/desktop \
      --method org.freedesktop.portal.Settings.Read \
      org.freedesktop.appearance color-scheme 2>/dev/null || true)
    case "$portal" in
      *uint32\ 1*) SCHEME=dark ;;
      *uint32\ 2*) SCHEME=light ;;
    esac
  fi
  if [ -z "$SCHEME" ] && [ -f "${XDG_CONFIG_HOME:-$HOME/.config}/gtk-4.0/settings.ini" ]; then
    if grep -qiE 'gtk-application-prefer-dark-theme\s*=\s*(true|1)' \
      "${XDG_CONFIG_HOME:-$HOME/.config}/gtk-4.0/settings.ini"; then
      SCHEME=dark
    fi
  fi
fi

if [ "$(id -u)" -ne 0 ]; then
  if [ -n "$SCHEME" ]; then
    exec sudo -E LANWIFI_ROOT="$ROOT" LANWIFI_COLOR_SCHEME="$SCHEME" "$APP" "$@"
  fi
  exec sudo -E LANWIFI_ROOT="$ROOT" "$APP" "$@"
fi

if [ -n "$SCHEME" ]; then
  exec env LANWIFI_ROOT="$ROOT" LANWIFI_COLOR_SCHEME="$SCHEME" "$APP" "$@"
fi
exec env LANWIFI_ROOT="$ROOT" "$APP" "$@"
