#!/usr/bin/env bash
# Installs the build dependencies for Environ and GPUI Kit on Debian/Ubuntu.
set -euo pipefail

SUDO=""
if [ "${EUID:-$(id -u)}" -ne 0 ]; then
  SUDO="sudo"
fi

export DEBIAN_FRONTEND=noninteractive
$SUDO apt-get update
$SUDO apt-get install -y --no-install-recommends \
  pkg-config cmake clang gcc g++ make \
  libfontconfig-dev libwayland-dev libxkbcommon-x11-dev libx11-xcb-dev \
  libssl-dev libzstd-dev libvulkan1 libvulkan-dev \
  libwebkit2gtk-4.1-dev libasound2-dev \
  desktop-file-utils appstream dpkg-dev

echo "Build dependencies installed. A Wayland/X11 session with a Vulkan driver is required to run the GUI."
