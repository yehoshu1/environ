#!/usr/bin/env bash
# Builds an RPM on Fedora, RHEL-family or openSUSE. Run from the repository root:
#   ./packaging/build-rpm.sh <distro-label>     # e.g. fedora, el9, opensuse
set -euo pipefail
umask 022

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

LABEL="${1:-local}"
VERSION="$(awk -F'"' '/^version = / {print $2; exit}' Cargo.toml)"
ARCH="$(uname -m)"
OUT="$ROOT/dist"

if ! command -v rpmbuild >/dev/null 2>&1; then
  echo "error: rpmbuild is required (install rpm-build on Fedora/RHEL/openSUSE)" >&2
  exit 1
fi

echo "==> Building release binary (Environ $VERSION, $ARCH)"
cargo build --release --locked -p environ-app
if [ ! -x target/release/environ ]; then
  echo "error: target/release/environ was not produced" >&2
  exit 1
fi

TOPDIR="$ROOT/target/rpm"
rm -rf "$TOPDIR"
mkdir -p "$TOPDIR"/{BUILD,RPMS,SOURCES,SPECS,SRPMS}
cp target/release/environ "$TOPDIR/SOURCES/environ"
cp packaging/dev.environ.Environ.desktop "$TOPDIR/SOURCES/environ.desktop"
cp packaging/dev.environ.Environ.metainfo.xml "$TOPDIR/SOURCES/environ.metainfo.xml"
cp packaging/icons/dev.environ.Environ.svg "$TOPDIR/SOURCES/environ.svg"
cp packaging/icons/dev.environ.Environ.png "$TOPDIR/SOURCES/environ.png"
cp README.md CHANGELOG.md SECURITY.md LICENSE "$TOPDIR/SOURCES/"
cp docs/shell-matrix.md docs/safety-model.md "$TOPDIR/SOURCES/"

CHANGELOG_DATE="$(LC_ALL=C date '+%a %b %d %Y')"
SPEC="$TOPDIR/SPECS/environ.spec"
cat > "$SPEC" <<EOF
%global debug_package %{nil}
Name:           environ
Version:        ${VERSION}
Release:        1.${LABEL}
Summary:        Manage shell environment variables safely
License:        LicenseRef-MITNC-1.0
URL:            https://github.com/yehoshu1/environ
Source0:        environ
Source1:        environ.desktop
Source2:        environ.metainfo.xml
Source3:        environ.svg
Source4:        README.md
Source5:        CHANGELOG.md
Source6:        SECURITY.md
Source7:        LICENSE
Source8:        shell-matrix.md
Source9:        safety-model.md
Source10:       environ.png
BuildArch:      ${ARCH}
AutoReqProv:    yes
Recommends:     xdg-terminal-exec

%description
Environ is a Linux desktop application for editing persistent shell environment
variables for bash, zsh, fish, sh/dash, ksh, tcsh, csh, PowerShell, Nushell,
Elvish and Xonsh. It previews every diff, writes startup files atomically with
backups and rollback, and offers Restart now / Restart later after applying.

%prep
# Prebuilt binary and documentation are supplied as sources.

%build
# Nothing to build.

%install
rm -rf %{buildroot}
install -Dp -m 0755 %{_sourcedir}/environ %{buildroot}%{_bindir}/environ
install -Dp -m 0644 %{_sourcedir}/environ.desktop %{buildroot}%{_datadir}/applications/dev.environ.Environ.desktop
install -Dp -m 0644 %{_sourcedir}/environ.metainfo.xml %{buildroot}%{_datadir}/metainfo/dev.environ.Environ.metainfo.xml
install -Dp -m 0644 %{_sourcedir}/environ.svg %{buildroot}%{_datadir}/icons/hicolor/scalable/apps/dev.environ.Environ.svg
install -Dp -m 0644 %{_sourcedir}/environ.png %{buildroot}%{_datadir}/icons/hicolor/512x512/apps/dev.environ.Environ.png
install -d %{buildroot}%{_datadir}/doc/environ
for doc in README.md CHANGELOG.md SECURITY.md LICENSE shell-matrix.md safety-model.md; do
  install -Dp -m 0644 "%{_sourcedir}/\$doc" "%{buildroot}%{_datadir}/doc/environ/\$doc"
done

%files
%{_bindir}/environ
%{_datadir}/applications/dev.environ.Environ.desktop
%{_datadir}/metainfo/dev.environ.Environ.metainfo.xml
%{_datadir}/icons/hicolor/scalable/apps/dev.environ.Environ.svg
%{_datadir}/icons/hicolor/512x512/apps/dev.environ.Environ.png
%{_datadir}/doc/environ

%changelog
* ${CHANGELOG_DATE} Joshua Precious <yehoshu1@users.noreply.github.com> - ${VERSION}-1
- Initial public release
EOF

echo "==> Running rpmbuild (${LABEL})"
rpmbuild -bb --define "_topdir $TOPDIR" "$SPEC"

RPM_FILE="$(find "$TOPDIR/RPMS" -type f -name '*.rpm' | head -n 1)"
if [ -z "$RPM_FILE" ]; then
  echo "error: rpmbuild did not produce an RPM" >&2
  exit 1
fi

mkdir -p "$OUT"
TARGET="$OUT/environ-${VERSION}-1.${LABEL}.${ARCH}.rpm"
install -m 0644 "$RPM_FILE" "$TARGET"
echo "==> Built $TARGET"
