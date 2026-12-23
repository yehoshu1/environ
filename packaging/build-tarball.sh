#!/usr/bin/env bash
# Builds the portable Linux x86_64 tarball. Run from the repository root:
#   ./packaging/build-tarball.sh
set -euo pipefail
umask 022

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

VERSION="$(awk -F'"' '/^version = / {print $2; exit}' Cargo.toml)"
ARCH="$(uname -m)"
NAME="environ-${VERSION}-${ARCH}-linux"
OUT="$ROOT/dist"
STAGE="$OUT/$NAME"

echo "==> Building release binary (Environ $VERSION)"
cargo build --release --locked -p environ-app

if [ ! -x target/release/environ ]; then
  echo "error: target/release/environ was not produced" >&2
  exit 1
fi

rm -rf "$STAGE"
mkdir -p "$STAGE"
install -m 0755 target/release/environ "$STAGE/environ"
for file in README.md CHANGELOG.md SECURITY.md LICENSE; do
  [ -f "$file" ] && install -m 0644 "$file" "$STAGE/$file"
done
mkdir -p "$STAGE/packaging/icons"
install -m 0644 packaging/dev.environ.Environ.desktop "$STAGE/packaging/dev.environ.Environ.desktop"
install -m 0644 packaging/dev.environ.Environ.metainfo.xml "$STAGE/packaging/dev.environ.Environ.metainfo.xml"
install -m 0644 packaging/icons/dev.environ.Environ.svg "$STAGE/packaging/icons/dev.environ.Environ.svg"
install -m 0644 packaging/icons/dev.environ.Environ.png "$STAGE/packaging/icons/dev.environ.Environ.png"

# Normalize permissions for archive extraction.
chmod -R u+rwX,go+rX,go-w "$STAGE"

mkdir -p "$OUT"
tar -C "$OUT" -czf "$OUT/${NAME}.tar.gz" "$NAME"
echo "==> Built $OUT/${NAME}.tar.gz"
