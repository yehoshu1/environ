#!/usr/bin/env bash
# Builds a portable AppImage. Build this on the oldest glibc baseline you support
# (the release workflow uses AlmaLinux 9, glibc 2.34) so the bundled binary runs on
# RHEL 9+, Ubuntu 22.04+, Debian 12+, Fedora and Arch.
#   ./packaging/build-appimage.sh
set -euo pipefail
umask 022

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

VERSION="$(awk -F'"' '/^version = / {print $2; exit}' Cargo.toml)"
ARCH="$(uname -m)"
OUT="$ROOT/dist"

# linuxdeploy and appimagetool continuous AppImages; override the URLs to pin/update.
LINUXDEPLOY_URL="${LINUXDEPLOY_URL:-https://github.com/linuxdeploy/linuxdeploy/releases/download/continuous/linuxdeploy-x86_64.AppImage}"
APPIMAGETOOL_URL="${APPIMAGETOOL_URL:-https://github.com/AppImage/appimagetool/releases/download/continuous/appimagetool-x86_64.AppImage}"

if [ "$ARCH" != "x86_64" ]; then
  echo "error: the AppImage build currently supports x86_64 only (got $ARCH)" >&2
  exit 1
fi

if ! command -v patchelf >/dev/null 2>&1; then
  echo "error: patchelf is required to bundle libraries into the AppImage" >&2
  echo "Install it with your distribution package manager or ./script/install-linux-deps.sh" >&2
  exit 1
fi

echo "==> Building release binary (Environ $VERSION, $ARCH)"
cargo build --release --locked -p environ-app
if [ ! -x target/release/environ ]; then
  echo "error: target/release/environ was not produced" >&2
  exit 1
fi

TOOLS="$ROOT/target/appimage-tools"
LD_DIR="$TOOLS/linuxdeploy"
LD_TOOL="$LD_DIR/squashfs-root/AppRun"
AT_DIR="$TOOLS/appimagetool"
AT_TOOL="$AT_DIR/squashfs-root/AppRun"

if [ ! -x "$LD_TOOL" ]; then
  rm -rf "$LD_DIR"
  mkdir -p "$LD_DIR"
  echo "==> Fetching linuxdeploy"
  curl -fsSL --retry 3 -o "$LD_DIR/linuxdeploy-x86_64.AppImage" "$LINUXDEPLOY_URL"
  chmod +x "$LD_DIR/linuxdeploy-x86_64.AppImage"
  (cd "$LD_DIR" && ./linuxdeploy-x86_64.AppImage --appimage-extract >/dev/null)
fi

if [ ! -x "$AT_TOOL" ]; then
  rm -rf "$AT_DIR"
  mkdir -p "$AT_DIR"
  echo "==> Fetching appimagetool"
  curl -fsSL --retry 3 -o "$AT_DIR/appimagetool-x86_64.AppImage" "$APPIMAGETOOL_URL"
  chmod +x "$AT_DIR/appimagetool-x86_64.AppImage"
  (cd "$AT_DIR" && ./appimagetool-x86_64.AppImage --appimage-extract >/dev/null)
fi

APPDIR="$ROOT/target/AppDir"
OUTDIR="$ROOT/target/appimage-out"
rm -rf "$APPDIR" "$OUTDIR"
mkdir -p "$APPDIR" "$OUTDIR"

echo "==> Assembling AppDir and bundling libraries with linuxdeploy"
# linuxdeploy copies the executable, desktop file, icon and non-system shared libraries,
# and generates AppRun. Both tools run without FUSE via their extracted squashfs-root.
NO_STRIP=1 "$LD_TOOL" \
  --appdir "$APPDIR" \
  --executable "$ROOT/target/release/environ" \
  --desktop-file "$ROOT/packaging/dev.environ.Environ.desktop" \
  --icon-file "$ROOT/packaging/icons/dev.environ.Environ.png"

# Carry the docs and AppStream metadata inside the AppImage as well.
install -Dm0644 "$ROOT/packaging/dev.environ.Environ.metainfo.xml" \
  "$APPDIR/usr/share/metainfo/dev.environ.Environ.metainfo.xml"
install -d "$APPDIR/usr/share/doc/environ"
for doc in README.md CHANGELOG.md SECURITY.md LICENSE docs/shell-matrix.md docs/safety-model.md; do
  install -m 0644 "$ROOT/$doc" "$APPDIR/usr/share/doc/environ/$(basename "$doc")"
done
install -Dm0644 "$ROOT/LICENSE" "$APPDIR/usr/share/licenses/environ/LICENSE"

# Keep permissions world-readable regardless of the caller's umask.
chmod -R a+rX "$APPDIR"
chmod a+rx "$APPDIR/AppRun"

APPIMAGE_NAME="Environ-${VERSION}-${ARCH}.AppImage"
TARGET="$OUT/$APPIMAGE_NAME"
mkdir -p "$OUT" "$OUTDIR"
echo "==> Packaging AppDir with appimagetool"
ARCH="$ARCH" VERSION="$VERSION" "$AT_TOOL" "$APPDIR" "$OUTDIR/$APPIMAGE_NAME"

APPIMAGE="$(find "$OUTDIR" -maxdepth 1 -type f -name '*.AppImage' | head -n 1)"
if [ -z "$APPIMAGE" ]; then
  echo "error: appimagetool did not produce an AppImage" >&2
  exit 1
fi

install -m 0755 "$APPIMAGE" "$TARGET"
echo "==> Built $TARGET ($(du -h "$TARGET" | cut -f1))"
