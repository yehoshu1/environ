# AGENTS.md — Environ

This file is the operating manual for coding agents working in this repository. Read it before doing anything, then read the relevant sections of [`PLAN.md`](PLAN.md), which is the authoritative specification.

**Current state:** v0.1.0 is implemented across `crates/environ-core`, `crates/environ-shells` (all eleven adapters with live tests), `crates/environ-services` (planner, transactions, backups, restart launcher) and `crates/environ-app` (GPUI Kit UI with the post-apply Restart now / Restart later flow). Packaging lives in `packaging/` (`.deb`, `.rpm`, Arch, AppImage, tarball) with a distro-aware `script/install-linux-deps.sh`, `script/install-rust.sh`, and a multi-distro container release matrix in `.github/workflows/release.yml`; docs live in `README.md`, `docs/` and `CHANGELOG.md`. Read `PLAN.md` Appendix C for the exact verification status, design deviations and remaining manual QA items (real terminal launch manual run, clean-VM install, keyboard/screen-reader pass).

---

## 1. Sub-agent parallelism — mandatory

**Default to parallel sub-agents for all non-trivial work.** The owner explicitly requires agents to use sub-agents to parallelize independent work and speed up development. Sequential execution is the exception, not the default.

### When to dispatch

- **Dispatch sub-agents whenever there are 2+ independent deliverables** that do not modify the same files or depend on each other's output. Examples:
  - Shell adapters: bash/zsh group, fish, sh/dash, ksh, tcsh/csh, pwsh, nu, elvish/xonsh.
  - Test suites and fixtures for independent modules; import scanners per shell family.
  - Research spikes (GPUI component APIs, terminal argv tables, shell startup edge cases) run in parallel.
  - Independent UI features (workspace/table, editor sheet, apply preview, restart prompt, history, settings) once shared interfaces exist.
  - Independent review passes (spec compliance, security/quoting audit, accessibility, docs) on a finished change.
- **Do not dispatch** when tasks are tightly coupled, share mutable files or interfaces that are still being designed, or a trivial single-file edit/docs tweak is faster inline.
- **Sequence when necessary:** shared contracts (`environ-core` traits, `ShellAdapter`, state/plan types, `RestartController` interfaces) are designed and landed by the lead agent or one owner before parallel work begins. Then freeze the contract and fan out.

### How to dispatch

1. Load the relevant workflow skill first: `dispatching-parallel-agents` for independent tasks, `subagent-driven-development` for executing a plan, and `using-git-worktrees` when concurrent writers need isolation. These skills are installed globally (see §3).
2. **Use the `subagent` tool.** Issue independent dispatches **in the same response** so they run concurrently. Use `explore` for read-only surveys/searches and `general` for implementation, test creation, or deep review. Do **not** set the `model` parameter unless the owner explicitly asks for a specific model/variant.
3. Every sub-agent starts with **fresh context**. Its prompt must be self-contained and include:
   - the goal and the exact scope / files it **owns** (and files it must not touch);
   - relevant `PLAN.md` section references and the fixed interface/contract it must implement;
   - the **safety rules** from §5 (temp HOME/XDG only, never touch real dotfiles, no secrets in logs, no sudo);
   - required tests/verification commands and what "done" means;
   - the exact format to report back (files changed, commands run with results, decisions, blockers).
4. **No overlapping write scopes.** Assign disjoint files/directories. If two tasks need the same file, one owner makes the change or the lead, then others rebase/continue. Parallel writers that must touch shared crates use isolated git worktrees (`using-git-worktrees`) or wait for the interface to land.
5. **Work while children run.** The lead agent must continue with non-overlapping work (contracts, integration, review, docs) instead of waiting. Do not poll, sleep, or repeatedly check on sub-agent progress; results arrive automatically.
6. **Review and verify everything centrally.** Treat sub-agent output as untrusted until reviewed and tested by the lead. Run all required checks yourself after integration (§7). Use `requesting-code-review` and a fresh review sub-agent for major features before calling them done.
7. **Never outsource safety-critical judgment blindly.** Live-shell quoting/injection tests, transaction rollback, and restart-launch argv changes require lead verification even when implemented by a sub-agent.
8. If the `subagent` tool is genuinely unavailable in a session, parallelize independent tool calls where possible and say so; do not pretend sub-agents were used.

