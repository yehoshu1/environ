# Contributing to Environ

Thanks for helping improve Environ. Bug reports, shell adapter fixes, documentation improvements and focused feature PRs are welcome.

## Ground rules

- Be respectful and constructive. Critique code and ideas, not people.
- **Never include real secrets, tokens, or personal dotfiles** in issues, PRs, tests, screenshots, or logs. Use examples like `my-secret` and temporary HOME/XDG directories.
- Security issues go through [SECURITY.md](SECURITY.md), not public issues.
- By contributing, you agree that your contribution is provided under the project's [LICENSE](LICENSE) (MITNC-1.0).

## Development setup

Environ is a Rust 1.100+ workspace using GPUI Kit 1.1.0.

```bash
./script/install-linux-deps.sh       # GPUI build dependencies (apt/dnf/pacman/zypper/apk)
./script/install-rust.sh             # optional: pinned Rust 1.100.1 via rustup
./script/install-test-shells.sh      # optional (Debian/Ubuntu): all eleven shells for live tests
cargo build -p environ-app
cargo run -p environ-app
```

To exercise the app without touching your real dotfiles:

```bash
tmp="$(mktemp -d)"
HOME="$tmp" XDG_CONFIG_HOME="$tmp/.config" XDG_STATE_HOME="$tmp/.local/state" cargo run -p environ-app
```

## Workspace map

| Crate | Responsibility |
|---|---|
| `environ-core` | Domain types, validation, resolution, plan types, `ShellAdapter` trait |
| `environ-shells` | Quoting, loader markers, all eleven adapters, import scanners, live-shell probes |
| `environ-services` | XDG paths, planner, transactional apply, backups/restore, pending restarts, terminal launcher |
| `environ-app` | GPUI Kit UI, controller state, overlays, headless UI tests |

Read [PLAN.md](PLAN.md) (especially §5, §7–§9 and Appendix C) and [AGENTS.md](AGENTS.md) for architecture and safety invariants before making non-trivial changes.

## Checks before opening a PR

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo clippy -p environ-app --all-targets --features test-support -- -D warnings
cargo test -p environ-core --lib
REQUIRE_SHELLS=1 cargo test -p environ-shells --features live-shells -- --test-threads=1
cargo test -p environ-services -- --test-threads=1
cargo test -p environ-app --features test-support ui_tests
```

`just check` runs most of these. Live-shell tests skip missing shells unless `REQUIRE_SHELLS=1`; CI sets it and requires all eleven.

## Changing or adding a shell adapter

Every adapter must meet the definition of done in [PLAN.md §8.8](PLAN.md):

- [ ] Quoting round-trips arbitrary UTF-8 (no NUL; newline covered) against the real shell.
- [ ] Golden tests cover Set/Prepend/Append/Unset, empty values, unset inherited variables, colon-containing values and adversarial strings.
- [ ] A live-shell probe sources generated code in a clean environment and compares `/usr/bin/env -0` bytes.
- [ ] Loader block insertion/replacement/removal and malformed-marker behavior are tested.
- [ ] Import scanner decodes literals, marks dynamic expressions, reports accurate line numbers and never panics.
- [ ] `fresh_session_args(targets)` and `launch_binaries()` are tested and match the real shell's startup behavior.
- [ ] Adapter-specific limitations return a blocking diagnostic or are documented in `docs/shell-matrix.md`.

General rules:

- **No generic shell-escaping crate.** Quoting belongs in the adapter and must be proven live.
- **No invented GPUI APIs.** Check the installed `gpui-kit` source or docs before using a method.
- **No `unwrap`/`expect`/`panic!` in production paths** without written justification.
- **All generated shell code must be data-safe:** only self-referential expansion is allowed for Prepend/Append.
- **Never touch real dotfiles in tests, demos, or driver runs.**

## Pull requests

- Keep PRs focused; one logical change per PR is easiest to review.
- Use conventional, descriptive commit messages (for example `fix(nu): split colon-separated PATH entries`). Squash merging is enabled.
- Fill in the PR template: summary, type, exact verification commands and the safety checklist.
- For user-visible changes, update `CHANGELOG.md` under `Unreleased` (or the next version) and the relevant docs.
- Screenshots are welcome for UI changes. Use an isolated HOME and remove any private information.
- Commits must be signed off by you as the author; no CLA is required.

## Release process (maintainers)

1. Update `CHANGELOG.md` and the version in `Cargo.toml`.
2. Run the full check suite and build the packages for the release
   (`./packaging/build-deb.sh`, `build-rpm.sh`, `build-arch.sh`,
   `build-appimage.sh`, `build-tarball.sh` — or let the release workflow build
   them in each distribution container).
3. Commit, tag `vX.Y.Z`, and push the tag.
4. `.github/workflows/release.yml` verifies the tag against `Cargo.toml`, builds
   the `.deb`, Fedora/AlmaLinux/openSUSE `.rpm`s, Arch `.pkg.tar.zst`, AppImage
   and portable tarball in parallel containers, smoke-tests the release binary,
   writes `SHA256SUMS`, and publishes one GitHub Release.
