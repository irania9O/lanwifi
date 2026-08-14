#!/usr/bin/env bash
set -euo pipefail

ROOT="$(CDPATH= cd -- "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

VERSION="${VERSION:-${GITHUB_REF_NAME:-v0.1.0}}"
VERSION="${VERSION#v}"
MACHINE="$(uname -m)"

case "$MACHINE" in
  x86_64)
    TARGET="x86_64-unknown-linux-gnu"
    NFPM_ARCH="amd64"
    APPIMAGE_ARCH="x86_64"
    NFPM_TARBALL_ARCH="x86_64"
    ;;
  aarch64|arm64)
    TARGET="aarch64-unknown-linux-gnu"
    NFPM_ARCH="arm64"
    APPIMAGE_ARCH="aarch64"
    NFPM_TARBALL_ARCH="arm64"
    ;;
  *)
    echo "unsupported arch: $MACHINE" >&2
    exit 1
    ;;
esac

BIN="${ROOT}/target/release/lanwifi"
GUI="${ROOT}/target/release/lanwifi-gui"
if [[ ! -x "$BIN" ]]; then
  echo "missing $BIN — run cargo build --release first" >&2
  exit 1
fi
if [[ ! -x "$GUI" ]]; then
  echo "missing $GUI — run cargo build --release first" >&2
  exit 1
fi

DIST="${ROOT}/dist"
rm -rf "$DIST"
mkdir -p "$DIST"

cp "$BIN" "$DIST/lanwifi-${VERSION}-${MACHINE}"
chmod +x "$DIST/lanwifi-${VERSION}-${MACHINE}"
cp "$GUI" "$DIST/lanwifi-gui-${VERSION}-${MACHINE}"
chmod +x "$DIST/lanwifi-gui-${VERSION}-${MACHINE}"

stage="lanwifi-${VERSION}-${TARGET}"
mkdir -p "$DIST/$stage"
cp "$BIN" "$GUI" README.md LICENSE config.example.toml run.sh "$DIST/$stage/"
tar -C "$DIST" -czf "$DIST/${stage}.tar.gz" "$stage"
rm -rf "$DIST/$stage"

tmpl="$(mktemp)"
export VERSION NFPM_ARCH
sed -e "s/\${VERSION}/${VERSION}/g" -e "s/\${NFPM_ARCH}/${NFPM_ARCH}/g" \
  "$ROOT/packaging/nfpm.yaml.tmpl" > "$tmpl"

if ! command -v nfpm >/dev/null 2>&1; then
  echo "nfpm not found; installing locally"
  tmp="$(mktemp -d)"
  curl -sSL "https://github.com/goreleaser/nfpm/releases/download/v2.43.4/nfpm_2.43.4_Linux_${NFPM_TARBALL_ARCH}.tar.gz" \
    | tar -xz -C "$tmp" nfpm
  export PATH="$tmp:$PATH"
fi

nfpm pkg --config "$tmpl" --packager deb --target "$DIST"
nfpm pkg --config "$tmpl" --packager rpm --target "$DIST"
nfpm pkg --config "$tmpl" --packager archlinux --target "$DIST"
rm -f "$tmpl"

appdir="$DIST/AppDir"
rm -rf "$appdir"
mkdir -p "$appdir/usr/bin" "$appdir/usr/share/applications" \
  "$appdir/usr/share/icons/hicolor/scalable/apps" "$appdir/usr/share/lanwifi"
cp "$BIN" "$appdir/usr/bin/lanwifi"
cp "$GUI" "$appdir/usr/bin/lanwifi-gui"
cp "$ROOT/packaging/AppRun" "$appdir/AppRun"
chmod +x "$appdir/AppRun" "$appdir/usr/bin/lanwifi" "$appdir/usr/bin/lanwifi-gui"
cp "$ROOT/packaging/lanwifi.desktop" "$appdir/lanwifi.desktop"
cp "$ROOT/packaging/lanwifi.desktop" "$appdir/usr/share/applications/lanwifi.desktop"
cp "$ROOT/packaging/lanwifi.svg" "$appdir/lanwifi.svg"
cp "$ROOT/packaging/lanwifi.svg" "$appdir/usr/share/icons/hicolor/scalable/apps/lanwifi.svg"
cp "$ROOT/config.example.toml" "$appdir/usr/share/lanwifi/config.example.toml"

if ! command -v appimagetool >/dev/null 2>&1; then
  tool="$DIST/appimagetool"
  curl -sSL "https://github.com/AppImage/appimagetool/releases/download/continuous/appimagetool-${APPIMAGE_ARCH}.AppImage" \
    -o "$tool"
  chmod +x "$tool"
  APPIMAGE_EXTRACT_AND_RUN=1 "$tool" "$appdir" "$DIST/lanwifi-${VERSION}-${APPIMAGE_ARCH}.AppImage"
else
  appimagetool "$appdir" "$DIST/lanwifi-${VERSION}-${APPIMAGE_ARCH}.AppImage"
fi

rm -rf "$appdir" "$DIST/appimagetool"
ls -lh "$DIST"