A typical parallel pattern for Phase 1: lead lands `environ-core` + bash/fish reference adapters → fan out 4 adapter sub-agents (zsh+sh, ksh+tcsh/csh, pwsh+nu, elvish+xonsh) with disjoint files → lead integrates, runs the live-shell matrix, and requests a security/quoting review sub-agent.

---

## 2. Project mission and scope

**Environ** is a Linux desktop app for managing persistent environment variables across every shell identified as editable. The UI is built with **Rust + GPUI Kit 1.1.0** (GPUI under the hood).

**v1.0 ships all eleven shells — no deferrals:** bash, zsh, fish, sh/dash, ksh (ksh93/mksh), tcsh, csh, PowerShell (`pwsh`), Nushell (`nu`), Elvish, and Xonsh. An adapter without passing live-shell tests is a release blocker, never a reason to drop or hide a shell.

**Core product flow:** choose a shell → manage variables (shared or shell-specific overrides) → review exact diffs → transactional apply with backups/rollback → **Restart shells? prompt**:

- **Restart now** opens a fresh terminal window for each selected changed shell (via `xdg-terminal-exec` or a verified emulator table, using adapter-owned fixed argv). It never injects into, signals, or closes existing terminals.
- **Restart later** writes pending flags (`pending_restarts.toml`); the workspace shows a pending badge/banner with **Restart now** and **Dismiss**.

**Key spec locations in `PLAN.md`:**

| Topic | Section |
|---|---|
| Scope, shells, stories | §2–§4 |
| Persistence, state schema, loader markers, transaction, restart flow | §5 (restart flow is §5.10) |
| UX, wireframes, copy, components | §6 |
| Architecture, traits, services, GPUI entities | §7 |
| Shell adapter rendering rules and fresh-session launch table | §8 (launch table is §8.9) |
| Testing and release gates | §9 |
| Phased roadmap | §10 |
| Packaging and risks | §11–§12 |
| Environment/tooling/skills audit | Appendix A |

If implementation reveals a better decision, update `PLAN.md` (and add an ADR note in §13) in the same change. Do not silently diverge from it.

---

## 3. Skills and tools to use

All skills are installed globally under `~/.agents/skills` (52 total; OpenCode auto-discovers them from there; lock file `~/.agents/.skill-lock.json`). Load a skill with the `skill` tool **before** doing the work it covers. Update all skills with `npx skills update -g -y`.

### GPUI / GPUI Kit

| Skill ID | When to load |
|---|---|
| `gpui-kit` | **Always** before GPUI Kit setup, component selection, state ownership, actions, async, tests, driver, or architecture decisions. It contains the normative Coding Guides and GPUI references. |
| `gpui-kit-design-guides` | **Always** before designing or changing a screen, layout, spacing, hierarchy, colors, density, overlays, copy, or reviewing UI quality. |
| `gpui` | Generic GPUI best-practice rules (core ownership, entities, render, events, async, styling, anti-patterns). Use alongside the official `gpui-kit` skill. |

GPUI Kit non-negotiables (from the installed skill — read the full skill for details):

- Depend on **`gpui-kit` only** (`gpui-kit = "=1.1.0"`); import GPUI as `use gpui_kit::*;`. Never add a direct GPUI dependency.
- **Never invent an API.** Before using a component or method, check the real signature in the installed skill references and the actual crate source (`~/.cargo/registry/src/*/gpui-kit-1.1.0`, `gpui-component-1.1.0`, `gpui-base-1.1.0`) or docs.rs. A plausible-looking method that does not exist is the most common failure.
- Follow the Design Guides: existing components before custom primitives, semantic theme tokens only (no hard-coded colors), desktop patterns, visible state, honest feedback.
- Keep retained state in `Entity<T>`/`InputState`, not in `render()`; repeated elements need domain-derived stable `ElementId`s.
- Use `#[gpui_kit::test]`, `TestAppContext`, `TestWindowExt`, AccessKit semantics, and the `gpui-kit/driver` feature for UI verification (see `PLAN.md` §9.5).

### Rust

The pre-existing `actionbook/rust-skills` pack is installed (38 skills): `rust-router`, `coding-guidelines`, `m01-ownership` … `m15-anti-pattern`, `unsafe-checker`, `domain-cli`, `domain-web`, `rust-refactor-helper`, `rust-symbol-analyzer`, etc.

