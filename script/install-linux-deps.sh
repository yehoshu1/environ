#!/usr/bin/env bash
# Installs Environ's build dependencies on major Linux distributions.
#
# Supported families: Debian/Ubuntu (apt), Fedora/RHEL/Rocky/AlmaLinux (dnf),
# Arch/Manjaro (pacman), openSUSE/SLES (zypper), Alpine (apk, experimental).
# Package names differ between releases; the package lists are exercised in
# distro containers by the release workflow.
set -euo pipefail

SUDO=""
if [ "${EUID:-$(id -u)}" -ne 0 ]; then
  SUDO="sudo"
fi

if [ -r /etc/os-release ]; then
  # shellcheck disable=SC1091
  . /etc/os-release
fi
ID="${ID:-unknown}"
ID_LIKE="${ID_LIKE:-}"

family=""
case " ${ID} ${ID_LIKE} " in
  *" debian "* | *" ubuntu "*) family="debian" ;;
  *" fedora "* | *" rhel "* | *" centos "* | *" rocky "* | *" almalinux "*) family="rpm" ;;
  *" arch "*) family="arch" ;;
  *" opensuse "* | *" suse "* | *" sles "*) family="suse" ;;
  *" alpine "*) family="alpine" ;;
  *)
    echo "Unsupported Linux distribution: ID=${ID} ID_LIKE=${ID_LIKE}" >&2
    echo "Use the AppImage or portable tarball, or run the build inside a supported distro container." >&2
    exit 1
    ;;
esac

echo "==> Installing Environ build dependencies for ${PRETTY_NAME:-$ID} (${family})"

case "$family" in
  debian)
    export DEBIAN_FRONTEND=noninteractive
    $SUDO apt-get update
    $SUDO apt-get install -y --no-install-recommends \
      ca-certificates curl \
      pkg-config cmake clang gcc g++ make \
      libfontconfig-dev libwayland-dev libxkbcommon-dev libxkbcommon-x11-dev \
      libx11-xcb-dev libssl-dev libzstd-dev libvulkan1 libvulkan-dev \
      desktop-file-utils appstream dpkg-dev patchelf
    ;;

  rpm)
    major="${VERSION_ID%%.*}"
    if [ "${major:-9}" -lt 9 ] 2>/dev/null; then
      echo "error: Environ releases require RHEL-family 9 or newer (found ${PRETTY_NAME:-$ID})" >&2
      echo "Use the AppImage or portable tarball on older releases." >&2
      exit 1
    fi
    if [ "$ID" = "rhel" ]; then
      # RHEL proper needs an active subscription: enable CodeReady Builder and
      # add EPEL from Fedora's release package before installing the build deps.
      if command -v subscription-manager >/dev/null 2>&1; then
        $SUDO subscription-manager repos \
          --enable "codeready-builder-for-rhel-${major:-9}-$(uname -m)-rpms"
      fi
      $SUDO dnf install -y \
        "https://dl.fedoraproject.org/pub/epel/epel-release-latest-${major:-9}.noarch.rpm"
    elif [[ " ${ID} ${ID_LIKE} " =~ (centos|rocky|almalinux) ]]; then
      $SUDO dnf install -y epel-release dnf-plugins-core
      # Code Ready Builder provides -devel packages needed to compile GPUI crates.
      if command -v crb >/dev/null 2>&1; then
        $SUDO crb enable
      else
        $SUDO dnf config-manager --set-enabled crb
      fi
    fi
    # Do not install the full "curl" package on RHEL-family images: curl-minimal is
    # preinstalled and conflicts with it; curl-minimal is sufficient for downloads.
    $SUDO dnf install -y --setopt=install_weak_deps=False \
      gcc gcc-c++ clang cmake make pkgconf-pkg-config \
      fontconfig-devel freetype-devel wayland-devel wayland-protocols-devel \
      libxkbcommon-devel libxkbcommon-x11-devel libxcb-devel libX11-devel \
      openssl-devel libzstd-devel vulkan-loader-devel vulkan-tools \
      desktop-file-utils appstream rpm-build patchelf
    ;;

  arch)
    $SUDO pacman -Syu --noconfirm --needed \
      base-devel clang cmake pkgconf patchelf \
      fontconfig freetype2 wayland wayland-protocols \
      libxkbcommon libxkbcommon-x11 libxcb libx11 \
      openssl zstd vulkan-headers vulkan-icd-loader vulkan-tools \
      desktop-file-utils appstream curl
    ;;

  suse)
    $SUDO zypper --non-interactive refresh
    $SUDO zypper --non-interactive install --no-recommends \
      ca-certificates curl \
      patterns-devel-base-devel_basis gcc gcc-c++ clang cmake pkgconf-pkg-config \
      fontconfig-devel freetype2-devel wayland-devel wayland-protocols-devel \
      libxkbcommon-devel libxkbcommon-x11-devel libxcb-devel libX11-devel \
      libopenssl-devel libzstd-devel vulkan-devel vulkan-tools \
      desktop-file-utils appstream-glib rpm-build patchelf
    ;;

  alpine)
    $SUDO apk add --no-cache \
      build-base clang cmake pkgconf curl ca-certificates patchelf \
      fontconfig-dev freetype-dev wayland-dev wayland-protocols \
      libxkbcommon-dev libxkbcommon-x11 libxcb-dev libx11-dev \
      openssl-dev zstd-dev vulkan-loader-dev vulkan-tools \
      desktop-file-utils appstream
    ;;
esac

echo "==> Build dependencies installed for ${PRETTY_NAME:-$ID}."
echo "    Runtime still needs a Wayland or X11 session with a working Vulkan driver."
echo "    WebView and speech features are not enabled in Environ v1.0, so WebKitGTK/ALSA headers are not installed."
