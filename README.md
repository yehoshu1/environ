# Environ

[![CI](https://github.com/yehoshu1/environ/actions/workflows/ci.yml/badge.svg)](https://github.com/yehoshu1/environ/actions/workflows/ci.yml)
[![Latest release](https://img.shields.io/github/v/release/yehoshu1/environ?display_name=tag&sort=semver)](https://github.com/yehoshu1/environ/releases/latest)
[![License: MITNC-1.0](https://img.shields.io/badge/License-MITNC--1.0-red.svg)](LICENSE)
[![Rust 1.100+](https://img.shields.io/badge/rust-1.100%2B-orange.svg)](rust-toolchain.toml)
[![Platform: Linux](https://img.shields.io/badge/platform-Linux-2a78d6.svg)](#install)

Environ is a Linux desktop application for managing persistent shell environment variables safely. It is written in Rust with [GPUI Kit](https://gpui-kit.com) (GPUI) and supports **all eleven shells in v1.0**:

**bash · zsh · fish · sh/dash · ksh (ksh93/mksh) · tcsh · csh · PowerShell (`pwsh`) · Nushell (`nu`) · Elvish · Xonsh**

> **How it works:** Environ stores your variables in one canonical library, generates a small native snippet for each shell, and adds one marked loader block to each selected startup file. Every apply is previewed as a diff, backed up, and committed atomically. After apply, Environ asks whether to restart each changed shell **now** or **later**.

| Onboarding — every shell included | Shell workspace |
|---|---|
| ![Environ onboarding](docs/screenshots/onboarding.png) | ![Environ workspace](docs/screenshots/workspace-dark.png) |

## Features

- **One library, every shell** — shared variables or shell-specific overrides; exact Set, colon-list Prepend/Append, and Unset operations.
- **Safe writes** — preview every change, SHA-256 conflict detection, timestamped backups + journal, atomic write-then-rename, symlink preservation, rollback on failure, crash recovery.
- **Post-apply restart prompt** — **Restart now** opens a fresh terminal window for each selected changed shell (via `xdg-terminal-exec` or a verified emulator table); **Restart later** keeps a pending badge/banner with **Restart now** and **Dismiss**.
- **Import** — scan existing startup files for literal assignments; dynamic expressions are shown as *not importable* and never guessed. Originals are never rewritten.
- **History & restore** — every applied transaction is listed; restoring builds a new previewed transaction from the backup's before-state.
- **Secrets hygiene** — mask secret values in the table, editor and diff preview; generated files are mode `0600`; values are never logged.
- **All local** — no network, no telemetry.

## What "restart" means

Environ cannot (and does not) replace processes inside terminals that are already open. **Restart now** opens a **new terminal window** running a fresh interactive/login session of that shell so the updated startup files are loaded. Existing terminal windows stay open and unchanged. Launch arguments are fixed by the shell adapter and never contain variable values. If no terminal emulator or `xdg-terminal-exec` is available, the prompt shows a copyable reload hint and keeps the shell pending.

## Install

Linux x86_64 packages are built for each major distribution family and attached to every [GitHub Release](https://github.com/yehoshu1/environ/releases/latest):

| Artifact | Distribution | Install |
|---|---|---|
| `environ_<version>_amd64.deb` | Ubuntu 22.04+ · Debian 12+ | `sudo apt install ./environ_0.1.0_amd64.deb` |
| `environ-<version>-1.fedora.x86_64.rpm` | Fedora | `sudo dnf install ./environ-0.1.0-1.fedora.x86_64.rpm` |
| `environ-<version>-1.el9.x86_64.rpm` | RHEL 9 · Rocky 9 · AlmaLinux 9 | `sudo dnf install ./environ-0.1.0-1.el9.x86_64.rpm` |
| `environ-<version>-1.opensuse.x86_64.rpm` | openSUSE Tumbleweed | `sudo zypper install ./environ-0.1.0-1.opensuse.x86_64.rpm` |
| `environ-<version>-1-x86_64.pkg.tar.zst` | Arch Linux · Manjaro | `sudo pacman -U ./environ-0.1.0-1-x86_64.pkg.tar.zst` |
| `Environ-<version>-x86_64.AppImage` | Any glibc 2.34+ distro with Vulkan | `chmod +x Environ-0.1.0-x86_64.AppImage && ./Environ-0.1.0-x86_64.AppImage` |
| `environ-<version>-x86_64-linux.tar.gz` | Portable fallback | extract and run `./environ` |
| `SHA256SUMS` | All artifacts | `sha256sum -c SHA256SUMS` |

The AppImage is built on AlmaLinux 9 (glibc 2.34) so it covers RHEL 9+, Ubuntu 22.04+, Debian 12+, Fedora and Arch-based systems. Like every AppImage it needs a working host Vulkan driver and Wayland/X11 session; if FUSE is unavailable, run it with `--appimage-extract-and-run`. Packages install `/usr/bin/environ`, the desktop entry, AppStream metadata, icons, licenses and docs. `xdg-terminal-exec` or a supported terminal emulator is optional and only needed for **Restart now**.

Each native package is built inside its own distribution container, so library dependencies match that distribution's package names and sonames.

## Build from source

Developed and tested on Debian 13 (trixie) / Wild OS with KDE Wayland, x86_64. Ubuntu 24.04 is used for CI tests, and the release workflow builds packages in Ubuntu 22.04, Fedora, AlmaLinux 9, openSUSE Tumbleweed and Arch Linux containers.

### 1. Install build dependencies

On Debian/Ubuntu, Fedora, RHEL-family, Arch/Manjaro or openSUSE, run the autodetecting installer from the repository root:

```bash
./script/install-linux-deps.sh
```

It detects `apt-get`, `dnf`, `pacman`, `zypper` or `apk` and installs the compiler, CMake, pkg-config, fontconfig, Wayland/X11, xkbcommon, OpenSSL, zstd and Vulkan development files. WebKitGTK and ALSA headers are **not** required because the v1.0 build does not enable WebView or speech features; install `libwebkit2gtk-4.1-dev` / `webkit2gtk4.1-devel` and `libasound2-dev` / `alsa-lib-devel` yourself only if you enable those optional features.

Manual equivalents (package names can vary slightly by release):

**Debian 12/13 · Ubuntu 22.04/24.04 (`apt`)**

```bash
sudo apt-get update
sudo apt-get install -y ca-certificates curl pkg-config cmake clang gcc g++ make \
  libfontconfig-dev libwayland-dev libxkbcommon-dev libxkbcommon-x11-dev \
  libx11-xcb-dev libssl-dev libzstd-dev libvulkan1 libvulkan-dev \
  desktop-file-utils appstream dpkg-dev patchelf
```

**Fedora (`dnf`)**

```bash
sudo dnf install -y gcc gcc-c++ clang cmake make pkgconf-pkg-config \
  fontconfig-devel freetype-devel wayland-devel wayland-protocols-devel \
  libxkbcommon-devel libxkbcommon-x11-devel libxcb-devel libX11-devel \
  openssl-devel libzstd-devel vulkan-loader-devel vulkan-tools \
  desktop-file-utils appstream rpm-build patchelf
```

**RHEL 9 / Rocky Linux 9 / AlmaLinux 9 (`dnf`)**

```bash
# Rocky/Alma/CentOS Stream:
sudo dnf install -y epel-release dnf-plugins-core
sudo crb enable   # or: sudo dnf config-manager --set-enabled crb

# RHEL 9 with an active subscription:
sudo subscription-manager repos \
  --enable codeready-builder-for-rhel-9-$(uname -m)-rpms
sudo dnf install -y \
  https://dl.fedoraproject.org/pub/epel/epel-release-latest-9.noarch.rpm

sudo dnf install -y gcc gcc-c++ clang cmake make pkgconf-pkg-config \
  fontconfig-devel freetype-devel wayland-devel wayland-protocols-devel \
  libxkbcommon-devel libxkbcommon-x11-devel libxcb-devel libX11-devel \
  openssl-devel libzstd-devel vulkan-loader-devel vulkan-tools \
  desktop-file-utils appstream rpm-build patchelf
```

On RHEL itself, enable the CodeReady Builder and EPEL repositories first. Do not install the full `curl` package on RHEL-family images: `curl-minimal` is preinstalled and sufficient.

**Arch Linux / Manjaro (`pacman`)**

```bash
sudo pacman -Syu --noconfirm --needed \
  base-devel clang cmake pkgconf patchelf fontconfig freetype2 wayland wayland-protocols \
  libxkbcommon libxkbcommon-x11 libxcb libx11 openssl zstd \
  vulkan-headers vulkan-icd-loader vulkan-tools \
  desktop-file-utils appstream curl
```

**openSUSE Tumbleweed (`zypper`)**

```bash
sudo zypper refresh
sudo zypper install --no-recommends \
  ca-certificates curl patterns-devel-base-devel_basis gcc gcc-c++ clang cmake \
  pkgconf-pkg-config fontconfig-devel freetype2-devel wayland-devel \
  wayland-protocols-devel libxkbcommon-devel libxkbcommon-x11-devel \
  libxcb-devel libX11-devel libopenssl-devel libzstd-devel \
  vulkan-devel vulkan-tools desktop-file-utils appstream-glib rpm-build patchelf
```

**Alpine Linux (`apk`, experimental — musl)**

Alpine images do not ship `bash` by default, so install it first if you want to run `./script/install-linux-deps.sh` instead of the manual commands below:

```bash
sudo apk add --no-cache bash
./script/install-linux-deps.sh
```

Manual equivalent:

```bash
sudo apk add --no-cache build-base clang cmake pkgconf curl ca-certificates \
  fontconfig-dev freetype-dev wayland-dev wayland-protocols \
  libxkbcommon-dev libxkbcommon-x11 libxcb-dev libx11-dev \
  openssl-dev zstd-dev vulkan-loader-dev vulkan-tools \
  desktop-file-utils appstream patchelf
```

Alpine packages `libxkbcommon-x11` as a runtime library without separate development headers; if linking fails, provide a `libxkbcommon-x11.so` symlink or build in a glibc container. GPUI Kit and Environ are developed and tested against glibc distributions. Alpine's musl libc is best-effort; use the AppImage or a glibc container if the musl build fails. NixOS, Void, Solus and Gentoo are not covered by the autodetecting installer; use the AppImage/portable tarball or build inside a supported distro container.

### 2. Install Rust

```bash
./script/install-rust.sh   # rustup + pinned Rust 1.100.1 (clippy/rustfmt), in a container or fresh machine
# or, with rustup already installed:
rustup toolchain install 1.100.1 --component clippy --component rustfmt
```

### 3. Build and run

```bash
git clone https://github.com/yehoshu1/environ.git
cd environ
cargo build --release --locked -p environ-app
./target/release/environ --version
./target/release/environ
```

The first build fetches and compiles the GPUI dependency graph and typically takes 5–10 minutes. Binaries are placed in `target/release/environ` (the CI test build is `target/debug/environ`).

For development:

```bash
just run          # cargo run -p environ-app
just check        # fmt-check, clippy, core/shells, services, app tests
```

To try the app without touching your real dotfiles, run it with temporary HOME/XDG directories:

```bash
tmp="$(mktemp -d)"
HOME="$tmp" XDG_CONFIG_HOME="$tmp/.config" XDG_STATE_HOME="$tmp/.local/state" \
  cargo run -p environ-app
```

Runtime session requirements (separate from build dependencies):

- a Wayland or X11 desktop session;
- a working Vulkan driver for your GPU, or software Vulkan (Mesa lavapipe / `mesa-vulkan-drivers` on Debian/Ubuntu and Fedora, `mesa` plus `vulkan-intel`/`vulkan-radeon` on Arch);
- optionally `xdg-terminal-exec` or a supported terminal emulator (Konsole, xterm, kitty, Alacritty, foot, WezTerm, kgx, Ptyxis, GNOME Terminal, Xfce Terminal, Tilix, Terminator, QTerminal, LXTerminal) for **Restart now**.

Examples: `sudo apt install mesa-vulkan-drivers xdg-terminal-exec` (Debian/Ubuntu), `sudo dnf install mesa-vulkan-drivers xdg-terminal-exec` (Fedora), `sudo pacman -S mesa vulkan-intel vulkan-radeon xdg-terminal-exec` (Arch).

### 4. Tests

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo clippy -p environ-app --all-targets --features test-support -- -D warnings

cargo test -p environ-core --lib
REQUIRE_SHELLS=1 cargo test -p environ-shells --features live-shells -- --test-threads=1
cargo test -p environ-services -- --test-threads=1
cargo test -p environ-app --features test-support ui_tests
```

The live-shell tests need all eleven shells installed. On Debian/Ubuntu, `./script/install-test-shells.sh` installs distro shells plus pinned PowerShell 7.7.1, Nushell 0.118.0, Elvish 0.21.0 and Xonsh 0.19.3. On other distributions install the shells with your package manager and the pinned upstream binaries; without `REQUIRE_SHELLS=1`, live tests skip missing shells locally while CI requires all eleven.

### 5. Build distribution packages

Run these inside the matching distribution (or its container):

```bash
./packaging/build-deb.sh              # Debian/Ubuntu  -> dist/environ_0.1.0_amd64.deb
./packaging/build-tarball.sh          # any glibc distro -> dist/environ-0.1.0-x86_64-linux.tar.gz
./packaging/build-rpm.sh fedora       # Fedora/openSUSE/RHEL -> dist/environ-0.1.0-1.<label>.x86_64.rpm
./packaging/build-arch.sh             # Arch/Manjaro    -> dist/environ-0.1.0-1-x86_64.pkg.tar.zst
./packaging/build-appimage.sh         # oldest glibc baseline (AlmaLinux 9) -> dist/Environ-0.1.0-x86_64.AppImage
```

Docker example for a single package (the agent mounts the repo and runs as root in the container):

```bash
docker run --rm -v "$PWD:/src" -w /src fedora:latest bash -lc \
  './script/install-linux-deps.sh && ./script/install-rust.sh && ./packaging/build-rpm.sh fedora'
```

Pushing a `v*` tag runs [`.github/workflows/release.yml`](.github/workflows/release.yml), which builds all of the artifacts above in parallel containers (Ubuntu 22.04, Fedora, AlmaLinux 9, openSUSE Tumbleweed, Arch Linux and AlmaLinux 9 for the AppImage), smoke-tests `environ --version`, generates `SHA256SUMS`, and publishes them in one GitHub Release.

## First run

1. Pick a shell (all eleven shell families are supported; installed ones are labelled).
2. Add variables on the **Environment** page. Use **Prepend/Append** for `PATH`-like lists; use **Set** for exact values; use **Unset** to remove an inherited variable.
3. Press **Review & apply** and inspect the generated diffs.
4. After applying, answer **Restart now** or **Restart later**.
5. Open a new terminal if you chose Restart later (or use the reload command shown in the app).

## Supported shells

| Shell | Default startup target | Setting syntax | Restart-now fresh session |
|---|---|---|---|
| bash | `~/.bashrc` (optional login profile files) | `export NAME='…'` | `bash` interactive; `bash -l` when a login target is selected |
| zsh | `${ZDOTDIR:-$HOME}/.zshenv` (optional `.zshrc`, `.zprofile`, `.zlogin`) | `export NAME='…'` | `zsh` interactive; `zsh -l` when `.zprofile`/`.zlogin` is selected |
| fish | `${XDG_CONFIG_HOME:-~/.config}/fish/config.fish` | `set -gx …` / `set -gx --path …` / `set -e` | `fish` |
| sh / dash | `~/.profile` | `export NAME='…'` | `sh -l` (dash) |
| ksh / mksh | `~/.profile`, optional `~/.kshrc` (only when `$ENV` points to it) | `export NAME='…'` | `ksh -l` when `.profile` is selected |
| tcsh | `~/.tcshrc` (or existing `~/.cshrc`) | `setenv …` / guarded prepend/append / `unsetenv` | `tcsh` interactive |
| csh | `~/.cshrc` | `setenv …` | `csh` interactive |
| PowerShell 7+ | `~/.config/powershell/profile.ps1` (optional host profile) | `$env:NAME = '…'` | `pwsh` interactive |
| Nushell | `$nu.env-path` (normally `~/.config/nushell/env.nu`) | `$env.NAME = …` / list ops / `hide-env -i` | `nu` interactive |
| Elvish | `~/.config/elvish/rc.elv` | `set E:NAME = …` | `elvish` interactive |
| Xonsh | `~/.config/xonsh/rc.xsh` | `$NAME = '…'` | `xonsh` interactive |

Per-shell quoting rules, tested versions and limitations are documented in [docs/shell-matrix.md](docs/shell-matrix.md). The safety model is in [docs/safety-model.md](docs/safety-model.md).

## Known limitations

- Changes affect **new** shells and apps started after applying; running processes are never modified.
- Startup-file blind spots remain: `bash --norc`, `zsh -f`, `fish --no-config`, `env -i`, services that never start a shell, and later files that override earlier ones.
- Environ is **not** a secret vault. Values in startup snippets are plaintext; use a dedicated secret manager for real credentials.
- v1.0 edits user-owned shell startup files only. systemd user environment, `/etc/environment`, PAM and desktop-session environment are not included yet.
- A startup file cannot be shared by shells with incompatible loader syntax; POSIX-family shells may share one file (Environ writes a combined loader block).
- tcsh/csh `.login`-only targets are not loaded by the plain interactive fresh session; use the default `.tcshrc`/`.cshrc` target or open a login terminal manually.
- Nushell cannot guard a missing `source` target at parse time; generated files must exist before loaders are installed.
- Xonsh path-like variables reject values containing `$` or segment-leading `~` because xonsh expands them on export.
- Command palette/global keyboard shortcuts, a standalone historical diff viewer and a Verify-snippet button are not yet surfaced in the UI. The verification engine is implemented and tested.

## Removing Environ

- In the app: **Startup targets → Disable shell** for each integrated shell, then **Review & apply**. This removes the marked loader block and deletes the generated snippet; your other lines remain.
- Manual removal: delete the lines between `# >>> environ:managed-loader v1 >>>` and `# <<< environ:managed-loader v1 <<<` (inclusive) from the startup files, then delete `~/.config/environ` and `~/.local/state/environ`.

## Project layout

```text
crates/environ-core       domain types, validation, resolution, special-name catalog
crates/environ-shells     quoting, marker parser, all eleven shell adapters, import scanners
crates/environ-services   XDG paths, state store, planner, transactions, backups, restart launcher
crates/environ-app        GPUI Kit UI: workspace, editor, diff preview, restart prompt, import, history, settings
packaging/                desktop entry, AppStream metadata, icons, .deb/.rpm/Arch/AppImage/tarball builders
script/                   distro-aware dependency installer, Rust installer, pinned live-shell test installer
docs/                     shell matrix, safety model, screenshots
.github/                  CI/release workflows, Dependabot, issue and PR templates
PLAN.md                   full implementation plan and verification appendix
AGENTS.md                 agent operating manual (sub-agent parallelism, safety invariants)
```

## Contributing

Contributions are welcome. See [CONTRIBUTING.md](CONTRIBUTING.md) for development setup, the shell-adapter definition of done and pull-request expectations. For security reports, follow [SECURITY.md](SECURITY.md); please do not open a public issue containing real secrets or dotfiles.

- Questions and ideas: [GitHub Discussions](https://github.com/yehoshu1/environ/discussions)
- Bugs and feature requests: [GitHub Issues](https://github.com/yehoshu1/environ/issues)
- Private vulnerability reports: [GitHub Security Advisories](https://github.com/yehoshu1/environ/security/advisories/new)
- Release history: [CHANGELOG.md](CHANGELOG.md)

## License

Environ is released under the **MIT + NO CLAUDE License (`MITNC-1.0`)** — see [LICENSE](LICENSE). It grants MIT-style permission to use, modify, distribute and sell the work, except that Anthropic, PBC and its affiliates are excluded from all rights and all text-and-data-mining rights are reserved. The license text is adapted from [`the-shop/mitnc`](https://github.com/the-shop/mitnc). `MITNC-1.0` is a custom license, not an OSI-approved license; Cargo metadata uses `license-file = "LICENSE"` (`LicenseRef-MITNC-1.0` where an SPDX identifier is needed).

GPUI Kit and GPUI are Apache-2.0; Rust dependencies retain their own licenses.