- Load **`rust-router`** for any Rust question, compiler error, design choice, or API usage; follow its routed sub-skills.
- Load **`m06-error-handling`**, **`m01-ownership`**, **`m03-mutability`**, **`m04-zero-cost`**, **`m05-type-driven`**, **`m07-concurrency`**, **`m11-ecosystem`**, **`m12-lifecycle`**, **`m10-performance`** as relevant to the task.
- Load **`unsafe-checker`** for any `unsafe`/FFI. Prefer safe Rust; `unsafe` needs written justification and review.
- **`coding-guidelines`** holds Rust style rules; follow it for naming, formatting, comments, and clippy-clean code.

### Workflow / quality

From `obra/superpowers` (installed): `dispatching-parallel-agents`, `subagent-driven-development`, `writing-plans`, `executing-plans`, `test-driven-development`, `systematic-debugging`, `verification-before-completion`, `requesting-code-review`, `receiving-code-review`, `using-git-worktrees`, `finishing-a-development-branch`.

- Use `test-driven-development` for adapters, core logic, planner/transaction behavior, and bug fixes: write the failing test first, then implement.
- Use `systematic-debugging` for any bug, failing test, or unexpected behavior before proposing fixes.
- Use `verification-before-completion` before claiming anything is done: run the commands and read the output.
- Use `writing-plans`/`executing-plans`/`subagent-driven-development` when executing `PLAN.md` phases.
- Use `requesting-code-review` (and actually dispatch a review sub-agent) after major features; use `receiving-code-review` when handling findings.

### Tools available (pre-installed)

- **Rust:** `rustc`/`cargo` 1.100.1, clippy, rustfmt, `cargo nextest`, `cargo binstall`, `bacon`, `cargo watch`, `cargo audit`, `cargo deny`, `cargo machete`, `cargo expand`, `cargo fuzz`, `cargo insta`, `cargo llvm-cov`, `hyperfine`, `samply`, `just`, `sccache`, `typos`.
- **System / QA:** `shellcheck`, `vulkaninfo`, `xdg-terminal-exec`, `wildos-terminal` (desktop default terminal), `desktop-file-validate`, `appstreamcli`, `dpkg-shlibdeps`, `gh`, `jq`, `rg`, `fd`.
- **All eleven target shells are installed locally:** bash, zsh, fish, dash, ksh, mksh, tcsh, csh, elvish, xonsh (`/usr/bin`), plus PowerShell 7.7.1 (`~/.local/bin/pwsh`) and Nushell 0.118.0 (`~/.local/bin/nu`).
- **GPUI Kit build:** verified to compile and link on this machine (`gpui-kit = "=1.1.0"`, clean debug build ≈ 2m44s; `target/` ≈ 5 GB). `environ-core`/`environ-shells`/most of `environ-services` do not compile GPUI — keep them GPUI-free so their tests stay fast.

Useful commands (once the workspace exists):

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo nextest run -p environ-core -p environ-shells
REQUIRE_SHELLS=1 cargo test -p environ-shells --features live-shells
cargo test -p environ-services
cargo test -p environ-app --features test-support --test ui_workspace
cargo test -p environ-app --features test-support --test ui_restart
cargo run -p environ-app --features driver     # dev/inspection only; isolated HOME, stub launcher for Restart now
```

`just` recipes and `.cargo/config.toml` (e.g. `rustc-wrapper = "sccache"`) should be added in Phase 0 once verified; keep the raw cargo commands working regardless.

---

## 4. Architecture rules

Read `PLAN.md` §7 before changing architecture. Summary:

```text
environ-app ──► environ-services ──► environ-shells ──► environ-core
      │                  │                                   ▲
      └──────────────────┴───────────────────────────────────┘
