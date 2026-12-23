#!/usr/bin/env bash
# Builds a Debian package from a release build. Run from the repository root:
#   ./packaging/build-deb.sh
set -euo pipefail
umask 022

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

VERSION="$(awk -F'"' '/^version = / {print $2; exit}' Cargo.toml)"
ARCH="$(dpkg --print-architecture)"
PKG="environ"
OUT="$ROOT/dist"
STAGE="$OUT/deb/${PKG}_${VERSION}_${ARCH}"

echo "==> Building release binary (Environ $VERSION, $ARCH)"
cargo build --release --locked -p environ-app

BIN="$ROOT/target/release/environ"
if [ ! -x "$BIN" ]; then
  echo "error: $BIN was not produced" >&2
  exit 1
fi

rm -rf "$STAGE"
mkdir -p "$STAGE/DEBIAN" \
  "$STAGE/usr/bin" \
  "$STAGE/usr/share/applications" \
  "$STAGE/usr/share/metainfo" \
  "$STAGE/usr/share/icons/hicolor/scalable/apps" \
  "$STAGE/usr/share/icons/hicolor/512x512/apps" \
  "$STAGE/usr/share/doc/$PKG"

install -m 0755 "$BIN" "$STAGE/usr/bin/environ"
install -m 0644 packaging/dev.environ.Environ.desktop "$STAGE/usr/share/applications/dev.environ.Environ.desktop"
install -m 0644 packaging/dev.environ.Environ.metainfo.xml "$STAGE/usr/share/metainfo/dev.environ.Environ.metainfo.xml"
install -m 0644 packaging/icons/dev.environ.Environ.svg "$STAGE/usr/share/icons/hicolor/scalable/apps/dev.environ.Environ.svg"
install -m 0644 packaging/icons/dev.environ.Environ.png "$STAGE/usr/share/icons/hicolor/512x512/apps/dev.environ.Environ.png"
for doc in README.md LICENSE docs/shell-matrix.md docs/safety-model.md SECURITY.md CHANGELOG.md; do
  [ -f "$doc" ] && install -m 0644 "$doc" "$STAGE/usr/share/doc/$PKG/$(basename "$doc")"
done

# Derive shared-library dependencies from the actual binary.
DEPS="libc6, libgcc-s1"
if command -v dpkg-shlibdeps >/dev/null 2>&1; then
  TMPDEBIAN="$(mktemp -d)"
  mkdir -p "$TMPDEBIAN/debian"
  printf 'Source: environ\n\nPackage: environ\nArchitecture: any\n' > "$TMPDEBIAN/debian/control"
  DERIVED="$(cd "$TMPDEBIAN" && dpkg-shlibdeps -O "$BIN" 2>/dev/null | sed -n 's/^shlibs:Depends=//p')"
  if [ -n "$DERIVED" ]; then
    DEPS="$DERIVED"
  fi
  rm -rf "$TMPDEBIAN"
fi

cat > "$STAGE/DEBIAN/control" <<EOF
Package: $PKG
Version: $VERSION
Section: utils
Priority: optional
Architecture: $ARCH
Installed-Size: $(du -sk "$STAGE/usr" | cut -f1)
Depends: $DEPS
Recommends: xdg-terminal-exec | x-terminal-emulator
Homepage: https://github.com/yehoshu1/environ
Maintainer: Joshua Precious <yehoshu1@users.noreply.github.com>
Description: Manage shell environment variables safely
 Environ is a Linux desktop application for editing persistent environment
 variables for bash, zsh, fish, sh/dash, ksh, tcsh, csh, PowerShell, Nushell,
 Elvish, and Xonsh. It previews every diff, writes startup files atomically
 with backups and rollback, and offers Restart now / Restart later after apply.
EOF

# dpkg-deb requires world-readable/traversable package directories; normalize the umask.
chmod 0755 "$STAGE" "$STAGE/DEBIAN"
chmod -R u+rwX,go+rX,go-w "$STAGE"
chmod 0755 "$STAGE/DEBIAN"
chmod 0644 "$STAGE/DEBIAN/control"

mkdir -p "$OUT"
dpkg-deb --root-owner-group --build "$STAGE" "$OUT/${PKG}_${VERSION}_${ARCH}.deb"
echo "==> Built $OUT/${PKG}_${VERSION}_${ARCH}.deb"
