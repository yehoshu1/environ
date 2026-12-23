#!/usr/bin/env bash
# Installs every shell exercised by Environ's live-shell tests on Debian/Ubuntu.
# Distro shells come from apt; PowerShell, Nushell, Elvish and Xonsh are pinned.
set -euo pipefail

SUDO=""
if [ "${EUID:-$(id -u)}" -ne 0 ]; then
  SUDO="sudo"
fi

PWSH_VERSION="7.7.1"
NU_VERSION="0.118.0"
ELVISH_VERSION="0.21.0"
XONSH_VERSION="0.19.4"

export DEBIAN_FRONTEND=noninteractive
$SUDO apt-get update
$SUDO apt-get install -y --no-install-recommends \
  ca-certificates curl \
  zsh fish dash ksh mksh tcsh csh \
  python3 python3-venv libicu74

tmp="$(mktemp -d)"
cleanup() { rm -rf "$tmp"; }
trap cleanup EXIT

# PowerShell: keep the whole directory together (pwsh resolves its libraries beside the binary).
if ! command -v pwsh >/dev/null 2>&1; then
  echo "Installing PowerShell ${PWSH_VERSION}..."
  curl -fsSL --retry 3 -o "$tmp/powershell.tar.gz" \
    "https://github.com/PowerShell/PowerShell/releases/download/v${PWSH_VERSION}/powershell-${PWSH_VERSION}-linux-x64.tar.gz"
  $SUDO mkdir -p /opt/microsoft/powershell/7
  $SUDO tar -xzf "$tmp/powershell.tar.gz" -C /opt/microsoft/powershell/7
  $SUDO chmod +x /opt/microsoft/powershell/7/pwsh
  $SUDO ln -sf /opt/microsoft/powershell/7/pwsh /usr/local/bin/pwsh
fi

# Nushell release tarball has one top-level directory.
if ! command -v nu >/dev/null 2>&1; then
  echo "Installing Nushell ${NU_VERSION}..."
  curl -fsSL --retry 3 -o "$tmp/nu.tar.gz" \
    "https://github.com/nushell/nushell/releases/download/${NU_VERSION}/nu-${NU_VERSION}-x86_64-unknown-linux-gnu.tar.gz"
  $SUDO mkdir -p /opt/nushell
  $SUDO tar -xzf "$tmp/nu.tar.gz" -C /opt/nushell --strip-components=1
  $SUDO chmod +x /opt/nushell/nu
  $SUDO ln -sf /opt/nushell/nu /usr/local/bin/nu
fi

# Elvish publishes a single static binary in its release tarball.
if ! command -v elvish >/dev/null 2>&1; then
  echo "Installing Elvish ${ELVISH_VERSION}..."
  curl -fsSL --retry 3 -o "$tmp/elvish.tar.gz" \
    "https://dl.elv.sh/linux-amd64/elvish-v${ELVISH_VERSION}.tar.gz"
  $SUDO tar -xzf "$tmp/elvish.tar.gz" -C /usr/local/bin elvish
  $SUDO chmod 0755 /usr/local/bin/elvish
fi

# Xonsh is installed in an isolated virtualenv so the pinned version is independent of apt.
if ! command -v xonsh >/dev/null 2>&1; then
  echo "Installing Xonsh ${XONSH_VERSION}..."
  $SUDO python3 -m venv /opt/xonsh
  $SUDO /opt/xonsh/bin/pip install --no-cache-dir --quiet --upgrade pip
  $SUDO /opt/xonsh/bin/pip install --no-cache-dir --quiet "xonsh==${XONSH_VERSION}"
  $SUDO ln -sf /opt/xonsh/bin/xonsh /usr/local/bin/xonsh
fi

echo "Shells available for live tests:"
for shell in bash zsh fish dash sh ksh mksh tcsh csh pwsh nu elvish xonsh; do
  if command -v "$shell" >/dev/null 2>&1; then
    printf '  %-8s %s\n' "$shell" "$(command -v "$shell")"
  else
    echo "  MISSING: $shell" >&2
    exit 1
  fi
done
