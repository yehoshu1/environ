#!/usr/bin/env bash
# Builds an Arch Linux package (.pkg.tar.zst) on Arch/Manjaro. Run from the repository root:
#   ./packaging/build-arch.sh
set -euo pipefail
umask 022

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

VERSION="$(awk -F'"' '/^version = / {print $2; exit}' Cargo.toml)"
ARCH="$(uname -m)"
OUT="$ROOT/dist"

if ! command -v makepkg >/dev/null 2>&1; then
  echo "error: makepkg is required (run this script in an Arch Linux container or on Arch/Manjaro)" >&2
  exit 1
fi

echo "==> Building release binary (Environ $VERSION, $ARCH)"
cargo build --release --locked -p environ-app
if [ ! -x target/release/environ ]; then
  echo "error: target/release/environ was not produced" >&2
  exit 1
fi

WORK="$(mktemp -d /tmp/environ-archpkg.XXXXXX)"
cleanup() { rm -rf "$WORK"; }
trap cleanup EXIT

mkdir -p "$WORK/files/packaging/icons"
install -m 0755 target/release/environ "$WORK/files/environ"
cp README.md CHANGELOG.md SECURITY.md LICENSE "$WORK/files/"
cp packaging/dev.environ.Environ.desktop packaging/dev.environ.Environ.metainfo.xml "$WORK/files/packaging/"
cp packaging/icons/dev.environ.Environ.svg packaging/icons/dev.environ.Environ.png "$WORK/files/packaging/icons/"

cat > "$WORK/PKGBUILD" <<EOF
pkgname=environ
pkgver=${VERSION}
pkgrel=1
pkgdesc="Manage persistent shell environment variables safely"
arch=('${ARCH}')
url="https://github.com/yehoshu1/environ"
license=('custom:LicenseRef-MITNC-1.0')
depends=('glibc' 'gcc-libs' 'libxcb' 'libxkbcommon' 'libxkbcommon-x11')
optdepends=('xdg-terminal-exec: open a fresh terminal session for Restart now'
            'konsole: supported terminal emulator for Restart now')
options=('!strip' '!debug')
source=()
sha256sums=()

package() {
  install -Dm0755 "\$startdir/files/environ" "\$pkgdir/usr/bin/environ"
  install -Dm0644 "\$startdir/files/packaging/dev.environ.Environ.desktop" "\$pkgdir/usr/share/applications/dev.environ.Environ.desktop"
  install -Dm0644 "\$startdir/files/packaging/dev.environ.Environ.metainfo.xml" "\$pkgdir/usr/share/metainfo/dev.environ.Environ.metainfo.xml"
  install -Dm0644 "\$startdir/files/packaging/icons/dev.environ.Environ.svg" "\$pkgdir/usr/share/icons/hicolor/scalable/apps/dev.environ.Environ.svg"
  install -Dm0644 "\$startdir/files/packaging/icons/dev.environ.Environ.png" "\$pkgdir/usr/share/icons/hicolor/512x512/apps/dev.environ.Environ.png"
  install -d "\$pkgdir/usr/share/doc/environ"
  for doc in README.md CHANGELOG.md SECURITY.md LICENSE shell-matrix.md safety-model.md; do
    if [ -f "\$startdir/files/\$doc" ]; then
      install -Dm0644 "\$startdir/files/\$doc" "\$pkgdir/usr/share/doc/environ/\$doc"
    fi
  done
  install -Dm0644 "\$startdir/files/LICENSE" "\$pkgdir/usr/share/licenses/environ/LICENSE"
}
EOF
# Docs not already copied above.
cp docs/shell-matrix.md docs/safety-model.md "$WORK/files/"

mkdir -p "$WORK/out"
if [ "$(id -u)" -eq 0 ]; then
  # makepkg refuses to run as root. Build as an unprivileged user.
  if ! id -u environbuilder >/dev/null 2>&1; then
    useradd --create-home --shell /bin/bash environbuilder
  fi
  chown -R environbuilder "$WORK"
  su -s /bin/bash environbuilder -c "cd '$WORK' && PKGDEST='$WORK/out' makepkg -f --nodeps --noconfirm"
else
  (cd "$WORK" && PKGDEST="$WORK/out" makepkg -f --nodeps --noconfirm)
fi

PKG_FILE="$(find "$WORK/out" -maxdepth 1 -type f -name '*.pkg.tar.*' | head -n 1)"
if [ -z "$PKG_FILE" ]; then
  echo "error: makepkg did not produce a package" >&2
  exit 1
fi

mkdir -p "$OUT"
TARGET="$OUT/environ-${VERSION}-1-${ARCH}.pkg.tar.zst"
install -m 0644 "$PKG_FILE" "$TARGET"
echo "==> Built $TARGET"