```

| Crate | Owns | Must not |
|---|---|---|
| `environ-core` | Domain types, resolution, validation/diagnostics, catalog, marker constants, `ShellAdapter` trait, plan types | File I/O, GPUI, shell syntax strings |
| `environ-shells` | Per-shell adapters: targets, quoting, rendering, loaders, markers, scanners, probes, fresh-session args, detection | Write user files, hold app state, depend on GPUI |
| `environ-services` | XDG paths, state/settings store, planner, transaction, backups, watcher, lock, probe runner, pending restart store, `ShellRestarter`/terminal launcher | Render UI, expose GPUI types |
| `environ-app` | GPUI entities/views, actions, dialogs/sheets, theme, `RestartController`, prompt/banner, background task orchestration | Reimplement shell syntax, terminal argv, or file safety rules |

- Organize `environ-app` by **capability** (`shells/`, `workspace/`, `variables/`, `import/`, `apply/`, `restart/`, `history/`, `settings/`, `shared/`), not by global `models/`/`views/` folders.
- One retained state owner per capability (`WorkspaceController`, `PreviewController`, `RestartController`, `HistoryController`, `ImportController`, `SettingsController`); presentational children get props and callbacks.
- Strict dependency direction; no GPUI types in core/shells/services. Keep engine logic headlessly testable.
- Key data contracts: canonical `state.toml`; generated files `generated/<shell>.<ext>`; loader markers `# >>> environ:managed-loader v1 >>>` / `# <<< environ:managed-loader v1 <<<`; `ApplyReceipt.changed_shells`; `pending_restarts.toml`; `ShellAdapter::fresh_session_args(targets)` + `launch_binaries()`; `ShellRestarter::{plan_launch, launch}`.
- `gpui-kit = "=1.1.0"`, Rust 1.100+ (toolchain 1.100.1 pinned), edition 2024. Typed `thiserror` errors in libraries; no `unwrap`/`expect`/`panic!` in production paths without written justification. No network/HTTP dependency in v1.
- No generic shell-escaping crate. Quoting lives in each adapter and is proven by live-shell tests.

---

## 5. Safety invariants — non-negotiable

These are correctness and safety requirements, not suggestions. Every sub-agent prompt must repeat the applicable ones.

