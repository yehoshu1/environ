#!/usr/bin/env bash
# Installs the pinned Rust toolchain with rustup (used by distro build containers).
set -euo pipefail

RUST_VERSION="${RUST_VERSION:-1.100.1}"

export RUSTUP_HOME="${RUSTUP_HOME:-$HOME/.rustup}"
export CARGO_HOME="${CARGO_HOME:-$HOME/.cargo}"
export PATH="$CARGO_HOME/bin:$PATH"

if command -v cargo >/dev/null 2>&1 && cargo --version 2>/dev/null | grep -q "cargo ${RUST_VERSION}"; then
  echo "==> Rust ${RUST_VERSION} is already installed: $(cargo --version)"
else
  echo "==> Installing Rust ${RUST_VERSION} with rustup"
  curl --proto '=https' --tlsv1.2 -fsSL https://sh.rustup.rs | \
    sh -s -- -y --no-modify-path --profile minimal \
      --default-toolchain "${RUST_VERSION}" --component clippy --component rustfmt
fi

# Make the toolchain visible to subsequent commands even after the caller's
# shell does not inherit our PATH (for example in containers run as root).
if [ -w /usr/local/bin ]; then
  bindir="/usr/local/bin"
else
  bindir="$HOME/.local/bin"
  mkdir -p "$bindir"
fi
for bin in cargo rustc rustdoc rustup rustfmt cargo-fmt cargo-clippy clippy-driver; do
  if [ -x "$CARGO_HOME/bin/$bin" ]; then
    ln -sf "$CARGO_HOME/bin/$bin" "$bindir/$bin"
  fi
done

echo "==> Installed: $("$bindir/cargo" --version), $("$bindir/rustc" --version) (tools linked in $bindir)"
case ":$PATH:" in
  *":$bindir:"*) ;;
  *) echo "==> Note: add $bindir to PATH (or open a new login session) before running cargo." ;;
esac
