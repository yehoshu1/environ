# Changelog

## 0.1.0 — 2026-12-23

First public release of Environ, implementing the complete v1.0 scope described in `PLAN.md`.

### Public release & project infrastructure

- Repository moved to a public GitHub project layout: `https://github.com/yehoshu1/environ`.
- **MITNC-1.0** license (MIT + no Claude, `LicenseRef-MITNC-1.0`), adapted from [`the-shop/mitnc`](https://github.com/the-shop/mitnc).
- GitHub Actions **CI** (formatting, clippy, core/shells/services/GPUI tests with all eleven live shells on Ubuntu 24.04) and **Release** workflow: a tag `v*` builds packages in parallel containers for Ubuntu 22.04 (`.deb` + portable tarball), Fedora `.rpm`, AlmaLinux 9 `.rpm`, openSUSE Tumbleweed `.rpm`, Arch Linux `.pkg.tar.zst` and an **AppImage** (AlmaLinux 9 glibc baseline), smoke-tests `environ --version`, writes `SHA256SUMS`, and publishes every asset in one GitHub Release.
- Dependabot for Cargo and GitHub Actions, categorized release notes, bug/feature issue forms, PR template.
- `CONTRIBUTING.md`, `SUPPORT.md`, updated `SECURITY.md`, `.gitattributes`, `.editorconfig`; no Code of Conduct file (per project owner).
- Distro-aware `script/install-linux-deps.sh` (apt, dnf/EPEL+CRB, pacman, zypper, apk), `script/install-rust.sh`, `script/install-test-shells.sh` (pinned PowerShell 7.7.1, Nushell 0.118.0, Elvish 0.21.0, Xonsh 0.19.3).
- Packaging scripts: `build-deb.sh`, `build-rpm.sh`, `build-arch.sh`, `build-appimage.sh` (linuxdeploy), `build-tarball.sh`; PNG + SVG app icons.
- README with badges, per-distro install and build instructions, runtime driver/terminal notes and screenshot previews.
- App About page shows the license and repository URL; `environ --version` / `--help` provide CLI metadata for packaging and release smoke tests.

### Added

- **All eleven shells in v1.0:** bash, zsh, fish, sh/dash, ksh (ksh93/mksh), tcsh, csh, PowerShell, Nushell, Elvish and Xonsh, each with its own adapter, startup-target defaults, snippet renderer, loader block, import scanner, fresh-session arguments and probe command.
- **Canonical variable library:** shared variables, per-shell overrides, Set / Prepend / Append / Unset operations, exact-value size limits, duplicate/scope validation, special-variable warnings and the `xonsh_path_expansion` guard.
- **Safe apply engine:** preview plan with per-file diffs, SHA-256 conflict detection, before-state backups, journal, atomic temp-file + rename writes, symlink preservation, state-last commit, rollback, interrupted-transaction recovery, backup history and restore through a new previewed transaction.
- **Post-apply restart prompt:** **Restart now** opens a fresh terminal window per selected shell via `xdg-terminal-exec` or a verified emulator fallback table; **Restart later** stores pending flags in `pending_restarts.toml`; pending badge, banner, re-open prompt, per-shell failure hints and Dismiss.
- **GPUI Kit desktop UI:** onboarding for all shells, shell sidebar, searchable/filterable variable table, editor overlay with live generated-snippet preview and catalog suggestions, client-side diff preview with secret masking, startup-target picker, import dialog, history/restore, settings, about page and flash/toast feedback.
- **Import scanner:** literal assignments become importable draft variables; dynamic expressions are shown as not importable and originals are never modified.
- **Packaging & docs:** desktop entry, AppStream metadata, SVG/PNG icons, native `.deb`/`.rpm`/Arch/AppImage/tarball builders, README, shell matrix, safety model, security policy, `AGENTS.md` and `justfile`.

### Verification

- `environ-core`: 12 unit tests.
- `environ-shells`: 117 lib tests with `--features live-shells` (98 unit/golden/scanner tests + 18 per-adapter live tests + 1 Nushell PATH regression test) and 1 uniform cross-shell live probe (`tests/live_all_shells.rs`) covering all eleven shells with `REQUIRE_SHELLS=1`.
- `environ-services`: 7 unit tests + 15 engine integration tests (including all-eleven-shells apply + clean-shell verification, conflict, rollback, symlink, restore and restart launcher tests).
- `environ-app`: 7 headless GPUI integration tests (apply + Restart now, Restart later + pending reopen, failure keeps pending, invalid name blocked, target toggling, import literals vs dynamic, override create/delete with confirmation).
- `cargo clippy --workspace --all-targets -- -D warnings` clean, and clean with `-p environ-app --features test-support`.
- Release build succeeds; `.deb` built (11 MB) and inspected/extracted; AppStream validation succeeds; release binary launches under an isolated HOME.

### Known limitations

- Startup-file blind spots remain (`bash --norc`, `zsh -f`, `fish --no-config`, services that never start a shell, later files overriding earlier ones).
- tcsh/csh `.login` targets are not loaded by the plain interactive Restart-now session.
- Nushell cannot guard a missing `source` target at parse time; generated files must exist before loaders.
- Xonsh path-like variables reject values containing `$` or segment-leading `~` because xonsh expands them on export.
- The single-loader-per-file model does not allow incompatible shell families to share one target file; POSIX-family shells may share.
- A freshly launched terminal inherits the app process's environment and then reads startup files; managed variables are correct, but non-managed inherited variables may differ from a terminal opened elsewhere.