1. **Never touch real user dotfiles during development, tests, demos, or driver runs.** Always use a temporary `HOME` and `XDG_CONFIG_HOME`/`XDG_STATE_HOME` (e.g. `tempfile::TempDir`). The owner's real `~/.bashrc`, `~/.profile`, `~/.zshenv`, `~/.config/fish/`, and other startup files are off-limits. Live-shell probes use `env_clear()` with controlled `HOME`/`PATH`/`TERM` and never source real user rc files.
2. **No `sudo`, no password handling in project code, tests, or docs.** The app edits only user-owned files and never writes system-wide files or `/proc`. Sudo credentials must never be written to repo files, logs, skill files, agent prompts, or commit messages.
3. **Generated code is a security boundary.** Every shell adapter must quote every value and prove byte-exact round-trip with adversarial inputs (`'`, `"`, `\`, `$`, backticks, newlines, `!`, `;`, `$(...)`, canary-file payloads) in real shells. Only self-referential expansion for Prepend/Append is allowed; no interpolation of user values into code. No adapter is "done" without live-shell semantic tests (`PLAN.md` §8.8, §9.3).
4. **All eleven shells are release-gating.** Never remove, hide, stub, or defer a shell to make tests pass. Live-shell tests must run in CI with `REQUIRE_SHELLS=1`; a missing/broken shell blocks release.
5. **File safety:** loader-block-only edits to startup files; generated files hold assignments only; atomic temp-file + fsync + rename in the destination dir; preserve existing modes and symlinks (write to resolved target); backups + journal before first write; state.toml last; conflict on fingerprint mismatch; rollback on failure. Never lossily convert encoding or overwrite external changes.
6. **Secrets:** never log variable values, file contents, or environment dumps; mask secret values in UI and diff preview; new files `0600`; never claim Environ is a secret vault. Shell startup files are plaintext.
7. **Restart semantics:** Restart now **only opens a fresh terminal window** via `ShellRestarter`/adapter-owned fixed argv. Never build a shell command string, never include variable names/values in launch args, never inject into/kill/close existing terminals. `xdg-terminal-exec` first, verified emulator table second, no raw `$TERMINAL` parsing. Restart failures keep pending flags and show a recoverable error + reload hint. Never block or roll back an applied transaction because a restart failed.
8. **UX honesty:** new terminals only; deleting a managed variable ≠ Unset; existing shells unchanged; prompt copy in `PLAN.md` §6.8 is the meaning baseline.
9. **GPUI discipline:** only `gpui-kit`; no invented APIs; no hard-coded colors outside theme tokens; check crate source for real signatures; verify behavior with UI tests rather than assuming.
10. **No destructive git operations** without explicit owner approval (no force-push, hard reset of shared work, deleting branches/worktrees with unmerged work). Do not commit, amend, or push unless the owner asks.

---

## 6. Implementation workflow

1. **Orient:** read `PLAN.md` sections for the task; inspect the current tree; check `git status` if a repo exists. For any implementation phase, check whether the prerequisite phase exit criteria are met; if not, close the gap or report it rather than building on sand.
2. **Load skills:** GPUI work → `gpui-kit` + `gpui-kit-design-guides` (+ `gpui`); Rust work → `rust-router` and relevant `m*` skills; process skills as above.
3. **Design/plan:** for multi-step tasks use `writing-plans`; break work into independent units suitable for parallel sub-agents; land or explicitly freeze shared interfaces first.
4. **Parallelize:** dispatch sub-agents per §1, then work on non-overlapping integration/contracts while they run.
5. **Test-first:** for engine and adapter work, add failing unit/golden/live-shell tests before or alongside implementation; use table-driven tests and adversarial values. For UI, add headless GPUI integration tests (`#[gpui_kit::test]`) and use `gpui-kit/driver` screenshots for visual review (isolated HOME, stub launcher for Restart now).
6. **Integrate and verify:** review sub-agent changes, run formatting, clippy, unit tests, live-shell tests (when relevant), services tests, and UI tests affected by the change. Read actual command output; never claim success without evidence (`verification-before-completion`).
7. **Review:** before finishing a significant feature, dispatch a fresh review sub-agent (spec compliance, safety/quoting, tests, regressions) or use `requesting-code-review`; address findings.
8. **Document:** update `PLAN.md`/ADR notes for design changes, `docs/shell-matrix.md` and README when user-visible behavior/coverage changes.

### Phase order (from `PLAN.md` §10)

0. Technical spike & workspace setup (environment is already provisioned; verify real window + test harness + `xdg-terminal-exec` command passing)
1. Core domain + **all eleven** shell adapters with live tests (reference adapters first, then parallelize)
2. Safe file engine (state, planner, transaction, backups, watcher)
3. Vertical slice: bash end-to-end in GPUI Kit UI **including Restart now / Restart later**
4. Remaining shells, overrides, import, targets, multi-shell restart prompt
5. Restart flow hardening, history, settings, polish, accessibility
6. Packaging, docs, clean-VM release validation

Never claim a phase complete while its exit criteria or adapter DoD boxes are unmet. Keep a short ledger of decisions/rulings when executing a phase.

---

## 7. Definition of done (any task)

- [ ] Formatted (`cargo fmt --all -- --check`) and clippy-clean (`cargo clippy --workspace --all-targets -- -D warnings`) for touched crates.
- [ ] Tests added/updated at the right level: unit/property, golden, live-shell, services integration, GPUI UI, or driver screenshots.
- [ ] All required verification commands actually run, with output read and reported.
- [ ] Safety invariants (§5) upheld: temp HOME/XDG in tests, no real dotfiles touched, no secrets in logs, no shell/argv injection.
- [ ] `PLAN.md` and relevant docs updated if behavior, interfaces, or scope changed.
- [ ] No invented GPUI/shell APIs; references checked in crate source or docs.
- [ ] No hard-coded theme colors; no silent error states; user-facing copy stays honest.
- [ ] If sub-agents were used: their work reviewed, integrated, and verified by the lead.

---

## 8. Quick environment facts

- **OS:** Wild OS 0.1 Beta 2 (Debian 13 trixie base), kernel 7.3.4, x86_64; KDE Wayland (`WAYLAND_DISPLAY=wayland-0`) with X11 `DISPLAY=:0`.
- **Rust:** 1.100.1 stable; clippy, rustfmt, rust-analyzer, rust-src, llvm-tools installed.
- **Vulkan:** Intel RPL-U GPU + llvmpipe software device, Vulkan 1.4.354; `vulkaninfo` available.
- **GPUI Kit:** 1.1.0 (latest as of 2026-12-21), compile/link smoke-tested. Window run and headless test harness are Phase 0 tasks.
- **Terminal launch:** `xdg-terminal-exec` 0.12.3 resolves the desktop default terminal `/usr/bin/wildos-terminal`. Passing a shell command through it is a Phase 0/3 verification item.
- **Skills:** 52 in `~/.agents/skills`; global instructions in `~/.config/opencode/AGENTS.md` (bid-folder layout, unrelated to this repo).
- **Plan:** `PLAN.md` (authoritative). **This file:** `AGENTS.md`.
- **Repository:** <https://github.com/yehoshu1/environ> · **License:** MITNC-1.0 (`LICENSE`, `LicenseRef-MITNC-1.0`; source-available MIT + no Claude — do not relicense to MIT/Apache without owner approval). No Code of Conduct file (owner preference).
- **OpenCode docs:** <https://opencode.ai/docs/skills/>, <https://opencode.ai/docs/agents/>, <https://opencode.ai/docs/instructions/>.
