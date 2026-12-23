# Environ — Implementation Plan

**Working name:** Environ  
**Status:** Implemented (v0.1.0) — see Appendix C for verification status and remaining manual QA items  
**Date:** 2026-12-21 (implemented 2026-12-21/22)  
**Target:** Linux desktop, v1.0 (x86_64 first)  
**Stack:** Rust 1.100+, GPUI Kit 1.1.0 (GPUI, `gpui-kit` crate)  
**Plan location:** `/home/joshua/projects/environ/PLAN.md`

> **Assumption:** "Raft" in the request is read as **Rust**. GPUI Kit is a Rust desktop UI framework built on Zed's GPUI.

---

## 1. Executive summary

Environ is a Linux desktop application for managing persistent environment variables across the most widely used shells. A user picks a shell, adds or edits variables, chooses which shells each variable applies to, reviews the exact file changes, and applies them.

Linux has no single registry for environment variables. Each shell reads its own startup files. Environ therefore works the way shells actually work:

1. **A canonical variable library** lives in the app's config directory (`~/.config/environ/state.toml`).
2. **Per-shell snippets are generated** from that library (`~/.config/environ/generated/<shell>.*`).
3. **One guarded loader block** is inserted into each selected startup file (for example `~/.bashrc`, `~/.zshenv`, `~/.config/fish/config.fish`). The block sources the generated snippet.
4. **Apply is transactional:** preview every diff, back up every affected file, write atomically, detect external edits, and roll back on failure.
5. **Restart prompt after apply:** every successful apply that changes a shell's files asks whether to restart the affected shell(s), with **Restart now** and **Restart later**. Restart now opens a fresh terminal window running that shell so the new startup files are loaded; Restart later keeps a persistent reminder so the restart can be done when convenient. Environ never tries to inject commands into, or forcibly close, an existing terminal.

This gives a clean separation between what the user intends (the variable library) and how each shell expresses it (quoting, `export`, `set -gx`, `setenv`, `$env:`, `$env.`, `set E:`, `$NAME`, prepend/append semantics, unset, loader syntax, and fresh-session launch arguments).

The UI is built with **GPUI Kit 1.1.0** using its existing components: `Sidebar`, `DataTable`/`VirtualList`, `Input`, `Select`, `Switch`, `Form`, `Resizable`, `Sheet`/`Dialog`, `Diff`, `Notification`, `Settings`, `Command`, `Empty`, `Tooltip`, and semantic themes. No custom rendering primitives are needed for v1.

**Scope of v1.0 — no shell left out:** all shells identified as editable are included in the first release, with live-shell tests as a release gate: **bash, zsh, fish, POSIX sh/dash, ksh (ksh93/mksh), tcsh, csh, PowerShell (`pwsh`), Nushell (`nu`), Elvish, and Xonsh**. Nothing from that list is deferred to v1.1. Editing `/etc/environment`, systemd user environment, PAM, or running processes is explicitly out of scope for v1.0.

**Estimated effort:** 27–41 engineer-days across seven phases, plus contingency (≈ 34–51 days with 25% contingency). A bash-only vertical slice — including the post-apply restart prompt — is working by the end of Phase 3, before the remaining shells, import, history, and polish are added.

---

## 2. Assumptions and locked defaults

Because implementation can proceed without synchronous answers, these defaults are locked unless the owner changes them. None of them block Phase 0–2.

| Decision | Default | Notes / when to revisit |
|---|---|---|
| Product name / binary / app ID | `Environ` / `environ` / `dev.environ.Environ` | Placeholders; change before packaging if desired |
| Platform | Linux x86_64 desktop, Wayland + X11 | Architecture stays portable; no Windows/macOS work in v1 |
| Language / UI | Rust, GPUI Kit `1.1.0`, upstream `gpui-pre` backend | Do not add a direct GPUI dependency |
| UI language | English | GPUI Kit i18n is available if localization is added later |
| Persistence | Canonical TOML library + generated shell snippets + loader blocks | See §5 |
| Shells in v1.0 | **All identified shells:** bash, zsh, fish, sh/dash, ksh, tcsh, csh, pwsh, nu, elvish, xonsh | No shell is deferred; each adapter must pass live-shell tests before release |
| Privilege | None. User-owned files only, no `sudo` | System-wide targets are post-1.0 |
| Scope of a new variable | All integrated shells by default; "Only selected shells" is one click away | Prominent scope control in editor |
| Review before apply | On by default, every apply | Can be skipped in Settings after the user is comfortable |
| Secrets | Masked in UI/logs/diffs, file mode `0600`; **not** a secret manager | Real secrets should use a dedicated secret manager |
| Backups | Newest 20 transactions, `0600` | Configurable in Settings |
| Delete vs unset | Delete stops managing; Unset explicitly removes an inherited value | Copy explains the difference |
| Post-apply restart prompt | On by default after every successful apply for each installed shell whose files changed | Lists affected shells with checkboxes; **Restart now** launches a fresh terminal window per selected shell; **Restart later** stores a pending reminder |
| Restart implementation | Fresh terminal session via `xdg-terminal-exec` (preferred) or a verified terminal-emulator table; adapter-owned launch argv | Never injects into or closes existing terminals; no terminal found → copy reload command and keep pending |
| Pending restart | Persisted in `$XDG_STATE_HOME/environ/pending_restarts.toml`; shown as a badge/banner with **Restart now** and **Dismiss** until the app restarts the shell or the user dismisses it | Cannot detect manual terminal restarts; user can dismiss |
| Telemetry / network | None | App works fully offline |
| License | **Owner decision before public release** | Include GPUI Kit Apache-2.0 notices |

---

## 3. Product definition

### 3.1 Problem

Setting an environment variable permanently on Linux depends on the shell and on *how* that shell was started:

- bash, zsh, fish, sh, ksh, tcsh, csh, PowerShell, Nushell, Elvish, and Xonsh each use different files, syntax, quoting rules, and startup modes.
- A login shell, an interactive terminal, a graphical session, a script, and a systemd service can all see different values.
- Editing dotfiles by hand makes it easy to corrupt quoting, produce trailing colons in `PATH` (which means "current directory"), overwrite existing values, or lose changes when a file is also managed by a dotfiles repository.
- There is no honest way for a desktop app to change the environment of shells or processes that are already running. It can, however, offer to open a fresh terminal session of the changed shell, and remind the user to do so later.

### 3.2 Mental model shown to the user

> **Environ updates shell startup files. Changes take effect in terminals and apps started after applying. Shells that are already open keep their current environment.**

When an apply changes a shell, Environ follows up with:

> **Restart now opens a new terminal window with a fresh shell session so the new environment is loaded. Restart later keeps a reminder in the app. Existing terminal windows are not closed or modified.**

And wherever deletion is offered:

> **Deleting a managed variable stops setting it in new shells. It may still be inherited from the desktop session or parent shell. Use "Unset" to explicitly remove an inherited value.**

### 3.3 Goals

- **G1 — One place, every editable shell:** manage variables once, target all shells or specific shells, with per-shell overrides where syntax or values differ. v1.0 covers every shell identified in §4: bash, zsh, fish, sh/dash, ksh, tcsh, csh, pwsh, nu, elvish, and xonsh.
- **G2 — Correct shell code:** generate native, safely quoted syntax for every supported shell, with live-shell tests proving the exported values round-trip byte-for-byte.
- **G3 — Safe by construction:** preview diffs, back up before writing, write atomically, preserve symlinks and permissions, detect external edits, and never leave half-applied state.
- **G4 — Fast, modern desktop UI:** keyboard-friendly, searchable, virtualized table, inline validation, and a focused editor with a live snippet preview.
- **G5 — Truthful UX and easy activation:** clearly separate managed variables from inherited ones, show which file each shell loads, never imply that running processes change, and offer a truthful **Restart now / Restart later** flow that opens a fresh shell session when the user wants immediate activation.
- **G6 — Maintainable shell coverage:** each shell is an adapter with a fixed contract, fresh-session launch argv, and its own tests; all adapters ship in v1.0, and adding future shells is routine.

### 3.4 Non-goals for v1.0

- Editing `/etc/environment`, `/etc/profile`, PAM, or other system-wide files.
- Editing systemd user environment (`environment.d`, `systemctl --user`), desktop-session environment, or container environments.
- Changing environment variables in already-running terminals or processes, or injecting commands into existing terminal windows. "Restart now" opens a fresh terminal window instead; the user closes old terminals when ready.
- Editing fish universal variables (`fish_variables`) directly.
- Rewriting or "taking over" existing arbitrary user assignments in dotfiles. v1 discovers them and can import literal values into the managed library; originals are left untouched.
- Storing or fetching secrets from a vault. Values in generated files are plaintext, as any shell startup file must be.
- Cloud sync, profiles/workspaces, or team sharing.
- Windows/macOS targets, Flatpak/Snap, or auto-update.

### 3.5 Representative user stories and acceptance examples

| # | Story | Acceptance |
|---|---|---|
| U1 | First run: "Which shells do you use?" | Detected shells shown with `$SHELL` preselected; nothing is written until the first explicit Apply |
| U2 | Add `EDITOR=nvim` for all shells | Preview lists all affected files; after apply, the restart prompt appears for installed affected shells; new bash, zsh, fish, and dash sessions export `EDITOR=nvim`; an already-open shell still has its old value |
| U3 | Override `EDITOR` for fish only | Fish sees the override; bash/zsh see the shared value; table marks the override clearly |
| U10 | Apply changes for bash, then choose **Restart now** | A new terminal window opens running a fresh bash session; the workspace shows bash no longer pending; existing terminals are untouched; no variable values are interpolated into a command line |
| U11 | Apply changes, then choose **Restart later** | No window opens; `pending_restarts.toml` records the affected shells; header/banner shows "Restart pending" with **Restart now**; restarting later launches the fresh session and clears the flag |
| U12 | **Restart now** but no terminal emulator is available, or the shell binary is missing | Dialog reports the problem, disables or fails that shell gracefully, offers the copyable reload command, and keeps the pending flag; other shells in the same batch still launch |
| U4 | Prepend `~/.local/bin` to `PATH` | New shells begin with that directory and retain existing entries; an unset `PATH` does not produce a trailing colon |
| U5 | External edit while app is open | Apply is blocked with a conflict; no file is overwritten; reload + re-preview recovers |
| U6 | Dotfile is a symlink into a dotfiles repo | Apply updates the symlink target in place; the symlink remains a symlink |
| U7 | Restore a previous transaction | Files and app state return to the snapshot through a new, previewed transaction |
| U8 | Import existing `export EDITOR=vim` | Listed with file/line; import copies it into the library; original line remains untouched; dynamic values such as command substitutions are shown but not importable |
| U9 | Add a secret-looking variable | Masked in table, editor, and diff preview; never logged; generated files and new startup files created with mode `0600`; user sees a plaintext warning |

---

## 4. Supported shells and startup semantics

### 4.1 Support matrix

"Default target" is the file that receives the Environ loader block when a shell is first set up. Users can change or add targets in **Startup targets**. Loader blocks are only ever appended by Environ; existing content is not rewritten.

| Release | Shell | ID | Default startup target(s) | Native syntax (setting a value) | Notes |
|---|---|---|---|---|---|
| v1.0 · POSIX family | GNU Bash | `bash` | `~/.bashrc` (interactive non-login). Optional: `~/.profile`, `~/.bash_profile`, `~/.bash_login` for login shells | `export NAME='…'` | Login shell reads first existing of `.bash_profile`, `.bash_login`, `.profile`; interactive non-login reads `.bashrc`; non-interactive reads `$BASH_ENV` |
| v1.0 · POSIX family | Zsh | `zsh` | `${ZDOTDIR:-$HOME}/.zshenv` (all invocations). Optional: `.zshrc` (interactive), `.zprofile` (login) | `export NAME='…'` | `.zshenv` also affects non-interactive zsh, which is usually what env vars want; later files may override |
| v1.0 · fish | fish | `fish` | `${XDG_CONFIG_HOME:-$HOME/.config}/fish/config.fish` | `set -gx NAME '…'` | `config.fish` is read for interactive and `fish -c` invocations unless `--no-config`; `conf.d` files run before `config.fish`; PATH-like variables are lists exported colon-joined |
| v1.0 · POSIX family | POSIX sh / dash | `sh` | `~/.profile` | `export NAME='…'` | Login shells and display managers read `.profile`; interactive non-login dash reads `$ENV` if set; generic POSIX syntax also fits ash/yash-compatible profile setups |
| v1.0 · POSIX family | KornShell (ksh93 / mksh) | `ksh` | `~/.profile` (login); optional interactive file referenced by `$ENV`, commonly `~/.kshrc` | `export NAME='…'` | `~/.kshrc` is **not** read by default unless `ENV` points to it; target picker shows both and warns |
| v1.0 · C shell family | tcsh | `tcsh` | Existing `~/.tcshrc`, else existing `~/.cshrc`, else new `~/.tcshrc` | `setenv NAME '…'` | Login `.login` runs after `.tcshrc`; `PATH` is tied to `path`; `!` history expansion needs care |
| v1.0 · C shell family | csh | `csh` | Existing `~/.cshrc`, else new `~/.cshrc` | `setenv NAME '…'` | Legacy; syntax shares the tcsh adapter |
| v1.0 · PowerShell | PowerShell 7+ | `pwsh` | `$PROFILE.CurrentUserAllHosts` → `~/.config/powershell/profile.ps1` | `$env:NAME = '…'` | Optional host-specific `Microsoft.PowerShell_profile.ps1`; case-sensitive env names on Linux |
| v1.0 · Nushell | Nushell | `nu` | `$nu.env-path`, normally `~/.config/nushell/env.nu` | `$env.NAME = '…'` | `env.nu` is read before `config.nu`; `$env.PATH` is a list; probe installed `nu` for the real path, fall back to XDG |
| v1.0 · Elvish | Elvish | `elvish` | `${XDG_CONFIG_HOME:-$HOME/.config}/elvish/rc.elv` | `set E:NAME = '…'` | Env vars live in the `E:` namespace; interactive Elvish reads `rc.elv`; quoting, unset, and loader forms locked by live tests (not deferred) |
| v1.0 · Xonsh | Xonsh | `xonsh` | `${XDG_CONFIG_HOME:-$HOME/.config}/xonsh/rc.xsh` | `$NAME = '…'` | Python-like syntax; interactive Xonsh reads `rc.xsh`; quoting, unset, and loader forms locked by live tests (not deferred) |

**All eleven shell IDs above ship in v1.0.** No shell is deferred to a later release. An adapter that has not passed its live-shell tests is a release blocker, not a reason to remove the shell from the release notes. "ksh" covers ksh93 and mksh through the same adapter; "sh" covers dash and other POSIX shells using `~/.profile`; tcsh and csh share syntax but have separate IDs, default targets, and detection.

**Baseline versions tested in CI:** bash 5.x, zsh 5.9+, fish 4.x (3.6+ expected to work), dash 0.5.12+, ksh93u+ and mksh, tcsh 6.24+, PowerShell 7.4+, Nushell 0.110+ (current stable), Elvish 0.21+, Xonsh 0.19+. Older versions may work but are not release-gated.

### 4.2 Startup modes the app cannot cover

The UI and documentation must be explicit about these blind spots:

- Invocations that skip startup files: `bash --norc`, `bash --noprofile`, `zsh -f`, `fish --no-config`, `env -i`, most non-interactive scripts.
- Login vs non-login differences: adding a loader only to `~/.bashrc` does not affect a login shell that does not source it, or graphical sessions that only read `~/.profile` / `~/.bash_profile`.
- Files sourced later can override earlier values (for example `.zprofile` or `.zshrc` after `.zshenv`; `Microsoft.PowerShell_profile.ps1` after `profile.ps1`; service managers that never start a shell).
- systemd user services, desktop launchers, cron, and SSH sessions have their own environment rules. These are post-1.0 integrations.

The **Startup targets** dialog mitigates this by showing the detected startup files for each shell, explaining which mode each file covers, and letting the user add a loader to more than one target. Import/shadow warnings flag when a later assignment may override a managed one.

### 4.3 Detection

Detection runs off the UI thread at startup:

1. Current login shell from `$SHELL` (basename).
2. Known shell binaries found on `PATH` (`bash`, `zsh`, `fish`, `sh`, `dash`, `ksh`, `ksh93`, `mksh`, `tcsh`, `csh`, `pwsh`, `nu`, `elvish`, `xonsh`) and entries in `/etc/shells`.
3. Existing config files and environment (`ZDOTDIR`, `XDG_CONFIG_HOME`); for PowerShell, default XDG paths plus probe; for Nushell, `nu -c '$nu.env-path'` if installed, else XDG default.
4. Optional `<bin> --version` with a 500 ms timeout, for display only.

A shell that is not installed can still be configured ("Configure anyway") because its files may be synced or installed later. Detection is advisory; the variable engine always operates on explicit paths stored in state.

---

## 5. Persistence and safety model

### 5.1 Files owned or touched

| Path | Purpose | Mode |
|---|---|---|
| `$XDG_CONFIG_HOME/environ/state.toml` (default `~/.config/environ/`) | Canonical library, enabled shells, targets, applied fingerprints | dir `0700`, file `0600` |
| `$XDG_CONFIG_HOME/environ/settings.toml` | UI/theme/behavior preferences (no variables) | `0600` |
| `$XDG_CONFIG_HOME/environ/generated/<shell>.<ext>` | Generated snippet per enabled shell | dir `0700`, file `0600` |
| User startup files in selected targets | One marked loader block per target | Existing mode preserved; new files `0600` |
| `$XDG_STATE_HOME/environ/backups/<txn-id>/` | Before/after snapshots + manifest + journal | dir `0700`, files `0600` |
| `$XDG_STATE_HOME/environ/logs/environ.log` | Rotating diagnostics; never contains values | `0600` |
| `$XDG_STATE_HOME/environ/pending_restarts.toml` | Shells with applied changes waiting for a **Restart later** reminder; cleared on successful restart/dismiss | `0600` |
| `$XDG_STATE_HOME/environ/app.lock` | Single-instance / apply lock | `0600` |

The app never edits files outside this list (other than a startup target the user explicitly selects), and never edits system-wide files.

### 5.2 Canonical state schema

```toml
schema_version = 1
revision = 4
active_shell = "bash"

[[variables]]
id = "0194f3c2-6a1e-7c3a-9d5e-1b2c3d4e5f60"   # UUID v7, stable across renames
name = "EDITOR"
operation = "set"            # set | prepend | append | unset
value = "nvim"               # empty for unset
description = "Default terminal editor"
enabled = true
secret = false
scope = { kind = "all" }     # or { kind = "shells", shells = ["fish", "zsh"] }

[[variables]]
id = "0194f3c2-6a1e-7c3a-9d5e-1b2c3d4e5f61"
name = "PATH"
operation = "prepend"
value = "/home/you/.local/bin"
enabled = true
secret = false
scope = { kind = "shells", shells = ["bash", "zsh", "fish", "sh"] }

[[variables]]
id = "0194f3c2-6a1e-7c3a-9d5e-1b2c3d4e5f62"
name = "EDITOR"
operation = "set"
value = "hx"
enabled = true
secret = false
scope = { kind = "shells", shells = ["fish"] }   # overrides shared EDITOR for fish

[shells.bash]
enabled = true
targets = ["/home/you/.bashrc", "/home/you/.profile"]

[shells.fish]
enabled = true
targets = ["/home/you/.config/fish/config.fish"]

[applied]
transaction_id = "01J..."
applied_at = "2026-12-21T22:15:00Z"
# SHA-256 hex of each managed file after the last successful apply; "absent" if it did not exist.
[applied.files]
"/home/you/.bashrc" = "…"
"/home/you/.profile" = "…"
"/home/you/.config/fish/config.fish" = "…"
"/home/you/.config/environ/generated/bash.sh" = "…"
"/home/you/.config/environ/generated/fish.fish" = "…"
```

Rules:

- `state.toml` is the **last applied desired state**; it is written only inside a successful transaction, as the commit point.
- `settings.toml` is separate so UI preference changes do not rewrite or back up variable state.
- `revision` increases on each successful apply. Unknown future `schema_version` is refused with a clear message, never overwritten.
- Corrupt state: show a recovery dialog with the parse error, backups folder, and option to quit. Never silently reset.
- `applied.files` enables drift detection: on startup, hash every recorded file and compare.
- **Pending restarts are runtime metadata, not desired state.** They live in `pending_restarts.toml`, are written atomically, and never enter the apply transaction or backups. Structure:

```toml
# $XDG_STATE_HOME/environ/pending_restarts.toml
schema_version = 1

[[pending]]
shell = "bash"
transaction_id = "01J..."
since = "2026-12-21T22:15:00Z"

[[pending]]
shell = "fish"
transaction_id = "01J..."
since = "2026-12-21T22:15:00Z"
```

### 5.3 Variable model

```rust
pub struct VariableId(pub String);                 // UUID v7
pub enum Operation { Set, Prepend, Append, Unset }
pub enum Scope { All, Shells(BTreeSet<ShellId>) }

pub struct Variable {
    pub id: VariableId,
    pub name: String,
    pub operation: Operation,
    pub value: String,          // empty for Unset
    pub description: Option<String>,
    pub enabled: bool,
    pub secret: bool,
    pub scope: Scope,
}
```

**Operations**

| Operation | Meaning | Generated behavior |
|---|---|---|
| Set | Replace with an exact value, including the empty string | Shell-native assignment |
| Prepend | Insert one or more `:`-separated entries before the inherited value | Prepends without creating a leading/trailing separator when the variable is unset or empty |
| Append | Insert one or more `:`-separated entries after the inherited value | Appends without creating a separator when the variable is unset or empty |
| Unset | Explicitly remove the variable from the shell environment | `unset` / `set -e` / `unsetenv` / equivalent |

`Prepend` and `Append` are defined as **colon-delimited path-list operations** and the editor labels them accordingly. They are the recommended way to modify `PATH`, `MANPATH`, `XDG_DATA_DIRS`, `LD_LIBRARY_PATH`, and similar variables. Exact-value Set is always available.

**Name and value validation**

- Name: `^[A-Za-z_][A-Za-z0-9_]*$`, 1–255 bytes. This portable rule works in every supported shell and keeps snippets valid across shells. Names are case-sensitive; warn on case-colliding names (`Path` and `PATH`).
- Value: valid UTF-8, no NUL. The shell files are UTF-8 text, so values must be representable as text.
- Linux `execve` limits a single `NAME=value` string to 32 pages (128 KiB on 4 KiB-page systems). Enforce `name.len() + 1 + value.len() + 1 <= 131072`; warn above 64 KiB and when total managed environment size exceeds 128 KiB.
- `Unset` must have an empty value; `Set` may be empty (this is different from Unset).
- Duplicate rule: at most one shared (`All`) definition per name, and at most one specific definition per `(name, shell)`. A shared variable and one or more shell-specific definitions with the same name are allowed and mean "override".
- Newlines, tabs, quotes, backslashes, `$`, backticks, `!`, glob characters, `#`, and non-ASCII are allowed in values and must round-trip through every adapter.

**Special-name warnings** (non-blocking unless noted)

| Name(s) | Message |
|---|---|
| `PATH` with `Set` | "Setting PATH replaces your existing path. Use Prepend or Append unless you are sure." |
| `IFS` | "Changing IFS can break shell scripts and startup files." |
| `HOME`, `ZDOTDIR`, `XDG_CONFIG_HOME`, `ENV`, `BASH_ENV` | "This changes which configuration files your shell reads and may affect whether Environ's loader is found." |
| `PWD`, `OLDPWD`, `SHLVL`, `_`, `UID`, `EUID`, `PPID`, `SHELLOPTS`, `BASHOPTS`, `RANDOM`, `SECONDS`, `LINENO`, `FUNCNAME`, `PIPESTATUS` | Shell-managed variable; setting it may be ignored or overwritten. **Error** (not applyable) unless the user explicitly confirms under "Advanced" in the editor. |
| `PATH` with `Prepend` containing an empty segment or relative path | Warn: empty/relative PATH entries have security and correctness implications. |

The warning catalog lives in `environ-core` as data, not UI code, so it is unit-testable and reusable.

### 5.4 Resolution and precedence

For a given shell, resolution is deterministic:

1. Consider only `enabled` variables whose scope applies to that shell.
2. For each `(shell, name)`: a shell-specific definition (`Scope::Shells` containing that shell) wins over the shared `Scope::All` definition.
3. Emit at most one resolved definition per name, sorted by `name` (byte order), so generated files are stable and diffs are minimal.
4. If a shared variable is disabled but a shell-specific override is enabled, the override still applies. If a shell-specific override is disabled, the shared value applies again.

```rust
pub struct ResolvedVar {
    pub variable_id: VariableId,
    pub name: String,
    pub operation: Operation,
    pub value: String,
    pub secret: bool,
    pub origin: Origin,        // Shared | ShellSpecific
}
```

The resolution function is pure: `resolve(working_state, shell) -> Vec<ResolvedVar>`.

### 5.5 Generated snippets and loader blocks

Each enabled shell has one generated file. Example for bash:

```sh
# Generated by Environ 1.0.0. Do not edit; changes are overwritten on apply.
# Shell: bash

export EDITOR='nvim'
export PATH='/home/you/.local/bin'${PATH:+:$PATH}
export GOPATH='/home/you/go'
unset OLD_VAR
```

Example for fish:

```fish
# Generated by Environ 1.0.0. Do not edit; changes are overwritten on apply.
# Shell: fish

set -gx EDITOR 'nvim'
set -gx --path PATH '/home/you/.local/bin' $PATH
set -gx GOPATH '/home/you/go'
set -e OLD_VAR
```

**Loader block markers** (same markers in every shell; `#` is a comment in all supported shells):

```text
# >>> environ:managed-loader v1 >>>
…loader lines…
# <<< environ:managed-loader v1 <<<
```

Loader examples (paths are absolute and shell-quoted):

```sh
# bash / zsh / sh / ksh
# >>> environ:managed-loader v1 >>>
if [ -r '/home/you/.config/environ/generated/bash.sh' ]; then
    . '/home/you/.config/environ/generated/bash.sh'
fi
# <<< environ:managed-loader v1 <<<
```

```fish
# fish
# >>> environ:managed-loader v1 >>>
if test -r '/home/you/.config/environ/generated/fish.fish'
    source '/home/you/.config/environ/generated/fish.fish'
end
# <<< environ:managed-loader v1 <<<
```

Rules:

- **Generated files** contain assignments only (plus comments). They never source other files or execute user-provided code.
- **Loader blocks** contain only a guarded source of the generated file; no variable values.
- A new loader block is inserted at the **end** of the target file (ensuring a leading newline if the file lacks a trailing one), so managed values normally win over earlier assignments in that file. On update, an existing block is replaced in place.
- At most one block per file. Missing one marker, duplicate markers, or marker text inside unrelated content is an apply-blocking diagnostic until resolved. Marker parsing is line-based, ignoring trailing `\r`.
- Existing file's dominant line ending (`\n` or `\r\n`) is used for the block. Generated files always use `\n`.
- Generated files are written before loaders are installed; loaders guard for a missing generated file where the shell syntax permits it. On shell disable, loader blocks are removed and the generated file is deleted.
- Paths in loaders are absolute, so shell startup does not depend on `XDG_CONFIG_HOME` matching the app's value. If the home directory or config directory moves, re-apply or edit targets.
- tcsh/csh, PowerShell, Nushell, Elvish, and Xonsh loader forms are specified and locked by live-shell tests in Phase 1; a shell adapter is not "done" until removing and re-adding its loader works in a real shell. All eleven v1.0 shells are release-gated.

### 5.6 Applying changes — transaction algorithm

Every mutation happens in an in-memory working copy. Nothing is written until **Review & apply** is confirmed.

```text
load baseline (last applied state + fingerprints + current files)
        │
        ▼
working copy edits ──► pending count / validation (pure, immediate)
        │
        ▼  Review & apply
build ApplyPlan in memory
  • desired generated files for enabled shells
  • desired startup files (loader inserted / kept / removed)
  • removed generated files for disabled shells
  • new state.toml, backup manifest, human summary
  • diff per changed file + diagnostics
        │
        ▼  user confirms
apply transaction (background task)
  1. acquire app lock
  2. re-read disk: verify state hash/revision and every affected file fingerprint
        ├─ mismatch ──► conflict: abort, keep draft, offer reload + re-preview
  3. create backup dir + manifest + journal (status = in_progress)
  4. save before-content of every affected file (and state.toml)
  5. write created/modified files atomically (temp in same dir → chmod → fsync → rename)
  6. delete files that must be removed (e.g. generated file of disabled shell)
  7. write state.toml atomically last  ← commit point
  8. fsync affected directories; mark journal complete; prune old backups
  9. return new baseline (files + hashes) + changed_shells to UI
 10. UI opens the restart prompt for changed_shells ∩ installed shells
        ├─ Restart now  ──► ShellRestarter launches fresh terminal sessions (per selected shell)
        │                    success: clear pending flag; failure: keep pending, show error + copy hint
        └─ Restart later ──► persist pending_restarts.toml; show pending badge/banner in workspace
  on any error: restore every changed/created file from backup, remove partial new files,
                leave or restore state.toml, mark journal rolled_back, report exact outcome
```

Key properties:

- **Fingerprints:** SHA-256 of raw bytes, `"absent"` for missing files. Checked before backup and again under lock.
- **Atomic writes:** temp file in the destination directory, same permissions as the original (new files `0600`), fsync, `rename`, then fsync the directory.
- **Symlinks:** `lstat` first. If the target is a symlink, resolve the final target and write there; the link itself is untouched. Dangling symlinks and symlink loops are apply-blocking errors. Target paths outside the home directory are allowed only if the user explicitly selected them; the UI shows the resolved path.
- **Permissions:** existing mode is preserved. Read-only files fail with an actionable error before any other file is changed. Owner/group are not changed.
- **Encoding:** files must be valid UTF-8 and free of NUL; invalid files are refused, never lossily converted. Existing BOM, if any, is preserved. Files over 2 MiB are refused for editing with a clear message.
- **Crash recovery:** the journal is persisted before the first write. On startup, an `in_progress` journal triggers a recovery prompt: restore the saved before-snapshot, or inspect the backups folder manually.
- **Idempotence:** building a plan against already-applied files produces zero file operations.
- **App lock:** a second instance exits with "Environ is already running." Apply holds the lock only during the transaction.
- **Restart is post-commit:** a failed or dismissed restart never rolls back or blocks an applied transaction; it only affects pending-restart state.

### 5.7 Backups and restore

- Each transaction stores before/after bytes for all affected files (including `state.toml`), their modes, existence flags, hashes, variable-level change summary, timestamp, and app version.
- Retention: newest 20 transactions by default (configurable 5–100). Pruning happens only after a successful apply.
- Restoring a transaction is **not** a raw copy over current files. It builds a new normal apply plan whose desired content is the chosen snapshot's before-state (files + library). The user sees the diff and applies it as a new transaction, so current external edits trigger conflict checks.
- Backups contain secrets in plaintext just like the original files; they live under the user's state directory with `0700`/`0600` permissions.

### 5.8 Import from existing startup files

Import is a read-only scan followed by an opt-in copy into the managed library. It never modifies the scanned files.

- Scan the known direct startup files for enabled shells (bounded: max 2 MiB and 20,000 lines per file, timeout off the UI thread). Do not follow `source`/`.` includes in v1.
- Recognize only simple, literal assignment forms per shell, for example:
  - bash/zsh/sh/ksh: `export NAME=value`, `NAME=value` followed by `export NAME`, `declare -x NAME=value`, `typeset -x NAME=value`
  - fish: `set -gx NAME value…`, `set -x`, `set -Ux` literals
  - tcsh/csh: `setenv NAME value`
  - pwsh: `$env:NAME = 'literal'`
  - nu: `$env.NAME = 'literal'`
  - elvish/xonsh: literal `set E:NAME = …` / `$NAME = '…'`
- Literal decoding uses the shell adapter's own tokenizer. Values containing expansions (`$VAR`, `${…}`, `$(…)`, backticks, fish `(…)`, PowerShell `$(…)`, or any non-literal expression) are listed as **dynamic — not importable** with the raw line shown. Users can copy the value manually.
- Import dialog shows: source file, line number, name, decoded value (masked if it heuristically looks secret), scope, and conflict status if the name already exists in the managed library.
- Imported variables are created with scope **only the shell they were found in** and enabled. The user can widen scope or mark secret before saving to the draft.
- Original assignments remain. If the shipped loader executes later than the original line, the managed value shadows it in new shells; the UI flags "existing assignment shadowed" with file:line. If an original assignment runs later (for example in a file loaded after the target), flag "may override managed value". A future "Take over" feature may offer reviewed line-level replacement; it is not in v1.

### 5.9 Secrets

- `secret = true` masks the value in the table and editor (reveal is explicit, per session, never persisted), masks it in diff preview (with a "Show secret values" toggle), excludes it from logs, and warns on copy.
- Files created by the app use `0600`; existing modes are preserved. If an existing startup file is world-readable, a secret in it is still world-readable — the editor shows this warning when the target's mode allows group/other reads.
- **Plaintext reality:** a generated file that a shell reads at startup necessarily contains the usable value. Environ is not a secret vault. Real credentials should stay in a dedicated secret manager, injected at runtime outside Environ's managed snippets (post-1.0 integration point).

### 5.10 Post-apply restart flow (Restart now / Restart later)

**Purpose:** after changing environment variables, the application immediately asks whether to restart the shell(s) whose environment changed, so the new environment is loaded in a fresh session without the user having to remember how.

**Changed-shell set.** After a successful apply, `changed_shells` is the set of **still-enabled** integrated shells whose generated snippet, loader targets, or effective resolved variables changed in that transaction. Disabling a shell removes it from the set (its loader/generated file is removed; there is nothing to load). Unchanged shells are not prompted.

**Prompt.** If at least one changed shell has a shell binary available on `PATH` and the "Prompt to restart after applying" setting is on, a modal **Restart shells** dialog opens immediately after the transaction commits:

- Title: "Changes applied — restart your shells?"
- Body: "New terminals will use the updated environment. Restart now opens a fresh terminal window for each selected shell. Terminals that are already open are not changed."
- One row per changed installed shell: checkbox (checked by default), shell name and binary, and the fixed command preview computed from the configured targets, e.g. `/usr/bin/bash` (interactive, `.bashrc`) or `/usr/bin/bash -l` (when a login-only target is configured), and `pwsh` for the all-hosts profile. Shells that are not installed appear as a muted note ("not installed — open a new session after installing") and cannot be selected.
- Buttons: **Restart now** (primary; disabled while a launch is in progress or nothing is selected) and **Restart later** (secondary).
- For a single changed shell the same dialog is used, with one checkbox row (or simply the question "Restart bash to apply your changes?" and the same two buttons).

**Restart now.** For each selected shell, `ShellRestarter::launch` opens a fresh terminal window running the shell's adapter-defined fresh-session argv (see §8.9). Per-shell outcomes are collected:

- Success: "Opened a new bash window." The shell's pending flag is cleared. The app never waits for the terminal or shell to exit; a background reaper thread waits on the child process to avoid zombies.
- Failure: the pending flag is kept; the dialog/Done view shows an inline error for that shell (shell binary missing, no terminal emulator, terminal exited with an error) plus the adapter's reload hint with a **Copy** button. Other selected shells still launch.
- Success means the terminal process was successfully started (and did not immediately fail with a nonzero status); the app cannot prove the user kept the window open.

**Restart later.** No terminal is launched. Pending flags are written for every changed installed shell to `pending_restarts.toml`. The Done view explains what happens next, and the workspace shows a **Restart pending** badge on each affected shell in the sidebar and a **Restart…** button in the header. Selecting a pending shell shows a dismissible banner:

> "bash has changes waiting for a restart. [Restart now] [Dismiss]"

Opening the prompt again lets the user pick shells and choose **Restart now** (same launcher) or keep waiting (close). Pending flags are cleared on a successful launch, by **Dismiss** ("I've already restarted this shell"), when the shell is disabled, or when its generated state is reset. A fresh apply to a shell stamps it pending again until a successful restart. On next app launch, pending shells show the banner and badge (no unsolicited modal popup).

**What "restart" means — non-negotiable semantics**

- It opens a **new terminal window with a fresh shell session** so the shell reads the updated startup files. It does **not** replace, signal, or inject text into an existing terminal process. Existing terminals stay open and unchanged until the user closes or reloads them.
- A new shell launched by the app inherits the app process's environment, then reads its startup files; managed variables therefore reflect the applied library. Non-managed variables inherited by the app (from the desktop session or the launcher) may differ from those in a terminal started elsewhere; docs note this.
- Command execution never goes through a shell string. The launcher builds `program + fixed args` directly from trusted, resolved executables and adapter constants; variable names and values never appear in launch arguments.
- If no terminal emulator can be launched, the prompt reports it, copies the reload hint, and keeps the shell pending. No silent failure and no fallback that executes an arbitrary `$TERMINAL` command line.

### 5.11 What Environ never does

- No `sudo`, pkexec, or writes outside the user's selected targets and app directories.
- No writes to running processes, `/proc/*/environ`, or terminal sessions.
- No killing, closing, or injecting input into existing terminal windows as part of "restart".
- No execution of user rc files during scanning, validation, or "verify" (only the generated snippet is sourced in a clean probe environment).
- No shell interpolation of user values. The only expansion in generated code references the variable itself for Prepend/Append; launch arguments never contain user values.
- No network calls, telemetry, analytics, or auto-update in v1.

---

## 6. UX and visual design

### 6.1 Principles

Follow GPUI Kit's design guidance: clarity before personality, composition before invention, semantic tokens before literals, desktop conventions before web conventions, visible state, and feedback that reflects real state.

- The primary task on every screen is obvious: choose a shell → manage variables → review and apply.
- Dangerous or surprising facts (running shells are unaffected; delete vs unset; plaintext secrets; external file changes) are shown in context, not buried in docs.
- Dense, keyboard-accessible desktop layout; monospace for identifiers, values, paths, and snippets; medium density by default.
- All colors, radii, typography, and spacing come from GPUI Kit theme tokens. No hard-coded colors in feature views.

### 6.2 Information architecture

- **Shells** (sidebar): one workspace per integrated shell, plus **Add shell** and **All variables** (optional management view, if kept, shows every definition across shells with its scope).
- **History & backups**: transactions with diffs and restore.
- **Settings**: appearance, behavior, targets overview, data locations, about.
- **Import** is an action inside each shell workspace and in the "All variables" view.
- **Onboarding** appears only when no shells are integrated.

### 6.3 Main window wireframe

Default `1180×760`, minimum `960×640`.

```text
┌──────────────────────────────────────────────────────────────────────────────┐
│  Environ                        [⟳ Restart pending · bash] [Review & apply · 3] [⋯] │
├────────────────────┬─────────────────────────────────────────────────────────┤
│  SHELLS            │  bash                      ~/.bashrc · ~/.profile  [Edit] │
│  ● bash       12 ⟳ │  Interactive terminals and login shells                 │
│    zsh         9   │  ┌─────────────────────────────────────────────────────┐ │
│    fish        8   │  │ Search variables…      [All] [This shell] [Shared]  │ │
│    + Add shell     │  │ [ + Add variable ]  [ Import… ]     Sort: Name  ▾    │ │
│                    │  ├─────────────────────────────────────────────────────┤ │
│  HISTORY & BACKUPS │  │      NAME          VALUE              OP     SCOPE  │ │
│  SETTINGS          │  │  ●   EDITOR        nvim               Set    Shared │ │
│  HELP / ABOUT      │  │  ●   FISH_GREETING hello              Set    This   │ │
│                    │  │  ●   PATH          ← ~/.local/bin…    Prepend This   │ │
│  [theme toggle]    │  │  ○   OLD_VAR       —                  Unset  Shared │ │
│                    │  └─────────────────────────────────────────────────────┘ │
│                    │  12 variables for bash · 3 unapplied changes             │
└────────────────────┴─────────────────────────────────────────────────────────┘
```

- **Sidebar:** app name, shell list with installed indicator, variable count, active state, and a small restart-pending marker (`⟳`) per shell when a **Restart later** is outstanding. Add shell, History, Settings, About, theme toggle. `Sidebar` component.
- **Header:** shell name, target file chips (click → Startup targets), one-line description of when those files load, primary **Review & apply** button with pending count, and — when the active shell has a pending restart — a **Restart pending · <shell>** button that opens the restart prompt for that shell. Overflow menu: Import, Verify generated snippet, Remove shell integration, Open config folder. The header wraps or collapses the pending button into the overflow menu at narrow widths.
- **Toolbar:** search input (`/` focuses), filter chips (All / This shell only / Shared / Secrets / Disabled / Issues), sort menu (Name, Recently changed, Operation), Add variable, Import.
- **Table:** virtualized `DataTable`/`VirtualList`: enabled switch, Name (+ optional description line), Value (monospace, truncated, masked when secret, copy affordance), Operation badge, Scope badge (Shared / This shell / Override), diagnostic icon. Row activation opens the editor; context menu offers Edit, Override in this shell, Duplicate, Copy value, Copy export snippet, Enable/Disable, Delete. Single selection for v1.0; multi-select is a stretch item.
- **Status bar:** counts, "Last applied …", generated-files path hint, background activity.
- **Editor:** right-hand `Resizable` panel when width ≥ 1100 px; modal `Sheet` below that. Width persists in settings.
- **Narrow widths:** sidebar remains 220 px; detail panel overlays content; table hides description lines and secondary columns.

### 6.4 Onboarding

Shown when no shell integration exists.

1. Headline: "Your shell environment, under control." Short paragraph explaining loader blocks and when changes take effect.
2. Detected shells as selectable rows/cards: shell name, binary status ("installed" / "not detected"), default startup file(s). `$SHELL` preselected; other installed shells pre-checked only if their default target already exists or the user selects them. Nothing is written yet.
3. Explanation callout: "Environ adds one marked block to each selected startup file. Existing lines are left alone. You can review the exact diff before anything is written."
4. Primary action: **Set up shells** → opens the workspace with no variables and no pending file changes until the first variable is added, or offers "Review setup changes" immediately so the loader insertion is previewed. **Decision:** setup creates a pending draft; nothing is written until the user clicks Review & apply.
5. Secondary action: "Add a shell later" or quit.

If the user opens the app with a shell enabled in state, onboarding is skipped.

### 6.5 Variable editor

Fields, top to bottom:

| Field | Control | Behavior |
|---|---|---|
| Name | `Input` (monospace) + catalog suggestion popover | Uppercase hint; inline identifier validation; catalog suggestions show descriptions (e.g. `EDITOR`, `VISUAL`, `PAGER`, `LANG`, `XDG_DATA_HOME`, `JAVA_HOME`, `CARGO_HOME`, `GOPATH`) |
| Operation | `Select` or segmented control | Set value / Prepend to inherited value / Append to inherited value / Unset (remove inherited value). Helper text explains colon-separated list semantics for Prepend/Append |
| Value | `Input` (monospace); multi-line `Textarea` toggle; reveal toggle when secret | Hidden for Unset. Shows byte count when large. Accepts quotes, `$`, backslashes, newlines, Unicode |
| Applies to | Radio: All integrated shells / Only selected shells + checkbox chips | Default All. Disabling a specific shell shows which shells are affected |
| Description | `Input` | Optional; shown as secondary text in table and generated file comment? (Generated comment optional; keep snippets minimal and deterministic—description stays in state only) |
| Secret | `Switch` | Enables masking; shows plaintext warning |
| Enabled | `Switch` | Disabled variables stay in the library but are not generated |
| Generated snippet preview | Collapsible code block with one tab per applicable shell | Live output from real adapters, e.g. `bash: export EDITOR='nvim'` / `fish: set -gx EDITOR 'nvim'` |
| Diagnostics | Inline list | Errors block Save; warnings are amber and persist into the apply preview |

Footer: **Cancel** and **Save to draft**. Saving updates the working copy only; pending count increases; the sheet closes. A small note reads "Changes are written to disk only after Review & apply."

**Override flow:** editing a shared variable from a shell workspace edits the shared definition by default. The row menu or editor offers **Override in this shell**, which creates a shell-specific copy scoped to that shell, prefilled from the effective value. A shell-specific row shows "Overrides shared value: nvim" and offers **Remove override** (which deletes the override; the shared value becomes effective again).

**Delete flow:** `AlertDialog` with explicit consequences. If overrides exist, the dialog says they will remain as independent variables. If the effective compiled line changes, the preview reflects it.

### 6.6 Review & apply

A large `Sheet`/`Dialog` (about `920×660`, resizable) with:

- **Summary header:** "3 variables added, 1 updated → 2 shells → 5 files." Per-shell chips for the shells whose generated file changes.
- **Diagnostics:** blocking errors first (must be resolved before Apply is enabled); warnings below with locations.
- **File diffs:** grouped by file using GPUI Kit's `Diff` component in unified mode. Generated files and loader blocks are clearly labeled. Startup files show only the small loader change. Secret lines are masked unless **Reveal secret values** is toggled for this view.
- **Footer:** Cancel; **Apply changes** (primary, busy state while applying). Keyboard: `Ctrl+Enter` applies when focus is not in a text field and the plan is valid.
- **After commit — restart prompt:** if at least one still-enabled shell whose files changed is installed and prompting is enabled, the dialog immediately switches to **Restart shells**:
  - Title: "Changes applied — restart your shells?"
  - Body: "New terminals will use the updated environment. Restart now opens a fresh terminal window for each selected shell. Terminals that are already open are not changed."
  - Rows: one per changed installed shell, each with a `Checkbox` (checked by default), shell name, resolved binary, and fixed command preview derived from the configured targets (e.g. `/usr/bin/bash` for interactive `.bashrc`, or `/usr/bin/bash -l` when a login-only target is configured). Uninstalled changed shells appear as muted informational rows ("not installed — open a new session after installing").
  - Buttons: **Restart later** (secondary) and **Restart now** (primary). For a single shell the layout reads as "Restart bash to apply your changes?" with the same two buttons.
  - **Restart now:** launches fresh terminal windows for the selected shells as a background task; the sheet shows per-shell progress and then results. Successful shells are removed from pending; failed shells keep pending with an inline error and a copyable reload command. A **Done** button (or automatic transition after a short summary) closes the prompt.
  - **Restart later:** writes pending flags for all changed installed shells, closes the prompt, and shows the Done view with a pending note.
  - If no changed shell is installed, or prompting is disabled in Settings, skip the prompt and go straight to Done with explanatory text.
- **Done view** (after the restart prompt is resolved or skipped): dialog shows:
  - "Applied. 5 files updated."
  - "New terminals use the updated environment. Shells that are already open are unchanged." If a restart is pending: "Restart pending for bash, fish — you can restart them now or later from the workspace."
  - Reload hint per changed shell with a **Copy** button, generated from the adapter, e.g. `source ~/.bashrc`, `source ~/.zshenv`, `source ~/.config/fish/config.fish`, `. ~/.profile`. The hint is for users who prefer reloading an existing terminal or when launching a new window fails.
  - Optional "Verify generated snippet" button (runs only the generated file in a clean probe, not the user's rc files).
  - Close.
- The workspace baseline updates only after a successful apply; receipt of the result also refreshes drift fingerprints, history, and pending-restart indicators.

**Conflict state:** if any fingerprint fails at apply time, the dialog shows which file changed on disk, with **Reload and rebuild preview** (keeps draft edits applied to the new baseline where still valid) or **Cancel**. No automatic merging or overwriting.

**Restart prompt from pending state:** after choosing **Restart later**, the user can reopen the prompt from the header **Restart pending · <shell>** button or the shell's pending banner. It lists that shell (or all pending shells when opened from a global entry point) with the same **Restart now** / **Restart later** choice; closing the dialog without acting leaves pending flags untouched. A **Dismiss** action ("I've already restarted this shell") clears the flag without launching anything.

### 6.7 History, settings, import, command palette

- **History & backups:** transaction list (time, summary, shells, file count) with **View changes** (diff against the snapshot) and **Restore…** (opens the standard preview sheet for a restore plan). Empty state explains that backups appear after the first apply.
- **Settings** (`Settings` component, grouped pages):
  - Appearance: Follow system / Light / Dark; GPUI Kit theme picker; editor panel width.
  - Behavior: Review before apply (default on); **Prompt to restart shells after applying** (default on; when off, changed shells are still marked pending and the header/banner offers Restart now); keep backups count; confirm on delete; mask secrets by default; heuristic secret detection on import.
  - Data: paths to config, generated files, backups, logs, pending restarts, with "Open folder" actions; no raw state editing UI. If `xdg-terminal-exec` or any known terminal emulator cannot be found, show the detected launcher status and a short explanation.
  - About: version, licenses/attributions, shell support matrix, link to docs.
- **Pending-restart banner:** when the active shell has a pending restart, a slim dismissible banner appears above the table: "bash has changes waiting for a restart. [Restart now] [Dismiss]" — Restart now opens the same restart prompt/launcher for that shell; Dismiss clears the pending flag. Multiple pending shells each show their own badge; the header button targets the active shell.
- **Import dialog:** per-shell tab or current shell; table of detected literals with checkboxes, source location, decoded value (masked where appropriate), conflict badges, and skipped/dynamic entries in a secondary list. "Import selected (N)" adds to draft; nothing is written until apply.
- **Verify generated snippet:** background task runs the shell binary with a clean environment, sources only the generated file, and reports the resulting variables. If the shell binary is missing, the action is disabled with a tooltip. This verifies codegen, not the full user startup sequence.
- **Command palette** (`Command` component, `Ctrl+Shift+P` or `Ctrl+K`): Add variable, Switch shell, Review & apply, Import, Open history, Toggle theme, Focus search. Stretch for v1.0; falls out naturally from actions.
- **Shortcuts** (`Kbd` in tooltips/menus; `Ctrl` on Linux):

| Shortcut | Action |
|---|---|
| `Ctrl+N` | New variable |
| `/` or `Ctrl+F` | Focus search (when not typing) |
| `Ctrl+Enter` | Review & apply |
| `Ctrl+Shift+P` | Command palette (if included) |
| `Enter` | Edit selected row |
| `Esc` | Close sheet/dialog/panel |
| `?` | Shortcut help dialog (when not typing) |

### 6.8 States and copy

Every view defines loading, empty, error, read-only/disabled, and external-change states.

Required copy (exact wording may be refined in implementation, meaning may not):

- Onboarding/About: "Environ updates shell startup files. Changes take effect in terminals and apps started after applying. Shells that are already open keep their current environment. After applying, Environ can open a fresh terminal for your changed shells."
- Editor (Unset): "New shells will not inherit this variable. This does not change any shell that is already running."
- Delete confirmation: "Removing a managed variable stops setting it in new shells. Existing values inherited from your desktop session or parent shell may remain. Use Unset to explicitly remove the value."
- Secret warning: "Shell startup files store values as plaintext. Masking only hides the value in this app. For real credentials, use a dedicated secret manager."
- Drift banner: "<file> changed on disk since the last apply. Review changes before applying."
- Missing shell tooltip: "<shell> was not found on this computer. You can still configure it."
- Restart prompt: "Changes applied — restart your shells? New terminals will use the updated environment. Restart now opens a fresh terminal window for each selected shell. Terminals that are already open are not changed."
- Restart later: "No problem. We'll keep a reminder — use Restart pending in the header when you're ready, or open a new terminal yourself."
- Restart success: "Opened a new bash window. Existing terminals are unchanged."
- Restart failure (no terminal): "Couldn't find a terminal emulator to open a new bash session. Open a terminal manually, or copy the command below."
- Restart failure (missing shell): "bash is not installed, so a new bash session can't be opened right now."
- Pending banner: "bash has changes waiting for a restart. [Restart now] [Dismiss]"

### 6.9 GPUI Kit component mapping

| Need | GPUI Kit component(s) | Notes |
|---|---|---|
| App foundation | `gpui_kit::*`, `init(cx)`, `application()`, `open_window`, `assets::Assets` | Call `cx.set_app_identity("dev.environ.Environ", "Environ")` |
| Overlay host | GPUI Kit `Root` managed by `open_window` | Dialogs, sheets, notifications |
| Shell/sidebar | `Sidebar`, `SidebarHeader`, `SidebarGroup`, `SidebarMenu`, `SidebarMenuItem` | Active states, badges via `Tag`/`Badge` |
| Layout | `Resizable` panels, `Toolbar`, `StatusBar`, `Tabs`, `Scrollable` | Persist panel/editor widths |
| Data table | `DataTable` (virtual scrolling, sorting, cell rendering, context menu) with `VirtualList` as fallback if row needs exceed DataTable's model | Table must handle 1,000+ variables smoothly |
| Inputs | `Input` + `Entity<InputState>`, `Textarea`, `Select`, `Combobox`, `Switch`, `Checkbox`, `Radio`, `Form` fields | Retained input state lives in entities, not in `render()` |
| Editor & dialogs | `Sheet` (editor, preview, restart prompt), `Dialog`, `AlertDialog` (delete/conflict) | Root hosts them |
| Restart prompt | `Sheet`/`Dialog`, `Checkbox` rows, `Button` (Restart now / Restart later), `Alert` (inline errors), `Spinner` (launching) | Focus trapped; Esc = Restart later; no variable values shown |
| Diffs | `Diff` component | Read-only in preview; files grouped per target |
| Feedback | `Notification` + `window.push_notification`, `Alert`, `Spinner`, `Tooltip`, `Kbd`, `Empty` | Toasts for success; blocking decisions stay in dialogs |
| Theme | GPUI Kit theme system / `Theme` | Follow system, light, dark; semantic tokens |
| Palette | `Command` | Optional v1.0 stretch |
| Settings | `Settings`, `SettingPage`, `SettingGroup`, `SettingItem`, `SettingField` | Native settings layout |
| Testing | `#[gpui_kit::test]`, `TestAppContext`, `TestWindowExt`, `gpui_kit::test` observation, `driver` feature, AccessKit semantics | See §9 |

### 6.10 Accessibility and input

- Use GPUI Kit semantic controls instead of raw clickable `div`s wherever possible; stable `ElementId`s on all controls and rows for tests.
- Every icon-only button has an accessible name and tooltip; keyboard focus is visible in all themes.
- Focus order: sidebar → header → toolbar → table → editor/overlay; opening a sheet/dialog moves focus inside and `Esc` closes without losing draft. In the restart prompt, `Esc` means **Restart later** (never launches anything); initial focus is on **Restart later** for safety or on the dialog with a clearly labelled default, and checkbox rows are keyboard-operable with visible focus.
- Do not encode state by color alone: enabled switch, badges with text, diagnostics with icons and text.
- Test with AccessKit semantics in UI tests; manual keyboard-only pass and screen-reader smoke test (Orca on the target desktop, best effort) before release.
- Text inputs rely on GPUI's IME support; test at least one non-Latin layout/IME composition flow manually. Mono font must have good fallback.

### 6.11 Visual system

- **Themes:** GPUI Kit themes, follow system by default; curated light and dark choices in Settings. Status colors only for state (success, warning, error); chrome stays quiet.
- **Typography:** platform UI sans for general text; bundled monospace font (license-compatible) for identifiers, values, paths, snippets, fallback to system monospace. Table rows use medium density; code uses the mono font.
- **Icons:** GPUI Kit icon set for actions. Shell entries use consistent monogram badges (e.g. `ba`, `zs`, `fi`) plus names; no custom shell logo dependency for v1.
- **Geometry:** 8 px spacing grid, radii from theme tokens, thin dividers, elevation only for overlays. No decorative animation; rely on GPUI Kit component transitions.
- **Window chrome:** native window decorations in v1.0 for Wayland/X11 reliability; inner app header is the product header. Revisit custom `TitleBar` after Phase 0 testing.

---

## 7. Technical architecture

### 7.1 Workspace layout

```text
environ/
├── Cargo.toml                    # workspace, shared lint/profile settings
├── Cargo.lock                    # committed
├── rust-toolchain.toml           # pinned to 1.100.1 (MSRV 1.100)
├── PLAN.md                       # this document
├── README.md                     # user/developer guide (Phase 6)
├── docs/
│   ├── shell-matrix.md
│   ├── safety-model.md
│   └── adr/                      # short architecture decision records
├── assets/                       # app icon, optional bundled mono font + license
├── packaging/
│   ├── dev.environ.Environ.desktop
│   ├── dev.environ.Environ.metainfo.xml
│   ├── icons/
│   └── deb/                      # control templates / cargo-deb or nfpm config
└── crates/
    ├── environ-core/             # pure domain: model, resolution, validation, planner types, adapter trait
    │   ├── src/{lib,model,operation,scope,resolution,validation,diagnostics,plan,catalog,adapter}.rs
    │   └── tests/
    ├── environ-shells/           # adapter implementations: quoting, render, loaders, targets, scanners, probes
    │   ├── src/{lib,registry,quoting,markers,render,probe,detect}.rs
    │   ├── src/adapters/{bash,zsh,fish,posix,ksh,tcsh,pwsh,nu,elvish,xonsh}.rs
    │   ├── src/scan/{posix,fish,tcsh,pwsh,nu,elvish,xonsh}.rs
    │   ├── tests/
    │   └── fixtures/{bash,zsh,fish,posix,ksh,tcsh,pwsh,nu,elvish,xonsh}/
    ├── environ-services/         # I/O and OS integration: XDG paths, state, planning, transactions, backups, watcher, lock, restart
    │   ├── src/{lib,paths,state_store,settings_store,workspace_service,planner,transaction,backup,watcher,lock,probe_runner,restart,pending_restart_store,clock}.rs
    │   ├── src/restart/{mod,terminal_launcher,known_terminals,shell_restarter}.rs
    │   └── tests/
    └── environ-app/              # GPUI Kit binary, views, controllers, dialogs, theme, actions
        ├── src/{main,app,actions,theme,services}.rs
        ├── src/shells/{mod,onboarding_view,add_shell_dialog,targets_dialog}.rs
        ├── src/workspace/{mod,controller,workspace_view,sidebar,header_bar,status_bar}.rs
        ├── src/variables/{mod,table,editor_sheet,scope_picker,snippet_preview,delete_dialog,catalog}.rs
        ├── src/import/{mod,import_dialog,import_controller}.rs
        ├── src/apply/{mod,preview_controller,preview_sheet,next_steps}.rs
        ├── src/restart/{mod,restart_controller,restart_prompt,pending_banner}.rs
        ├── src/history/{mod,history_view,restore_preview}.rs
        ├── src/settings/{mod,settings_view}.rs
        ├── src/shared/{mod,diagnostic_list,empty_state,confirm_dialog,formatters}.rs
        └── tests/{ui_workspace,ui_editor,ui_apply,ui_import,ui_history,ui_restart}.rs
```

Dependency direction is strictly downward:

```text
environ-app ──► environ-services ──► environ-shells ──► environ-core
      │                  │                                   ▲
      └──────────────────┴───────────────────────────────────┘
```

- `environ-core`, `environ-shells`, and most of `environ-services` do **not** depend on GPUI Kit. They compile and test quickly.
- Feature code in `environ-app` is grouped by capability (`workspace`, `variables`, `apply`, `history`), following GPUI Kit's coding guide, rather than global `models/`, `views/`, `dialogs/` folders.

### 7.2 Crate responsibilities

| Crate | Owns | Must not |
|---|---|---|
| `environ-core` | Domain types (`Variable`, `Scope`, `Operation`, `ShellId`), resolution, validation/diagnostics, special-name catalog, `ShellAdapter` trait, plan/diff data types, loader marker constants | Do file I/O, know about GPUI, or hard-code shell syntax |
| `environ-shells` | One adapter per shell: target defaults and known files, quoting, snippet rendering, loader block rendering, loader marker parsing helpers, import tokenizers, probe scripts, detection helpers, **fresh-session launch argv** | Write user files or hold app state |
| `environ-services` | Path resolution, state/settings load/save, shell detection orchestration, draft/baseline service, plan building, diff summaries, transactions, backups/journal, file watcher, lock, probe execution, catalog loading, **pending-restart store, terminal launcher / shell restarter** | Render UI or expose GPUI types |
| `environ-app` | GPUI entities/views, commands/actions, keybindings, dialogs/sheets, theme, background task orchestration, toast/error presentation, **restart prompt and pending banner** | Reimplement shell syntax, terminal argv, or file safety rules |

### 7.3 Core domain sketch

```rust
// environ-core
pub trait ShellAdapter: Send + Sync {
    fn id(&self) -> ShellId;
    fn display_name(&self) -> &'static str;

    /// Known startup files for this shell, with the mode each one covers.
    fn known_targets(&self, ctx: &TargetContext) -> Vec<TargetCandidate>;

    /// Render the generated snippet for this shell.
    fn render_snippet(&self, shell: &ShellId, vars: &[ResolvedVar], version: &str)
        -> Result<String, AdapterError>;

    /// Render the loader block that sources `generated_path`.
    fn render_loader(&self, generated_path: &Path) -> Result<String, AdapterError>;

    /// Parse a startup file and return literal + dynamic variable occurrences.
    fn scan(&self, file: &ScannedFile) -> ScanResult;

    /// Validate a draft for this shell (extra warnings/errors beyond core rules).
    fn validate(&self, var: &Variable) -> Vec<Diagnostic>;

    /// Commands/scripts used to syntax-check and semantically verify generated code.
    fn check_plan(&self, generated: &GeneratedSnippet) -> CheckPlan;

    /// Fixed argv appended to the shell binary to start a fresh interactive session in a terminal
    /// that reads the configured targets (login flag only when a target requires a login session).
    /// Adapter-owned constants only; never contains user data.
    fn fresh_session_args(&self, targets: &[PathBuf]) -> Vec<OsString>;

    /// Candidate binary names for launching a fresh session, in priority order (e.g. ["bash"]).
    fn launch_binaries(&self) -> &'static [&'static str];

    /// How to reload this shell in an existing session (copy-to-clipboard hint only).
    fn reload_hint(&self, target: &Path) -> ReloadHint;
}
```

The trait is object-safe; the registry is `&[&'static dyn ShellAdapter]`. Core resolution and planner types do not mention concrete shells. `ShellId` is a small enum with `as_str()` and serde support; unknown IDs from a newer state file are rejected cleanly.

### 7.4 Shell adapter contract

Each adapter provides the pieces below and has a dedicated fixture directory. Definition of done is in §8.8.

1. **Identity and targets:** `ShellId`, display name, binaries probed, known startup files, default target selection rules, path resolution (XDG, `ZDOTDIR`, `$nu.env-path`), reload hint.
2. **Quoting:** `quote_scalar(&str)`, `quote_path(&Path)` using only that shell's rules. Never a generic shell-escape crate.
3. **Variable rendering:** `set`, `prepend`, `append`, `unset` for exact values, empty values, and unset inherited values.
4. **Loader rendering and marker parsing:** block content plus validation of existing markers; the shared marker parser lives in `environ-shells::markers`.
5. **Import scanner:** literal assignment recognition, decoding, dynamic-expression detection, file/line locations.
6. **Validation hints:** e.g. `PATH` set warning, fish path-list notes, PowerShell host-profile ordering, ksh `ENV` note.
7. **Probe definition:** clean-environment command that sources a candidate generated file and dumps the resulting environment, plus optional syntax check (`bash -n`, `fish -n`, PowerShell Parser, etc.).
8. **Fresh-session launch specification:** `fresh_session_args(targets)` returns fixed, target-aware argv for a new interactive session — login flag only when a configured target is login-only (e.g. bash `.profile`/`.bash_profile`, zsh `.zprofile`, ksh `.profile`), otherwise a normal interactive shell that reads the interactive target. Binary candidates and launch plans are verified in Phase 1 live tests (see §8.9).
9. **Tests:** golden snippets, quoting property tests, marker insertion/idempotence fixtures, scan fixtures, launch-argv tests, and live-shell semantic tests.

### 7.5 Services layer

**`WorkspaceService`** is the single façade used by the UI and end-to-end tests:

```rust
pub trait WorkspaceBackend: Send + Sync {
    fn bootstrap(&self) -> Result<Bootstrap, ServiceError>;           // state, settings, detection, drift
    fn build_plan(&self, working: &WorkingState) -> Result<ApplyPlan, ServiceError>;
    fn apply(&self, working: &WorkingState, plan_id: PlanId) -> Result<ApplyReceipt, ApplyError>;
    fn reload_after_conflict(&self, working: &WorkingState) -> Result<Reloaded, ServiceError>;
    fn scan_imports(&self, shell: &ShellId) -> Result<ImportReport, ServiceError>;
    fn verify_snippet(&self, shell: &ShellId, working: &WorkingState) -> Result<VerifyReport, ServiceError>;
    fn history(&self) -> Result<Vec<TransactionSummary>, ServiceError>;
    fn build_restore_plan(&self, txn_id: &str) -> Result<ApplyPlan, ServiceError>;
    fn pending_restarts(&self) -> Result<Vec<PendingRestart>, ServiceError>;
    fn mark_restart_later(&self, shells: &[ShellId], txn_id: &str, at: DateTime<Utc>) -> Result<(), ServiceError>;
    fn clear_pending_restart(&self, shell: &ShellId) -> Result<(), ServiceError>;
    fn watch(&self) -> Receiver<FileEvent>;                          // debounced external changes
}
```

- **`WorkingState`** = persisted shell/target config + `Vec<Variable>` + active shell. `Bootstrap` returns applied baseline, working copy, detection results, settings, drift, and pending restarts.
- **`ApplyPlan`** contains `id`, base revision/hashes, file list with `before`/`after` (raw + summary), diagnostics, summary counts, and a deterministic display diff. Keeping raw before/after bytes allows the transaction to re-verify exactly what the user saw.
- **`ApplyReceipt`** includes the new baseline, `transaction_id`, and `changed_shells: Vec<ShellId>` (the still-enabled shells whose generated snippet, targets, or resolved variables changed). The UI uses this set to open the restart prompt.
- **Background execution:** `build_plan`, shell detection, scan, verify, history, apply, and terminal launches run on background tasks via GPUI's task APIs; results return to the foreground entity. Pure validation/resolution remain synchronous and cheap.
- **Pending-restart store:** `pending_restart_store.rs` reads/writes `pending_restarts.toml` atomically (`0600`), validates shell IDs, and offers `mark_later(shells, txn, time)`, `clear(shell)`, `list()`. It is independent of the apply lock except for its own short file lock/atomic rename; it never blocks or fails apply.

**Restart services (`ShellRestarter`)**

```rust
pub struct LaunchPlan {
    pub shell: ShellId,
    pub shell_binary: PathBuf,       // resolved absolute path on PATH
    pub shell_args: Vec<OsString>,   // adapter-owned, target-aware, e.g. ["-l"] or []
    pub terminal_program: PathBuf,   // xdg-terminal-exec or a verified emulator
    pub terminal_args: Vec<OsString>,// trusted table + shell_binary + shell_args
    pub display_command: String,     // e.g. "/usr/bin/bash -l" for UI preview/logs
}

pub trait ShellRestarter: Send + Sync {
    fn launcher_status(&self) -> LauncherStatus; // detected terminal(s) for Settings/diagnostics
    fn plan_launch(&self, shell: &ShellId, targets: &[PathBuf]) -> Result<LaunchPlan, RestartError>;
    fn launch(&self, plan: &LaunchPlan) -> Result<LaunchReceipt, RestartError>;
}
```

- **`plan_launch`:** resolve the shell binary from `adapter.launch_binaries()` using an absolute lookup on `PATH` (no shell), get `fresh_session_args(targets)` for the shell's configured targets, and choose a terminal launcher.
- **Terminal launcher resolution (in order):**
  1. `xdg-terminal-exec` found on `PATH` → `xdg-terminal-exec -- <shell_binary> <shell_args…>`. This is the preferred route: it implements the freedesktop default-terminal convention and respects the user's desktop terminal choice. (Installed and available in this environment; it resolves `wildos-terminal` on Wild OS/KDE.)
  2. Verified known-emulator table if `xdg-terminal-exec` is absent or fails to resolve: `konsole`, `xterm`, `kitty`, `alacritty`, `foot`, `wezterm`, `kgx`, `ptyxis`, `gnome-terminal`, `xfce4-terminal`, `tilix`, `terminator`, `qterminal`, `lxterminal`, each paired with a fixed argument builder (e.g. `xterm -e <shell> -l`, `gnome-terminal -- <shell> -l`, `wezterm start -- <shell> -l`). Only terminals whose flags are covered by argv-builder tests are included; unknown entries are skipped, never guessed.
  3. No terminal found → `RestartError::NoTerminal`, with a copyable reload hint. The app never parses `$TERMINAL` into a command line itself; `xdg-terminal-exec`/desktop configuration owns that policy.
- **`launch`:** spawn `terminal_program` with `terminal_args` directly via `std::process::Command` (no shell string, `stdin` null, stderr piped for error reporting). If the process exits nonzero immediately (within a 300 ms liveness check), return `RestartError::TerminalFailed { program, code, stderr_excerpt }`; a still-running process (or a daemonizing terminal that exits 0) counts as launched. A background reaper thread calls `wait()` so no zombies accumulate. The app never waits for the shell or terminal to close.
- **Errors:** `ShellNotInstalled { shell }`, `NoTerminal`, `LaunchFailed { program, source }`, `TerminalFailed { … }`. User-facing messages plus the adapter's reload hint. Every launch attempt is logged with shell ID, launcher program, and outcome (no variable values).
- **Probe runner:** executes a shell binary with a controlled environment (`env_clear`, explicit `HOME`, `PATH=/usr/bin:/bin`, temp dir), with timeout (2 s) and captured stdout/stderr. Used by tests, "Verify generated snippet", and adapter self-checks. Never sources user rc files.
- **Watcher:** `notify` watches parent directories of state, generated files, backups, and all targets, debounced 250 ms. Own-write suppression is based on comparing hashes/fingerprints, not timing alone. Events are advisory; the UI re-hashes on receipt.
- **Clock / IDs:** injectable clock and transaction ID generator (UUID v7) for deterministic backup tests.

### 7.6 Application architecture (GPUI Kit)

**Startup**

```rust
fn main() {
    application().with_assets(assets::Assets).run(|cx| {
        gpui_kit::init(cx);
        cx.set_app_identity("dev.environ.Environ", "Environ");
        init_theme_and_keys(cx);
        let services = AppServices::open_standard(); // Result<AppServices, StartupError>
        open_window(WindowOptions::default(), cx, |_, cx| {
            cx.new(|cx| RootView::new(services, cx))  // installs the global on Ok; recovery view on Err
        })
        .detach_and_log_err(cx);
    });
}
```

Bootstrap failures (lock held, corrupt state) are rendered by a small startup view instead of panicking; the plan avoids `expect` in production paths.

**Entities and view ownership**

- `RootView` (`Entity<RootView>`): global layout, routing between onboarding and workspace, global app services, top-level notifications, and ownership of `WorkspaceController`, `HistoryController`, `SettingsController`, `ImportController`, `PreviewController`, and `RestartController`.
- `WorkspaceController` (`Entity<WorkspaceController>`): owns `Arc<dyn WorkspaceBackend>`, working state, applied baseline, selected shell, filter/search/sort state, selected variable, open editor state, drift/conflict state, busy flags, and input entities (`search_input`, editor fields). All mutations are methods on the controller; they validate/resolve immediately and call `cx.notify()`.
- Presentational components (`Sidebar`, `VariableTable`, `HeaderBar`, `ScopePicker`, `SnippetPreview`, `DiagnosticList`) are rebuilt each render from props and callbacks back into the controller, or are small entities when they retain state (e.g. `InputState`, table state, resize state).
- `PreviewController` owns the in-flight `ApplyPlan`, secret-reveal toggle, busy state, and apply/conflict results. It runs apply in a background task and emits an event on completion; the workspace updates only from that event.
- `RestartController` owns the changed-installed-shell list for the current apply, per-shell checkbox selection, launch-in-progress state, per-shell launch results/errors, and the pending-restart list from `pending_restart_store`. It calls `ShellRestarter` in a background task, updates pending flags on success/failure, and drives both the post-apply prompt and the header/banner "Restart pending" entry points. `RestartPrompt` and `PendingBanner` are presentational children; `ApplyReceipt.changed_shells` is the only input that opens the prompt.
- `HistoryController`, `ImportController`, `SettingsController` follow the same pattern: one retained state owner per capability, pure presentational children.
- Dialogs and sheets are opened through GPUI Kit's window APIs from the root; no feature owns a hand-rolled overlay layer.
- Actions: `actions!(environ, [NewVariable, ReviewApply, FocusSearch, SwitchShell(ShellId), ToggleSecretReveal, …])` with `cx.bind_keys` using `secondary-…` modifiers; action handlers live on the focused workspace/editor/dialog entities. Contexts guard shortcuts so typing in an `Input` never triggers `/` or `Ctrl+N` unexpectedly.

**Data flow: add a variable and apply**

```text
User clicks Add variable
  → EditorSheet (fields are InputState entities in WorkspaceController/EditorState)
  → live Name/Value/Operation/Scope changes
  → controller validates + resolves + renders SnippetPreview via adapters (main thread, cheap)
  → Save to draft: working_state.variables.push(...); pending_count updated; cx.notify()

User clicks Review & apply (3)
  → PreviewController starts background build_plan(working)
  → PreviewSheet renders summary + diagnostics + Diff sections (secrets masked)
  → Apply changes
  → background apply(working, plan_id) under lock
      ├─ Ok(receipt): baseline = receipt.baseline; history refreshed; notify workspace
      │     └─ if changed_shells ∩ installed ≠ ∅ and prompt setting on:
      │            RestartController opens RestartPrompt (checked rows for changed installed shells)
      │              ├─ Restart now  → ShellRestarter launch per selected shell (background)
      │              │                   success → clear pending; failure → keep pending + inline error + copy hint
      │              └─ Restart later → mark_restart_later(changed installed shells); close prompt
      │            → Done view (reload hints for every changed shell, pending note, Verify snippet, Close)
      └─ Err(Conflict): keep draft; show conflicting files; actions Reload or Cancel
```

**Error handling**

- `thiserror` typed errors in core/shells/services. UI boundary maps them to `UserFacingError { title, message, detail, recovery: Option<Action> }`.
- No `unwrap`/`expect` in production paths except truly unreachable invariants, documented. No panics on malformed user files.
- A panic hook writes a crash note (no variable values) to the log and leaves a marker pointing to backups.

### 7.7 Dependencies and version policy

| Dependency | Purpose |
|---|---|
| `gpui-kit = "1.1.0"` | UI framework, GPUI re-export, component library, optional `driver` feature (dev builds), `test-support` (tests) |
| `serde`, `toml`, `serde_json` | State, settings, backup manifests, static variable catalog |
| `thiserror` | Typed errors |
| `uuid` (v7) | Variable and transaction IDs |
| `sha2`, `hex` | File fingerprints |
| `similar` | Internal unified diff text (GPUI `Diff` renders the UI) |
| `etcetera` (or small custom XDG module) | XDG config/state paths; `directories` is acceptable if exact paths are controlled |
| `notify` | File watching |
| `fs2` or `fd-lock` | Single-instance/apply lock |
| `tempfile` | Test temp directories; atomic temp files are created in the destination directory explicitly |
| `tracing`, `tracing-subscriber`, `tracing-appender` | Logging and rotation |
| `futures` / channels as required by GPUI tasks | Background result delivery |
| dev: `proptest`, `pretty_assertions` | Quoting round-trip properties, readable assertions |

Policy:

- Pin `gpui-kit` and commit `Cargo.lock`. Upgrade GPUI Kit deliberately, never as a side effect of another dependency.
- GPUI Kit 1.x follows semantic versioning for its own API, but it pins upstream GPUI snapshots; read release notes before every upgrade and re-run UI tests plus the manual checklist.
- No generic shell-escaping crate. No extra async runtime. No network/HTTP dependency in v1.
- Keep `environ-core`/`environ-shells` free of GPUI dependencies so their tests stay fast.

### 7.8 Logging, privacy, and diagnostics

- Log file: `$XDG_STATE_HOME/environ/logs/environ.log`, rotating (5 files × 2 MiB). Level info by default; `RUST_LOG` override for development.
- Never log variable values, secrets, file contents, or full environment dumps. Log action names, counts, shell IDs, variable IDs (not names at info), file paths, hashes, errors, and restart attempts (shell ID, launcher program, exit status, redacted error excerpt; never variable values or user-supplied arguments).
- The app does not collect analytics or send crash reports. "Copy diagnostics" in About (if added) includes versions, shell availability, and recent log lines with paths redacted to `~`; reviewed by the user before copying.

### 7.9 Performance targets

- First UI frame under 500 ms after launch; state load is small and synchronous; shell detection/version probes run in the background.
- Smooth 60 fps scrolling with 1,000 variables in the virtualized table; filter/search updates are synchronous over in-memory rows with cached resolved data.
- Plan generation for 1,000 variables × 11 shells under 100 ms; typical apply under 150 ms of file I/O excluding backups.
- The restart prompt appears within one frame of a successful apply; planning a launch is sub-millisecond, and launching itself never blocks the UI thread (background spawn, 300 ms liveness check).
- Idle RSS target under 200 MB (measure, do not regress by > 20% without justification).

### 7.10 Extensibility hooks for post-1.0

- `ShellAdapter` registry: all eleven v1.0 shells use it; adding future shells or a custom POSIX shell requires only adapter + registry entry + fixtures. `fresh_session_args()` and `launch_binaries()` make Restart now work automatically for new adapters.
- `ShellRestarter`/`TerminalLauncher` abstraction: fakeable in tests; additional launch backends (e.g. a future in-app terminal, session-manager launch, or Windows Terminal-style host) plug in without touching UI code.
- Future `TargetBackend` abstraction (beyond shell startup files) for systemd `environment.d`, desktop session environment, and `/etc/environment`, with the same plan/preview/transaction pipeline.
- Optional `environ-cli` binary depending on `environ-core`/`environ-shells`/`environ-services` for scripted status/preview/apply/restart, useful for dotfiles automation.

---

## 8. Shell adapter specifications

### 8.1 Common rules

- Values are emitted as single literal tokens, never interpolated as code. The only expansion allowed is reading the variable's own prior value for Prepend/Append, using a guard that behaves correctly when the variable is unset or empty.
- Snippets are deterministic: sorted by variable name; fixed header with app version and shell ID; trailing newline.
- Generated code is validated two ways: a syntax check when the shell offers one, and a **live semantic probe** that sources the snippet in a clean environment and reads back the environment as seen by a child process.
- No trailing/leading separator is created when prepending/appending to an unset or empty variable. For path lists, `Prepend` places entries before existing entries in the order given; `Append` places them after.
- `Unset` removes the variable from the shell environment so children do not inherit it; it never deletes variables from state or from other shells.
- Newlines, tabs, `'`, `"`, `\`, `$`, backticks, `!`, `*`, `?`, `[`, `]`, `#`, `~`, `%`, `;`, `&`, `|`, leading `-`, spaces, and Unicode are tested for every shell. If a shell cannot represent a value safely (for example a shell-specific parser limitation), the adapter returns a blocking diagnostic rather than emitting risky code.

### 8.2 POSIX family: bash, zsh, sh/dash, ksh

**Quoting:** wrap in single quotes; replace every `'` with `'\''`. Single-quoted strings are literal in all four shells, including newlines and `$`.

**Rendering**

| Operation | Snippet |
|---|---|
| Set | `export NAME='VALUE'` |
| Prepend | `export NAME='PREFIX'${NAME:+:$NAME}` |
| Append | `export NAME="${NAME:+$NAME:}"'…quoted suffix…'` — the guard in double quotes is concatenated with a single-quoted, safely escaped suffix (`'` becomes `'\''`); no leading colon is created when `NAME` is unset/empty |
| Unset | `unset NAME` |

- Prepend with unset `NAME`: `${NAME:+:$NAME}` expands to nothing → `PREFIX`, no trailing colon. With `NAME=/usr/bin`: `PREFIX:/usr/bin`.
- Append with unset `NAME`: `${NAME:+$NAME:}` expands to nothing → `SUFFIX`. With `NAME=/usr/bin`: `/usr/bin:SUFFIX`.
- zsh and ksh use the same POSIX forms. A future zsh-specific optimization (e.g. tied `path` array) is unnecessary because `export PATH=...` updates zsh's tied `path`.
- Target files: see §4.1. Loader: POSIX `if [ -r '…' ]; then . '…'; fi` block.

**Pitfalls covered by tests**

- `zsh` `.zshenv` runs for non-interactive commands; docs/UI explain this.
- ksh interactive rc requires `ENV`; the target dialog shows this and does not silently assume `.kshrc` is loaded.
- `unset` of a readonly/special shell variable may fail at runtime; special-name validation warns/blocks.

### 8.3 fish

**Quoting:** wrap in single quotes; inside single quotes escape `\` as `\\` and `'` as `\'`. Newlines are allowed inside single-quoted fish strings (covered by tests). Use single quotes for file paths in loaders too.

**Rendering**

| Operation | Snippet |
|---|---|
| Set | `set -gx NAME 'VALUE'` |
| Prepend | `set -gx --path NAME 'ENTRY1' 'ENTRY2' $NAME` |
| Append | `set -gx --path NAME $NAME 'ENTRY1' 'ENTRY2'` |
| Unset | `set -e NAME` |

- `-g` writes a global variable for this session (persisted through the startup file, not universal variables); `-x` exports it.
- `--path` marks the variable as colon-delimited: fish splits it into a list internally, joins with `:` on export, and handles lists correctly. When `$NAME` is undefined it expands to zero arguments, so no empty entries are introduced. Values in `Prepend`/`Append` may themselves contain colons and are split into path entries by `--path` semantics (tested).
- Fish auto-treats variable names ending in `PATH` as path variables. For names such as `XDG_DATA_DIRS`, `--path` makes the same list semantics apply. For plain scalar use, users choose Set rather than Prepend/Append.
- Loader: `if test -r '…'; source '…'; end` inside markers appended to `config.fish`.
- Pitfalls covered by tests: escaped single quotes and backslashes; empty string Set (`set -gx NAME ''`); `$NAME` undefined; `fish --no-config`; universal variables can exist but global `set -gx` in `config.fish` takes precedence in the session (we never touch `fish_variables`).

### 8.4 tcsh and csh

**Quoting (as implemented and live-verified):** single-quoted literal strings; `'` → `'\''`; `!` is escaped as `\!` so history expansion never fires; embedded newlines are emitted as backslash-newline inside the quoted string (verified to round-trip for tcsh 6.24.13 and csh). NUL is rejected by `validate` and `render_snippet` on every adapter.

**Rendering**

| Operation | Snippet |
|---|---|
| Set | `setenv NAME 'VALUE'` |
| Prepend | `if ( $?NAME ) then`<br>`    if ( "$NAME" == "" ) then`<br>`        setenv NAME 'PREFIX'`<br>`    else`<br>`        setenv NAME 'PREFIX':"$NAME:q"`<br>`    endif`<br>`else`<br>`    setenv NAME 'PREFIX'`<br>`endif` |
| Append | same guards, with `"$NAME:q"':'` followed by the quoted suffix |
| Unset | `unsetenv NAME` |

- The `$?NAME` guard avoids "undefined variable" errors on unset values; the empty-string branch plus `$NAME:q` avoids stray colons and preserves spaces/newlines in inherited values. Initial plan draft used `"$NAME"`, which live tests showed fails for newline-containing inherited values.
- `PATH`/`path` tie is respected by setting `PATH`; live tests confirm `path` and child environments agree.
- Fresh-session argv is always `[]` (plain interactive tcsh/csh). `.login` targets are optional/manual and are not loaded by Restart now; docs/README state this.
- Startup targets: tcsh prefers existing `.tcshrc`, else `.cshrc`, else new `.tcshrc`; csh uses `.cshrc`. `.login` is optional/user-managed; a login-only target can be added explicitly.
- Loader block:

```tcsh
# >>> environ:managed-loader v1 >>>
if ( -r '/home/you/.config/environ/generated/tcsh.tcsh' ) then
    source '/home/you/.config/environ/generated/tcsh.tcsh'
endif
# <<< environ:managed-loader v1 <<<
```

- Pitfalls covered by tests: `!` in values, `$` in values must stay literal (single quotes), spaces, quotes, backslashes, unset PATH, comments/blank lines in `.tcshrc`.

### 8.5 PowerShell

**Quoting:** PowerShell single-quoted strings are literal; a single quote is escaped by doubling (`''`). Newlines are allowed inside single-quoted strings. Paths in loaders use the same quoting.

**Rendering**

| Operation | Snippet |
|---|---|
| Set | `$env:NAME = 'VALUE'` |
| Prepend | `if ([string]::IsNullOrEmpty($env:NAME)) { $env:NAME = 'PREFIX' } else { $env:NAME = 'PREFIX:' + $env:NAME }` |
| Append | analogous, appending `':' + 'SUFFIX'` |
| Unset | `Remove-Item Env:NAME -ErrorAction SilentlyContinue` |

- On Linux, `Env:` names are case-sensitive; core duplicate/case warnings still apply.
- Default target is `CurrentUserAllHosts` (`~/.config/powershell/profile.ps1`). The optional host profile `Microsoft.PowerShell_profile.ps1` loads after it, so a managed value can be overridden there; documented in the target dialog and import/shadow warnings.
- Loader block (uses a temporary variable that is removed; `Test-Path -LiteralPath` avoids wildcard issues):

```powershell
# >>> environ:managed-loader v1 >>>
$__environLoader = '/home/you/.config/environ/generated/pwsh.ps1'
if (Test-Path -LiteralPath $__environLoader) { . $__environLoader }
Remove-Variable -Name __environLoader -ErrorAction SilentlyContinue
# <<< environ:managed-loader v1 <<<
```

- Validation: parse generated file with `[System.Management.Automation.Language.Parser]::ParseFile(...)` via `pwsh -NoProfile -Command` when available, plus live semantic probe.
- Reload hint: `. $PROFILE.CurrentUserAllHosts` when that is the target; otherwise `. '<target>'`.

### 8.6 Nushell

- Default target: `$nu.env-path` resolved by probing installed `nu`; fallback `~/.config/nushell/env.nu`. `env.nu` is read before `config.nu`, which is the right place for environment variables.
- Quoting: adapter selects a Nu literal form (double-quoted with escapes, or raw string form) that round-trips every Unicode string including quotes, backslashes, `$`, and newlines. This is locked by property tests against the live shell.
- `$env.PATH` is a list in Nushell and is converted to a colon-delimited string for external commands. Prepend/Append operate as list operations:
  - `$env.PATH = ($env.PATH | prepend 'ENTRY')` / `| append 'ENTRY'` (handling an unset value by defaulting to an empty list).
  - For other variables, Prepend/Append treat the inherited value as colon-delimited text with a guard for missing/empty values, mirroring the other shells.
- Set: `$env.NAME = 'VALUE'` rendered as a raw string with an adaptive `#` delimiter (`r#'…'#`, `r##'…'##`, …) so quotes, `#`, backslashes, `$` and newlines round-trip. Unset: `hide-env -i NAME` (verified against Nu 0.118.0 with `/usr/bin/env -0` that children no longer inherit it).
- PATH Prepend/Append use guarded list operations that filter empty values only for the emptiness check; colon-separated input values are split into separate list elements (`[r#'/opt/x'# r#'/opt/y'#] | append $env.PATH?`), because live testing found Nu omits PATH from child environments when one list element contains a colon. Empty elements are preserved (`/a::/b` → three elements). Other variables use colon-text guards.
- Loader (verified): `source r#'<absolute generated path>'#` inside the markers in `env.nu`. Nu's `source`/`source-env` are parse-time keywords and cannot be guarded for a missing file (even inside `if`), so generated files must always exist before loaders are installed — which the transaction guarantees. Removing a generated file by hand while the loader remains produces a Nu startup error until the next apply/removal.
- Plain `nu -c` does not read `env.nu`; interactive Nu and `nu --login` do. Fresh-session args are `[]` (interactive).
- Reload hint: open a new Nu session (env.nu is evaluated at startup); no in-session reload is promised.

### 8.7 Elvish and Xonsh (v1.0)

Both are **v1.0, release-gating adapters**, using the same trait and DoD as every other shell. Initial syntax to lock against live tests (Elvish 0.21+, Xonsh 0.19+):

- **Elvish (implemented, live-verified):** `set E:NAME = '…'` with raw single-quoted literals (`''` for an embedded quote); Prepend/Append use `if (not-eq $E:NAME '')` guards with adjacent `':'`; unset `unset-env NAME`. Loader in `${XDG_CONFIG_HOME:-$HOME/.config}/elvish/rc.elv` uses `use path` and `if (path:is-regular '<path>') { eval (slurp < '<path>') }`. Scanner decodes `set E:NAME = …` and `set-env NAME …` literals; barewords/concatenations are dynamic. Fresh session: `elvish` (`-l` is a no-op).
- **Xonsh (implemented, live-verified):** `$NAME = '…'` with Python-style escaping; Prepend/Append use `__xonsh__.env.get_stringified('NAME', '')` guards; unset via `if 'NAME' in __xonsh__.env: del $NAME`. Loader: `if __import__('os').path.isfile('<path>'): source '<path>'`. Fresh session: `xonsh`. **Path-variable restriction:** Xonsh treats `*PATH`/`*DIRS`, `XONSHRC`, `XONSHRC_DIR`, `BASH_COMPLETIONS`, `XDG_DATA_DIRS` as `EnvPath` values that expand `$VAR` and segment-leading `~` on export. The adapter's `validate` therefore blocks values containing `$` or a colon segment starting with `~` for those names (`xonsh_path_expansion` diagnostic) rather than emitting non-round-tripping code. Scanner is conservative: double-quoted strings containing `$`, f-strings, bytes, triple-quoted/multiline strings, and expressions are classified dynamic.
- No shell is silently skipped: target-specific edge cases are reported as diagnostics and documented in `docs/shell-matrix.md`.

### 8.8 Adapter definition of done

An adapter is done only when all of the following hold:

- [ ] Quoting property tests pass for arbitrary UTF-8 strings without NUL (and newline explicitly covered) against the real shell binary.
- [ ] Golden tests cover Set/Prepend/Append/Unset, empty value, unset inherited variable, colon-containing value, adversarial code-injection strings.
- [ ] Live semantic test: source generated snippet in a clean environment; run `/usr/bin/env -0` as a child and compare exact expected bytes.
- [ ] Loader block insertion, update, removal, idempotence, and duplicate/malformed-marker handling pass on fixtures.
- [ ] Importer fixtures pass: literals decoded, dynamic expressions skipped, line numbers accurate, no panics on arbitrary input.
- [ ] Target defaults and reload hint verified for the pinned shell version in CI.
- [ ] `fresh_session_args(targets)` and `launch_binaries()` verified: each launch plan passes argv-builder tests and a fresh live-shell check loads the configured targets in an isolated HOME (see §8.9).
- [ ] Adapter-specific diagnostics tested.

### 8.9 Fresh-session launch commands (Restart now)

`ShellRestarter` never guesses flags and never builds a shell command string. Each adapter's `fresh_session_args(targets)` returns fixed arguments based on the configured targets; the terminal launcher appends them to the resolved shell binary. Launch plans start with the table below and are locked by Phase 1 live tests. "Interactive" means a normal shell started on a terminal (which loads its interactive startup files); "login" is used only when a configured target is login-only.

| Shell | Resolved binary candidates | Fresh-session args | Why |
|---|---|---|---|
| bash | `bash` | `[]` interactive; `["-l"]` if targets include `.profile`, `.bash_profile`, or `.bash_login` | Interactive bash loads `.bashrc`; login bash loads the first existing profile file, where a second loader may also live |
| zsh | `zsh` | `[]` interactive; `["-l"]` if targets include `.zprofile` or `.zlogin` | Interactive zsh reads `.zshenv` and `.zshrc`; login adds `.zprofile`/`.zlogin` |
| fish | `fish` | `[]` (optionally `["-l"]`; both read `config.fish`) | `config.fish` is read for interactive fish regardless of login status |
| sh / dash | `sh` / `dash` | `["-l"]` when `.profile` is the target; `[]` for interactive-only targets | Login shells and display managers read `.profile` |
| ksh (ksh93/mksh) | `ksh`, `ksh93`, `mksh` | `["-l"]` if `.profile` is targeted; else `[]` | `.profile` is login-only; `$ENV` handles interactive rc when configured (target dialog warns) |
| tcsh | `tcsh` | `[]` (plain interactive tcsh; loader is in `.tcshrc`/`.cshrc`) | Fresh interactive session reads `.tcshrc`/`.cshrc`; `.login`-only changes need a manually opened login terminal (documented; no argv0 tricks) |
| csh | `csh` | `[]` (plain interactive csh; loader is in `.cshrc`) | Same as tcsh; `.login` is optional/manual |
| pwsh | `pwsh` | `[]` (fresh interactive session loads profiles for all hosts) | `$PROFILE.CurrentUserAllHosts` loads for interactive sessions; host-specific profile still loads after it |
| nu | `nu` | `[]` (fresh interactive session; `env.nu` is always read) | `$nu.env-path` is evaluated at startup; `--login` exists but is unnecessary for the default target and is only used if tests require it for a selected target |
| elvish | `elvish` | `[]` (fresh interactive session reads `rc.elv`) | `-l` is a compatibility no-op in Elvish 0.21 |
| xonsh | `xonsh` | `[]` (fresh interactive session reads `rc.xsh`) | `-l` exists but is unnecessary for the default `rc.xsh` target |

Rules for the launch table:

- The binary is resolved to an absolute path on `PATH` before launching; if multiple candidates exist (e.g. `ksh` and `mksh` for the ksh adapter), the first match is used and the resolved path is shown in the prompt.
- `xdg-terminal-exec -- <shell_binary> <args…>` is the primary launch vector. The verified known-emulator table is used only when `xdg-terminal-exec` is unavailable/unusable.
- A terminal emulator is resolved once per launch and reported in Settings/diagnostics. Failure to find a terminal is a recoverable error: the prompt shows the adapter's reload hint with a **Copy** button and keeps the shell pending.
- Tests cover the argv builders, the terminal table, and a fake-spawner success/failure matrix; live checks start each shell in a clean environment and verify that the selected startup target (and therefore the generated snippet) is actually loaded when launched with `fresh_session_args(targets)`. Terminal window creation itself is verified in manual QA on KDE Wayland and X11.

---

## 9. Testing and quality strategy

### 9.1 Test pyramid

| Level | Scope | Tooling | Speed |
|---|---|---|---|
| Unit / property | Core resolution, validation, catalog, quoting, scanner tokenizers, marker parsing | `cargo test`, `proptest` | Milliseconds |
| Golden / live-shell | Generated snippets, loaders, env round-trip per shell | Fixture assertions + probe runner + shell binaries in containers | Seconds |
| Service integration | State load, planner, transaction, symlinks, backups, rollback, conflicts, watcher, restore | Temp `HOME`/XDG dirs, fault injection | Sub-second to seconds |
| GPUI UI integration | Real views, InputState, clicks/keys, dialogs, AccessKit semantics | `#[gpui_kit::test]`, `TestAppContext`, `TestWindowExt` | Seconds |
| Driver / visual smoke | Running debug app, screenshots, real window | `gpui-kit/driver` feature, manual review | Minutes/manual |
| Manual desktop QA | Wayland/X11, themes, HiDPI, IME, clipboard, packaged install | Checklist on real desktop/VM | Per release |

### 9.2 Core and property tests

- Resolution truth table across shared/specific/disabled/enabled combinations; override precedence; deterministic order.
- Validation table for names, empty values, NUL, size limits, duplicates, case collisions, special-name warnings/errors.
- Quoting properties per shell: for generated literal token `T`, live-shell probe returns the exact original string. Run the property generator against the live-shell harness, not just string comparison.
- Marker parser: idempotence, malformed markers, markers split across lines, CRLF, embedded marker text, no trailing newline, empty file, BOM file.
- Import tokenizer: never panics; fuzz-like generated lines; literal vs dynamic classification.
- Planner idempotence: `plan(state, files_after_apply)` has zero file changes.

### 9.3 Live-shell semantic harness

The heart of shell correctness. For each shell adapter, the probe runner:

1. Creates a temp work dir with the generated snippet and a tiny probe script.
2. Starts the shell binary with a clean, explicit environment (`env_clear`, fixed `HOME`, `PATH=/usr/bin:/bin`, `TERM=dumb`, locale `C.UTF-8`), avoiding the user's actual dotfiles.
3. Sources only the generated snippet, then executes `/usr/bin/env -0` as a child process.
4. Parses the NUL-separated `KEY=VALUE` output and compares expected values as exact bytes, including for inherited variables seeded before sourcing (to test Prepend/Append when set vs unset vs empty).
5. Asserts the snippet does not execute injected commands (e.g. a canary file path in the test value remains absent).

Shell-specific probe flags: bash `--noprofile --norc`, zsh `-f`, fish `--no-config`, dash/sh `-c` (with `--noprofile` where applicable), ksh/mksh `-c`, tcsh `-f -c`, csh `-f -c`, pwsh `-NoProfile -NonInteractive`, nu `--no-config-file`, elvish `-norc`, xonsh `--no-rc`. Probe scripts live with the adapter, not in tests, so "Verify generated snippet" in the app uses the same verified logic.

**Fresh-session checks:** using temp HOME/XDG directories, start each shell with the argv from `fresh_session_args(targets)` and a minimal startup target that sources the generated snippet (no real user rc), then read back the environment with `/usr/bin/env -0`. This proves Restart now's launch arguments actually load managed variables for that shell. Terminal window creation is tested separately with a fake spawner and in manual QA.

**CI shell matrix:** Docker containers across Debian 13, Ubuntu 24.04, Fedora latest, and Arch latest, installing bash, zsh, fish, dash, ksh/mksh, tcsh, csh, PowerShell, Nushell, Elvish, and Xonsh from distro packages or pinned official release artifacts. Each adapter's live tests are release-gating. Locally, tests skip missing binaries with a clear message and fail in CI if a required shell is absent (`REQUIRE_SHELLS=1`).

The development machine now has all eleven v1.0 shells installed locally (see Appendix A), so every adapter can be exercised here; the Docker matrix remains the source of truth for distro/version coverage.

### 9.4 Services integration tests

- End-to-end headless flow in temp HOME/XDG: bootstrap → detect → add shared var → add override → build plan → apply → run real shells and verify env → change values → apply → verify; disable shell → loaders removed, generated file deleted.
- Transaction fault injection using an injectable file-system hook: fail on Nth write/rename/fsync/state write; assert original bytes and state restored and journal marked rolled back.
- Crash recovery: leave `in_progress` journal + partial files; restart service; run recovery restore; compare hashes.
- Symlink target: apply preserves link, updates target; dangling link errors; read-only file errors before any other write.
- Conflict: external edit after plan creation and between plan and apply; no writes; reload rebuilds plan.
- Import/shadow: fixture startup files with literals + dynamic values, verify report; imported var doesn't alter originals.
- Restore: apply 3 transactions, restore transaction 1, verify files + state + live shell env; conflict when current files drifted.
- Backup pruning and permissions (0600 files, 0700 dirs) assertions.
- Restart services: fake `ShellRestarter`/process spawner returns success, nonzero immediate exit, not-installed, no-terminal, and slow-running outcomes; assert per-shell results, no command-string interpolation, fixed argv, pending flag set/cleared correctly, and background reaping.
- Pending restart store: atomic writes, corrupted file recovery (reset with warning), clearing single shell, removing file when empty, 0600 permissions, applying again re-stamps pending, disabling a shell clears its pending flag.
- Restart argv matrix: for every v1.0 adapter and target combination (interactive-only vs login-only), assert `fresh_session_args(targets)` and the terminal argv builder produce the expected fixed argv; no variable names/values can enter `LaunchPlan`.

### 9.5 GPUI UI tests

- Use GPUI Kit's documented `test-support` feature, `#[gpui_kit::test]`, `TestAppContext`, and `TestWindowExt`.
- Render the real `RootView`/`WorkspaceController` with an **in-memory fake `WorkspaceBackend`** for deterministic UI tests, plus a few tests with the real service against temp HOME.
- Flows:
  - Onboarding shell selection and first apply preview.
  - Add variable: type name/value, choose scope, see live snippet, save to draft, pending count updates.
  - Validation: invalid name blocks save, duplicate in same scope offers open-existing, PATH Set warning appears.
  - Override: create/remove override from shell workspace; badges update.
  - Search/filter/sort/keyboard navigation.
  - Review sheet renders diffs and masked secrets; reveal toggle; apply success with no installed changed shell goes to Done + reload hint; apply conflict shows conflict actions.
  - **Restart prompt:** apply with changed installed shells opens the prompt with checked rows; **Restart later** writes pending flags, shows pending badge/banner, and does not call the launcher; reopening from header/banner and choosing **Restart now** calls the fake launcher with the selected shells, clears those flags, and shows success; failure keeps the flag and shows inline error + Copy hint; uninstalled shells are non-selectable notes; Esc acts as Restart later; prompt is skipped when prompt setting is off or no changed shell is installed.
  - Delete confirmation, dirty-close confirmation.
  - Import dialog selection + skipped dynamic entries.
  - History restore preview.
  - AccessKit semantics: controls expose role/name/state; labels associated; sheet focus trap; keyboard-only operation for main flows, including the restart prompt checkboxes and buttons.
- `gpui_kit::driver` (debug builds, feature `driver`): launch the app with isolated `HOME`/XDG dirs, drive onboarding → add → apply → restart prompt, save screenshots for visual review. Never point the driver at the real home directory; for driver runs that exercise **Restart now**, inject a stub launcher so no real terminal windows open.

### 9.6 Manual QA checklist (per release)

- Launch on KDE Wayland and an X11 session; open/close/resize/maximize; minimum window size.
- Light/dark/system themes and at least two GPUI Kit themes; check contrast of diagnostics and badges.
- HiDPI scaling (100%, 150%, 200%) and font fallback; mono font rendering.
- Keyboard-only pass for onboarding, add, override, apply, restart prompt, import, restore; IME composition in search/name/value fields.
- Clipboard: copy value (masked secret warning), copy reload command.
- **Restart now / Restart later on real desktop:** apply a change for bash and choose Restart now → a fresh terminal window opens, `echo $EDITOR` (or the changed variable) shows the new value, existing terminals are unchanged; choose Restart later → no window opens, pending badge/banner appears, then Restart now from the banner launches it; repeat for fish, zsh, and at least one shell from each syntax family; unchecking a shell does not launch it; multiple selected shells each open a window.
- **Restart failure paths:** run with a PATH without any terminal launcher → friendly error + copyable hint, pending kept; missing shell binary → non-selectable/clear note; nonzero terminal exit → inline error.
- Error paths: corrupt state, read-only target, symlink target, external modify conflict, missing shell for Verify.
- Packaged install from `.deb` on a clean VM/container with a graphical session; uninstall leaves user files and backups intact.

### 9.7 CI pipeline and commands

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p environ-core
cargo test -p environ-shells --features live-shells     # REQUIRE_SHELLS=1 in CI
cargo test -p environ-services --test apply_e2e
cargo test -p environ-services restart
cargo test -p environ-app --features test-support --test ui_workspace
cargo test -p environ-app --features test-support --test ui_restart
cargo build -p environ-app --features driver             # driver/screenshot job (stub launcher)
cargo build --release --locked -p environ-app           # packaging job
```

- Job 1: fast checks/tests for core/shells golden tests.
- Job 2: Docker matrix for live-shell tests and fresh-session checks across all eleven v1.0 shells.
- Job 3: services integration (with fault injection), including rollback/crash recovery, pending restarts, and fake-spawner restart tests.
- Job 4: GPUI UI tests (Linux runner with the documented system libraries; software Vulkan/lavapipe if no GPU is present).
- Job 5 (tag release): build `.deb`, Fedora/AlmaLinux/openSUSE `.rpm`, Arch package, AppImage and portable tarball in distribution containers; smoke-test `environ --version`, check `ldd` for unresolved libraries, write `SHA256SUMS`, and publish all assets in one GitHub Release.

### 9.8 Release quality gates

- [ ] All eleven v1.0 adapter DoD boxes checked with live-shell CI, including fresh-session launch checks; **no shell deferred**.
- [ ] Core/services tests green, including fault injection, crash recovery, symlink, conflict, restore, pending-restart store, and restart argv/spawner matrix.
- [ ] UI integration tests for add/override/apply/conflict/import/restore **and the restart prompt (Restart now / Restart later / pending banner / failure)** green; AccessKit checks pass.
- [ ] Manual QA checklist completed on Wayland and X11 with screenshots attached to the release notes, including real Restart now launches and failure paths.
- [ ] Clean-VM package install and first-run flow work for each released family (`.deb`, `.rpm`, Arch package, AppImage); uninstall is clean.
- [ ] No `unwrap`/`expect`/`panic!` in production paths without written justification; clippy clean.
- [ ] Documentation covers shell matrix, safety model, backups/restore, restart semantics/limitations, and how to remove Environ's blocks manually.

---

## 10. Implementation roadmap

Estimates are focused engineer-days for one developer with AI assistance; add ~25% contingency. Phases 1 and 2 can overlap partially, and after the shared adapter contract plus the bash (POSIX-family) and fish reference adapters land, the remaining adapter implementations can be built in parallel by sub-agents in isolated worktrees. The vertical slice (Phase 3) should land before broad UI polish.

| Phase | Outcome | Estimate | Depends on |
|---|---|---|---|
| 0 | Technical spike, environment ready, workspace skeleton | 2–3 d | — |
| 1 | Core domain + **all 11** shell adapters with live tests | 5–7 d | 0 |
| 2 | Safe file engine (state, planner, transaction, backups, watcher) | 4–6 d | 1 |
| 3 | Vertical slice: bash end-to-end in the GPUI Kit UI, including Restart now / Restart later | 5–8 d | 2 |
| 4 | All remaining v1.0 shells, overrides, import, targets | 4–6 d | 3 |
| 5 | Restart flow hardening, history, settings, polish, accessibility | 4–6 d | 4 |
| 6 | Packaging, docs, clean-VM release validation | 3–5 d | 5 |
| **Total** | | **27–41 d** (+ 25% contingency ≈ **34–51 d**) | |

### Phase 0 — Technical spike and setup (2–3 d)

Environment preparation is **already done** (Appendix A): build prerequisites, all eleven shells, Rust tooling, GPUI Kit skills, and a compile/link smoke test of `gpui-kit = "1.1.0"` on this machine (debug build finished in about 2m44s with no missing shared libraries). Remaining Phase 0 work:

- [ ] Create the workspace with `gpui-kit = "1.1.0"`, `rust-toolchain.toml` pinned to 1.100.1, shared lint/profile settings, and commit the lockfile. For faster builds, set `rustc-wrapper = "sccache"` in `.cargo/config.toml` once verified; keep incremental builds usable.
- [ ] Build and run a minimal GPUI Kit window on this machine (KDE Wayland) and confirm rendering, text, input, clipboard, theme switching, and a basic `DataTable` + `Diff` + `Sheet` sample. The compile/link gate is already cleared; this is the first interactive window run.
- [ ] Test an X11 session or nested X server; if the default upstream backend has issues, evaluate `gpui-kit`'s `gpui-fast` feature before writing feature UI. Hardware Vulkan (Intel) and software Vulkan (`llvmpipe`/lavapipe) are both available as fallbacks.
- [ ] Verify GPUI Kit's headless test harness works (`#[gpui_kit::test]` smoke test) and that the `driver` feature starts.
- [ ] Build a throwaway adapter probe for the installed shells: emit Set + Prepend + Unset with an adversarial value, source in a clean env, read `/usr/bin/env -0`, compare bytes. Cover bash, zsh, fish, dash first, plus one quick smoke check for ksh/mksh, tcsh/csh, pwsh, nu, elvish, and xonsh using each shell's probe flags from §9.3.
- [ ] **Terminal-launcher spike:** confirm `xdg-terminal-exec -- <shell> <args…>` opens a window on this desktop (default terminal here is `wildos-terminal`), verify its argument-passing convention, and decide the initial verified known-emulator table (flags for konsole, xterm, kitty, gnome-terminal, etc.) to implement in Phase 3. Confirm the launch plans in §8.9 load a temp startup target for each shell.
- [ ] Decide component specifics from local docs/source: which table component (`DataTable` vs custom `VirtualList` rows), `Diff` input model, `Sheet`/`Dialog` APIs, `InputState` event subscriptions, `Resizable` state persistence.

Exit criteria:

- A window opens reproducibly via `cargo run -p environ-app`, and a trivial UI integration test passes.
- The probe harness proves env round-trip for the shells exercised in the spike with quotes, `$`, spaces, and newline; probe-flag quirks for every shell are written down for Phase 1.
- `xdg-terminal-exec` launches a fresh interactive shell in a real terminal window on this desktop; fallback table and argument passing are documented.
- Any GPU/platform blockers are resolved or explicitly mitigated before UI work begins.

### Phase 1 — Core domain and all shell adapters (5–7 d)

Tasks:

- [ ] Implement `environ-core`: types, resolution, validation, diagnostics, special-name catalog, marker constants, planner data types, `ShellAdapter` trait.
- [ ] Implement `environ-shells`: quoting module, marker helpers, registry, and adapters for **all eleven v1.0 shells** — bash, zsh, fish, sh/dash, ksh (ksh93/mksh), tcsh, csh, pwsh, nu, elvish, xonsh — with targets, loaders, renderers, scanners, probes, and `fresh_session_args`/`launch_binaries`.
- [ ] Land the bash (POSIX-family) and fish reference adapters first, lock the trait and fixture format, then parallelize the remaining adapters across sub-agents (tcsh/csh + ksh, pwsh + nu, elvish + xonsh, zsh + sh) with non-overlapping files.
- [ ] Add golden fixtures and property tests; add live-shell tests behind Cargo feature `live-shells`; set up Docker matrix in CI with all required shells.
- [ ] Implement probe runner (`environ-shells::probe`, reused by services) with clean env, timeout, NUL-delimited env readback, and the fresh-session check from §9.3.
- [ ] Create an internal debug test (`cargo test -p environ-shells --features live-shells -- --nocapture`) that prints generated snippets and probe results for manual inspection.

Exit criteria:

- **All eleven adapters** meet the adapter DoD (§8.8), including live-shell semantic tests and fresh-session target loading. No adapter may be deferred, hidden, or marked unsupported at release.
- `cargo test -p environ-core -p environ-shells` and the live-shell CI matrix pass for every shell.

### Phase 2 — Safe file engine (4–6 d)

Tasks:

- [ ] `paths.rs`: XDG config/state resolution, directory creation with `0700`, path display helpers.
- [ ] `state_store.rs` / `settings_store.rs`: load, validate, migrate (v1 no-op), atomic save; corrupt-state error type; fingerprint/drift computation; settings fields for restart prompting.
- [ ] `planner.rs`: combine working state + adapters + current file reads into `ApplyPlan` with raw before/after, display diffs, summary, diagnostics; loader block insertion/replacement/removal; target and shell enable/disable logic; compute `changed_shells` for `ApplyReceipt`.
- [ ] `transaction.rs`: lock, re-verify fingerprints, journal, backup manifest, atomic writes, symlink/mode/encoding handling, state-last commit, rollback, startup recovery detection.
- [ ] `backup.rs`: history listing, restore plan builder, retention pruning, permissions.
- [ ] `watcher.rs` and lock implementation.
- [ ] Service integration tests with temp HOME/XDG, fault injection, crash recovery, symlinks, conflicts, external edits, idempotence, and `changed_shells` assertions.

Exit criteria:

- Headless end-to-end: add shared var + override + PATH prepend + unset → apply → spawn all installed shells via their probe scripts → exact env verified.
- Fault-injection test proves rollback on every injection point; crash recovery restores a partial transaction.
- Restore of an earlier transaction works through a new previewed plan.
- `ApplyReceipt.changed_shells` exactly identifies shells whose generated state changed (and excludes unchanged or disabled shells) for the restart prompt.

### Phase 3 — Vertical slice UI: bash end-to-end, including restart prompt (5–8 d)

Tasks:

- [ ] App entry (`main.rs`, identity, assets, theme init, error startup view), `RootView` routing, AppServices global.
- [ ] Onboarding view and shell picker; sidebar; workspace layout (`Sidebar` + header + toolbar + table + status bar).
- [ ] Variable table with search, basic filters, row selection, context menu, enable toggle, empty states.
- [ ] Variable editor sheet with InputState fields, validation, operation/scope controls, live snippet preview, Save to draft, dirty-state guard.
- [ ] Preview controller + sheet with `Diff`, diagnostics, secret masking, Apply, and Done view with reload hint/copy.
- [ ] **Restart prompt for bash:** `ShellRestarter`, terminal launcher (`xdg-terminal-exec` + initial known-emulator table), `pending_restart_store`, `RestartController`, `RestartPrompt` sheet with **Restart now** / **Restart later**, and a minimal header pending indicator. Implement it against the `ShellRestarter` trait so tests use a fake spawner.
- [ ] Wire real `WorkspaceService` against temp HOME in a UI test; fake backend/spawner for broader UI tests.
- [ ] Shortcuts for new/search/review/apply/escape.

Exit criteria:

- Through the real UI with an isolated HOME: enable bash, add `EDITOR=nvim` and a `PATH` prepend, review diff, apply → **Restart shells?** prompt appears.
  - **Restart now:** fake-spawner UI test verifies the exact launch plan and pending cleanup; manual run opens a new terminal window whose bash sees `EDITOR=nvim` and the prefixed `PATH`; the already-open terminal is unchanged.
  - **Restart later:** no launch; pending flag persisted; header/sidebar shows restart pending; reopening and restarting clears it.
- Edit and re-apply, resolve a simulated conflict, see a backup entry; UI integration tests for the vertical slice pass headlessly.

### Phase 4 — Multi-shell, overrides, import, targets (4–6 d)

Tasks:

- [ ] Enable **all eleven shells** in the picker; `AddShellDialog`; per-shell startup target chips and **Startup targets** dialog with mode explanations and custom path input.
- [ ] Shared vs shell-specific scopes, override creation/removal, override badges, conflict validation.
- [ ] Import scanner UI and controller, literal/dynamic classification, import into draft, shadow warnings.
- [ ] Verify generated snippet action + result display; remove shell integration flow.
- [ ] Catalog autocomplete, special-var warnings, secret masking/reveal, provider-specific diagnostics.
- [ ] Filters (This shell/Shared/Secrets/Disabled/Issues), sort, duplicate/copy actions.
- [ ] Wire the restart prompt to every adapter's `fresh_session_args(targets)` so single-shell and multi-shell prompts work for all v1.0 shells.

Exit criteria:

- All eleven shells can be enabled, targeted, applied, verified, and restarted from the UI; each shell's Restart now launch plan passes argv tests and fresh-session live checks.
- Override semantics, import flow, and multi-shell restart prompts (checkbox selection per changed installed shell; uninstalled shells as non-selectable notes) are covered by UI tests + manual run on temp HOME.

### Phase 5 — Restart flow hardening, history, settings, polish, accessibility (4–6 d)

Tasks:

- [ ] **Restart flow hardening:** pending badge/banner per shell, reopen prompt from header/banner, Dismiss ("I've already restarted"), multi-shell selection/results UI, inline launch-failure errors with Copy reload hint, per-shell partial success, prompt skipped when no shell installed or setting disabled, pending store recovery on corrupt file.
- [ ] History view, transaction detail diff, restore preview sheet, backup retention setting.
- [ ] Settings view (appearance, behavior incl. "Prompt to restart shells after applying", launcher status, data paths, about/licenses).
- [ ] Command palette (if time allows) and shortcut help dialog.
- [ ] External-change banner, conflict UX refinement, crash-recovery prompt, corrupt-state recovery view.
- [ ] Empty/loading/error illustrations and microcopy pass; responsive layout; font/theme checks.
- [ ] Accessibility pass: labels, focus order, semantic tests, keyboard-only walkthrough including the restart prompt; logging/panic hook redaction.
- [ ] UI polish pass with screenshots via driver (stub launcher for Restart now); address visual issues.

Exit criteria:

- Accessibility checks pass for main flows; all states have deliberate UI, including restart failure/pending states.
- All Restart now / Restart later / Dismiss flows, multi-shell prompts, and failure paths pass UI tests and real desktop manual QA (KDE Wayland; X11 results recorded).
- History restore and conflict recovery work through the UI on temp HOME.
- Manual QA checklist draft complete on KDE Wayland; X11 results recorded.

### Phase 6 — Packaging, docs, release validation (3–5 d)

Tasks:

- [ ] Release profile, `Cargo.lock` build (`--locked`), version in window/About, licenses/attributions.
- [ ] Desktop entry, AppStream metainfo, SVG/PNG icons; `.deb`, Fedora/AlmaLinux/openSUSE `.rpm`, Arch package, AppImage and portable `.tar.gz`; derive runtime dependencies from `ldd`/`dpkg-shlibdeps`/RPM autodeps; add per-distro install and build instructions in the README. Declare `Recommends: xdg-terminal-exec` (or distro equivalent) and note that Restart now needs a terminal emulator; the app remains fully usable without either.
- [ ] README (features, screenshots, install, quick start, shell matrix with all 11 shells, safety model, backups/restore, restart semantics/limitations, uninstall), SECURITY notes, CHANGELOG.
- [ ] Clean VM/container install test with graphical session; test Restart now/Later on the packaged build; uninstall test; verify no stray files beyond documented paths.
- [ ] Release gate checklist (§9.8); tag v1.0.0; archive release artifacts and checksums.

Exit criteria:

- Release gate checklist fully checked; artifacts install and run on a clean target; final screenshots captured on Wayland and X11; all eleven shells are listed as supported and pass their live tests.

### Definition of done for a phase / release

- Code formatted, clippy clean, tests added at the appropriate level, docs updated.
- No new hard-coded theme colors; no new `unwrap` in non-test code without justification.
- User-visible behavior has loading/empty/error states and truthful copy, including restart outcomes.
- Engine behavior is covered by headless tests, not only UI tests.
- All v1.0 shell adapters remain release-gating; no shell is dropped or deferred without an explicit owner decision.

---

## 11. Release, packaging, and operations

### 11.1 Versioning

- Semantic versioning for the app (`0.x` during development, `1.0.0` at release). `schema_version` is independent and only bumped for state-breaking changes with a tested migration.
- Shell adapter support is documented in the README table and About view, including only shells that pass live-shell CI.

### 11.2 Linux artifacts

| Artifact | Contents | Notes |
|---|---|---|
| `environ_<ver>_amd64.deb` | `/usr/bin/environ`, desktop file, AppStream metainfo, SVG/PNG icons, docs/licenses | Built in Ubuntu 22.04; dependencies derived from actual binary with `dpkg-shlibdeps`; do not guess package names |
| `environ-<ver>-1.fedora.x86_64.rpm` | Same payload and docs | Built in `fedora:latest` with `rpmbuild`; auto-generated runtime dependencies |
| `environ-<ver>-1.el9.x86_64.rpm` | Same payload and docs | Built in AlmaLinux 9 for RHEL 9 / Rocky 9 / AlmaLinux 9 |
| `environ-<ver>-1.opensuse.x86_64.rpm` | Same payload and docs | Built in openSUSE Tumbleweed |
| `environ-<ver>-1-x86_64.pkg.tar.zst` | Same payload and docs | Built in Arch Linux with `makepkg` |
| `Environ-<ver>-x86_64.AppImage` | Binary, bundled non-system shared libraries, desktop file, icons, AppStream metainfo, docs/licenses | Built on AlmaLinux 9 (glibc 2.34 baseline); host must provide Wayland/X11, Vulkan driver and the display stack; `--appimage-extract-and-run` fallback when FUSE is unavailable |
| `environ-<ver>-x86_64-linux.tar.gz` | Binary + README + licenses + desktop/metainfo/icon files | For distro-agnostic installs |
| `SHA256SUMS` | Checksums for every release asset | Published with the GitHub Release |

- Runtime requirements documented: Wayland or X11 session, working Vulkan driver (or software Vulkan via lavapipe), and the shared libraries reported by `ldd`. Build machine dev packages are not runtime dependencies unless `ldd` says so.
- Every native package is built inside its own distribution container so dependency names/sonames match that distribution; dependencies are derived from the binary (`dpkg-shlibdeps` / RPM autodeps / Arch `depends`). All eleven shells remain bundled in the app logic regardless of which shells are installed on the host.
- **Restart-now runtime dependencies:** `xdg-terminal-exec` (or a supported terminal emulator from the verified table) and a terminal emulator are optional runtime dependencies. The `.deb` declares `Recommends: xdg-terminal-exec` and mentions terminal emulators; the app remains fully functional without them and shows an actionable error + copyable reload hint if none is found. PowerShell/Nushell/Elvish/Xonsh may be absent on a user's machine; the prompt marks them as not installed and does not block other shells.
- App identity: `dev.environ.Environ` (desktop file, metainfo, GPUI app identity, window class). Executable name `environ`; state/config directories use `environ`.
- Install/uninstall must never touch user dotfiles automatically. Uninstall only removes package files; Environ loader blocks remain until removed in-app or manually (document the exact markers and a one-liner removal command).
- Auto-update is not included in v1.0. Release announcements link to artifacts and checksums; package repositories (AUR, COPR, PPA) and Flatpak are post-1.0.

### 11.3 Packaging checklist

- [ ] `cargo build --release --locked -p environ-app` succeeds from a clean checkout.
- [ ] `desktop-file-validate` and `appstreamcli validate` (or equivalents) pass for desktop/metainfo files.
- [ ] Icon sizes installed per freedesktop spec; `.desktop` `Exec=environ`, `Icon=dev.environ.Environ`, `StartupWMClass` matches.
- [ ] `dpkg-deb --info/--contents` verified; `ldd` shows no unresolved libraries; runtime dependencies listed in control file.
- [ ] License texts and GPUI Kit attribution included; `Recommends: xdg-terminal-exec` present in `.deb` control.
- [ ] Clean VM/container install → launch → first-run flow → apply on temp HOME → **Restart shells? prompt (Restart now opens a fresh terminal; Restart later shows pending; no-terminal failure path)** → uninstall verified.

### 11.4 Documentation deliverables

- `README.md`: what it does, screenshots, install, quick start, supported shells (all 11), limitations ("new shells only", startup-file blind spots), backup/restore, restart now/later behavior and what "restart" means, uninstall/manual block removal.
- `docs/shell-matrix.md`: generated/updated table from adapter metadata; default targets, syntax, caveats, tested versions, fresh-session launch args.
- `docs/safety-model.md`: files touched, transaction behavior, conflict/crash recovery, secrets, pending-restart store, terminal launch safety rules.
- `CHANGELOG.md`, `SECURITY.md` (how to report vulnerabilities; no telemetry; local-only data).
- `docs/adr/`: ADRs listed in §13.

---

## 12. Risks and mitigations

| # | Risk | Likelihood / impact | Mitigation / trigger |
|---|---|---|---|
| R1 | GPUI Kit/GPUI window fails on this Wild OS / Debian trixie + KDE Wayland (GPU, Vulkan, library mismatch) | Medium / High | Phase 0 spike is a hard gate; install documented dev packages; test X11 and lavapipe; evaluate `gpui-kit`'s `gpui-fast` feature; fallback: keep engine/UI code portable and report blocker early |
| R2 | Long first compile / missing build prerequisites | Medium / Low | Prerequisites are installed now (Appendix A) and a GPUI Kit 1.1.0 compile+link smoke test passed in ~2m44s; keep core/shells crates GPUI-free for fast iteration; use `sccache`, `cargo nextest`, `bacon`; cache cargo/CI |
| R3 | Quoting bug causes command injection or wrong env values | Medium / Critical | Per-shell quoting modules (no generic escape crate), golden + adversarial values, live-shell round-trip, property tests, canary-file injection test; only self-referential expansion allowed |
| R4 | Dotfile corruption / data loss | Low / Critical | Loader-block-only edits, no in-place rewriting of user lines, atomic writes, symlink/mode preservation, backups + journal, conflict checks, fault-injection tests, preview diffs |
| R5 | Crash or concurrent edit between preview and apply | Low / High | Re-verify fingerprints under lock, journal + backups from before first write, startup recovery prompt, single-instance lock |
| R6 | Secret leakage via UI, logs, diffs, backups, or world-readable targets | Medium / High | Masking, no value logging, `0600` defaults, mode warnings, backups `0600`; explicit plaintext copy; no secret-vault claims |
| R7 | User believes running shells/processes or existing terminals are changed/closed | High / Medium | Repeated, contextual copy in onboarding/editor/restart prompt/Done view/docs; "Restart now opens a new terminal window; existing terminals are not changed"; no fake "apply to running shell" action; never close/kill terminals |
| R8 | Shell adapters across 11 shells/versions have unverified quoting, loader, scanner, or launch behavior | Medium / High | All eleven shells are installed locally now; adapter DoD requires golden + property + live-shell + fresh-session tests; Docker CI matrix across four distros; **no shell may be deferred** — a failing adapter blocks v1.0 release. Known local gaps: PowerShell/Nu live under `~/.local/bin`; CI installs pinned official releases system-wide for all jobs |
| R9 | Startup-file blind spots (login vs interactive, later overrides, `--norc`) confuse users | Medium / Medium | Target picker with mode explanations, import/shadow warnings, docs; loader at end of target; explicit "tested in a new terminal" guidance |
| R10 | Import false positives or unsafe decoding | Medium / Medium | Literal-only scanner per shell, show raw line, skip dynamic expressions, never modify originals, opt-in per variable, fixtures + fuzz-like tests |
| R11 | Scope creep (systemd, desktop env, secrets, sync) delays v1.0 | High / Medium | Non-goals enforced; extension points documented; post-1.0 roadmap; phase exit criteria |
| R12 | GPUI Kit API drift or component gaps (e.g. DataTable row needs, Diff API) | Medium / Medium | Pin 1.1.0 + lockfile; Phase 0 component spike; wrap kit components in feature-level widgets; check local crate source/docs before coding; upstream backend switch kept as an option |
| R13 | Backup/state split-brain after manual edits or restore | Low / High | State-last commit, `applied.files` fingerprints, drift detection, restore-as-new-transaction, tests; documented manual recovery if user deletes app dirs |
| R14 | Packaging misses runtime libraries (WebKit/ASound/Vulkan/X11/Wayland) | Medium / Medium | Derive deps via `ldd`/`dpkg-shlibdeps`; test on clean VM; document Wayland/X11/Vulkan requirement; trim unused GPUI Kit features if they pull heavy runtime deps |
| R15 | Performance problems with large variable sets / UI re-renders | Low / Medium | Virtualized table, cached resolved rows, off-thread plan/diff, avoid copying values into logs, 1,000-variable perf test |
| R16 | Timeline slip from overestimating AI-assisted UI work | Medium / Medium | Vertical slice by Phase 3, explicit estimate ranges (27–41 d + 25% contingency), sub-agent parallelism on independent adapter/UI/test work, stretch items (command palette, multi-select) deferred |
| R17 | Restart now fails or behaves differently across terminal emulators/desktops (missing `xdg-terminal-exec`, flag differences, daemonizing terminals, sandboxed sessions) | Medium / Medium | Prefer `xdg-terminal-exec`; verified known-emulator table with argv tests only; 300 ms nonzero-exit detection; per-shell error with copyable reload hint and pending kept; manual QA on KDE Wayland + X11 and clean VM; app remains usable without any terminal launcher |
| R18 | New terminal launched by Restart now inherits the desktop app's environment instead of the user's original terminal environment | Medium / Low | Managed variables are loaded from startup files in the fresh shell, so the applied environment is correct; docs state non-managed inherited variables may differ. Post-1.0: optional user-configurable launch environment/terminal profiles |
| R19 | Pending-restart state becomes stale (user restarts manually, flag remains) | High / Low | Pending is an advisory reminder, never a promise; banner has **Dismiss** ("I've already restarted this shell"); cleared on app-launched restart or shell disable; no automatic popup on launch |

---

## 13. Architecture decision records (summary)

Full ADRs go in `docs/adr/`; decisions are fixed for v1.0 unless evidence forces a revisit.

| ADR | Decision | Alternatives considered | Why |
|---|---|---|---|
| ADR-1 | Canonical variable library + generated per-shell snippets + loader block; imports are read-only scans/copies | Directly parse/rewrite arbitrary dotfiles in place | Safety, idempotence, uniform cross-shell precedence, easy removal, small startup-file diffs; tradeoff: existing assignments are shadowed, not edited in place |
| ADR-2 | Separate generated file sourced from one marked block in each startup file | Inline declarations inside each rc file | Startup-file diffs stay tiny and stable; generation stays in one place; uninstall is one block removal; tradeoff: one extra file that must exist (loaders guarded where possible) |
| ADR-3 | Unique shared definition per name plus per-shell overrides | Duplicate variable copies per shell only | Avoids duplication for common variables while allowing fish/zsh/PowerShell-specific values; deterministic resolution |
| ADR-4 | Four-crate workspace, GPUI confined to `environ-app` | Single binary crate with modules | Fast engine tests, clear dependency direction, headless end-to-end tests, future CLI reuse |
| ADR-5 | Default GPUI Kit backend (`gpui-pre`/upstream GPUI) | GPUI Fast from day one | Default is the best-documented path and sufficient for a small table; revisit with measurements or Phase 0 blockers |
| ADR-6 | No admin/system writes in v1.0 | Polkit helpers for `/etc/environment` | Keeps safety model simple and testable; system login env is a separate post-1.0 backend |
| ADR-7 | Transactions with preview, backups, journal, state-last commit | Best-effort sequential writes | Data-loss risk is the highest-severity risk; deterministic rollback and recovery are worth the extra code |
| ADR-8 | In-memory working draft with review before apply; `state.toml` written only at apply | Save each edit immediately then apply | One coherent commit point; avoids state/files split-brain; closing with pending changes prompts before losing draft |
| ADR-9 | Post-apply **Restart now / Restart later** prompt; Restart now opens a fresh terminal window via `xdg-terminal-exec` (or verified emulator table) with adapter-owned argv; Restart later persists pending flags and a banner/badge | Inject commands into or forcibly close existing terminals; no restart prompt at all | Existing-terminal control is fragile/invasive across Wayland/X11/terminal emulators and can lose user work; a fresh window truthfully applies startup files. Pending store keeps "later" actionable without nagging. UX accepts a new window instead of replacing an old one |
| ADR-10 | All eleven identified shells ship in v1.0 and are individually release-gated; no staged shell deferral | Ship a subset in 1.0 and defer Elvish/Xonsh | Owner requirement; adapter contract + reference adapters + parallel implementation make full coverage feasible; untested shells would undermine the "all popular shells" promise |

---

## 14. Post-1.0 roadmap

### v1.1

- A "custom POSIX shell" option with user-selected startup file, reusing the sh adapter (all eleven identified shells already ship in v1.0).
- Take-over flow for imported assignments: reviewed, line-level commenting/replacement with backups.
- Export/import of variable libraries (without secrets by default), `.env` import.
- Restart enhancements: user-selectable preferred terminal/launch profile, optional "open in a new tab/window" preference, and focus-existing-window behavior where the terminal supports it (never auto-closing old terminals).
- Multi-select bulk actions; undo/redo stack for draft edits.
- Localization infrastructure; command palette if not already shipped.

### v2 candidates

- **Login-session targets:** systemd user `environment.d/*.conf` (generate + `systemctl --user import-environment`/relogin guidance), desktop-session environment, `/etc/environment` via an explicit privileged helper.
- **Secret-manager references:** 1Password CLI, `pass`, `secret-tool`, Bitwarden, `systemd-creds`; managed snippets call the secret manager at shell start instead of storing values.
- **Profiles/snapshots:** Work/Personal variable sets applied with one switch, previewed like any transaction.
- **PATH manager:** reorder, deduplicate, and validate PATH entries across shells.
- **Startup diagnostics:** "Which file sets this variable last?" analyzer and startup timing report.
- **CLI companion:** `environ status|plan|apply|restore` for dotfiles automation.
- **Packaging:** AUR/COPR/PPA, Flatpak, aarch64 builds, optional auto-update.

---

## 15. Open items for the owner (non-blocking)

These can be answered asynchronously; defaults apply until then.

| Item | Default until changed |
|---|---|
| Final product name, binary name, app ID, icon/branding | `Environ` / `environ` / `dev.environ.Environ`; placeholder icon |
| License | **MITNC-1.0** (MIT + no Claude; `LicenseRef-MITNC-1.0`) — see `LICENSE`; repository `https://github.com/yehoshu1/environ` |
| Distribution channels and signing keys | Local `.deb` + `.tar.gz`; no repository or signing in v1.0 |
| Target distro baseline | Debian 13 / Ubuntu 24.04 / Fedora current / Arch current, x86_64; live-shell CI matrix defines actual support |
| Localization | English only in v1.0 |
| Telemetry / crash reporting | None |
| Shell coverage in v1.0 | **All eleven identified shells are required in v1.0** (bash, zsh, fish, sh/dash, ksh, tcsh, csh, pwsh, nu, elvish, xonsh); no deferral. Live-shell tests gate the release |
| Restart prompt default | Shown after every successful apply for changed installed shells; **Restart now** opens fresh terminal windows, **Restart later** stores pending flags. Both are always available from the workspace while pending |

---

## 16. Sources consulted

GPUI Kit / GPUI (accessed 2026-12-21):

- GPUI Kit documentation home, installation, getting started: <https://gpui-kit.com/docs>, <https://gpui-kit.com/docs/installation>, <https://gpui-kit.com/docs/getting-started>
- GPUI Kit component catalog: <https://gpui-kit.com/component> (DataTable, VirtualList, Resizable, Sidebar, Diff, Form, Command, Settings, Notification, Sheet, Dialog)
- GPUI Kit design guides, coding guides, window/global/keybinding docs: <https://gpui-kit.com/docs/design-guides>, <https://gpui-kit.com/docs/coding-guides>, <https://gpui-kit.com/docs/window>
- GPUI Kit testing, driver, accessibility, packaging, FAQ: <https://gpui-kit.com/docs/test>, <https://gpui-kit.com/docs/driver>, <https://gpui-kit.com/docs/accessibility>, <https://gpui-kit.com/docs/packaging>, <https://gpui-kit.com/docs/faq>
- GPUI Kit repository and releases: <https://github.com/longbridge/gpui-kit>, <https://github.com/longbridge/gpui-kit/releases> (v1.1.0 latest as of this date)
- System notification, i18n docs: <https://gpui-kit.com/docs/system-notification>, <https://gpui-kit.com/docs/i18n>

Shell documentation:

- GNU Bash startup files: <https://www.gnu.org/software/bash/manual/html_node/Bash-Startup-Files.html>
- Zsh startup/shutdown files: <https://zsh.sourceforge.io/Doc/Release/Files.html>
- Fish language and `set` documentation: <https://fishshell.com/docs/current/language.html>, <https://fishshell.com/docs/current/cmds/set.html>
- PowerShell `about_Profiles`: <https://learn.microsoft.com/en-us/powershell/module/microsoft.powershell.core/about/about_profiles>
- Nushell configuration and environment: <https://www.nushell.sh/book/configuration.html>, <https://www.nushell.sh/book/environment.html>, <https://www.nushell.sh/commands/docs/source-env.html>
- Elvish language reference: <https://elv.sh/ref/language.html>
- Xonsh environment docs: <https://xon.sh/envvars.html>
- tcsh manual (startup files, `setenv`): <https://manpages.debian.org/buster/tcsh/tcsh.1.en.html>
- ksh startup/`ENV` behavior references: <https://www.qnx.com/developers/docs/7.1/com.qnx.doc.neutrino.user_guide/topic/environment_ksh.html>

Terminal launching and tooling (accessed 2026-12-21):

- `xdg-terminal-exec` reference implementation and default-terminal execution convention: <https://github.com/Vladimir-csp/xdg-terminal-exec>, Debian package `xdg-terminal-exec` 0.12.3 (`man xdg-terminal-exec`)
- PowerShell releases (7.7.1 installed): <https://github.com/PowerShell/PowerShell/releases>
- Nushell releases (0.118.0 installed): <https://github.com/nushell/nushell/releases>
- GPUI Kit agent skills (installed): <https://github.com/longbridge/gpui-kit/tree/main/skills> (`gpui-kit`, `gpui-kit-design-guides`)
- GPUI skills (generic GPUI rules, installed): <https://github.com/AprilNEA/gpui-skills> (`gpui`)
- Rust skills (installed): <https://github.com/actionbook/rust-skills> (`rust-router`, `m01`–`m15`, `unsafe-checker`, etc.)
- Workflow skills (installed): <https://github.com/obra/superpowers> (parallel agents, TDD, debugging, code review, planning, verification, worktrees)
- OpenCode skills discovery and agent docs: <https://opencode.ai/docs/skills/>, <https://opencode.ai/docs/agents/>, <https://opencode.ai/docs/instructions/>

---

## Appendix A — Development environment provisioning (completed 2026-12-21)

All build prerequisites, test shells, and development skills were installed and verified during planning. Sudo credentials are supplied out-of-band and are not stored in this repository, logs, or skill files. No existing user dotfiles were modified and no `~/.config/environ` directory was created.

| Item | Result after provisioning |
|---|---|
| OS | Wild OS 0.1 Beta 2, Debian 13 (trixie) base, kernel 7.3.4 x86_64 |
| Desktop session | KDE, Wayland (`WAYLAND_DISPLAY=wayland-0`, `DISPLAY=:0`, `XDG_SESSION_TYPE=wayland`) |
| Rust | `rustc 1.100.1`, `cargo 1.100.1` (stable); components: clippy, rustfmt, rust-src, rust-analyzer, llvm-tools, rust-docs — meets GPUI Kit 1.1.0's Rust 1.100+ requirement |
| Shells — all installed | bash 5.2.37, zsh 5.9, fish 4.0.2, dash 0.5.12 (`/bin/sh` → dash), ksh 93u+m 1.0.10, mksh R59, tcsh 6.24.13, csh, elvish 0.21.0, xonsh 0.19.4, PowerShell 7.7.1 (`~/.local/bin/pwsh` → `~/.local/opt/powershell-7.7.1/pwsh`), Nushell 0.118.0 (`~/.local/bin/nu` → `~/.local/opt/nushell-0.118.0/nu-0.118.0-x86_64-unknown-linux-gnu/nu`) |
| Build prerequisites | gcc, g++, make, pkg-config 1.8.1, cmake 3.31.6, clang 19.1.7, libfontconfig-dev (2.15.0), libwayland-dev (wayland-client 1.23.1), libxkbcommon-x11-dev (1.7.0), libx11-xcb-dev (1.8.12), libssl-dev (3.5.10), libzstd-dev (1.5.7), libvulkan1 + libvulkan-dev (1.4.309), libwebkit2gtk-4.1-dev (2.54.5), libasound2-dev, mesa-vulkan-drivers, vulkan-tools (`vulkaninfo`) |
| Vulkan | `vulkaninfo --summary`: Intel RPL-U GPU (Mesa) and llvmpipe software device, Vulkan API 1.4.354 |
| GPUI Kit smoke build | Temp project with `gpui-kit = "=1.1.0"` (edition 2024) ran `cargo build`: **success in 2m44s**, binary linked, `ldd` reported no missing libraries. The temporary project and 4.9 GB target dir were removed. Actual window run and headless test harness remain Phase 0 tasks |
| Terminal launcher | `xdg-terminal-exec` 0.12.3-1 installed; it resolves the desktop's default terminal `wildos-terminal` (`/usr/bin/wildos-terminal`). Passing a shell command through it and the known-emulator fallback table remain Phase 0/3 verification items |
| Test/build tooling | cargo-nextest 0.9.154, cargo-binstall, bacon 3.27.0, just 1.60.0, sccache 0.10.0, cargo-audit, cargo-deny, cargo-machete, cargo-expand, cargo-fuzz, cargo-insta, cargo-llvm-cov, cargo-watch, hyperfine, samply, shellcheck 0.10.0, typos-cli 1.53.0, gh, jq, fd, ripgrep, `desktop-file-validate`, `appstreamcli`, `dpkg-shlibdeps` |
| GPUI / Rust / workflow skills | 52 skills in `~/.agents/skills` (auto-discovered by OpenCode; lock file `~/.agents/.skill-lock.json`): **38 Rust skills** from `actionbook/rust-skills` (pre-existing), **2 official GPUI Kit skills** (`gpui-kit`, `gpui-kit-design-guides`), **1 generic GPUI skill** (`gpui` from AprilNEA/gpui-skills), **11 workflow skills** from `obra/superpowers` (`dispatching-parallel-agents`, `subagent-driven-development`, `test-driven-development`, `systematic-debugging`, `verification-before-completion`, `requesting-code-review`, `receiving-code-review`, `writing-plans`, `executing-plans`, `using-git-worktrees`, `finishing-a-development-branch`) |
| Existing user dotfiles | `~/.bashrc`, `~/.profile`, `~/.zshenv`, `~/.config/fish/` — **must not be touched by development/tests**; always use temp HOME/XDG |

**Commands executed (for reproducibility; no password is embedded):**

```bash
sudo apt-get update
sudo apt-get install -y --no-install-recommends \
  pkg-config cmake clang gcc g++ make \
  libfontconfig-dev libwayland-dev libxkbcommon-x11-dev libx11-xcb-dev \
  libssl-dev libzstd-dev libvulkan1 libvulkan-dev libwebkit2gtk-4.1-dev libasound2-dev \
  vulkan-tools xdg-terminal-exec shellcheck sccache desktop-file-utils appstream dpkg-dev \
  ksh tcsh csh mksh elvish xonsh

cargo binstall typos-cli -y

# Official GPUI Kit agent skills (Longbridge)
npx -y skills add https://github.com/longbridge/gpui-kit \
  --skill gpui-kit --skill gpui-kit-design-guides -g -y
# Generic GPUI rules
npx -y skills add AprilNEA/gpui-skills --skill gpui -g -y
# Workflow / parallel-agent skills
npx -y skills add obra/superpowers -g -y \
  --skill dispatching-parallel-agents --skill subagent-driven-development \
  --skill test-driven-development --skill systematic-debugging \
  --skill verification-before-completion --skill requesting-code-review \
  --skill receiving-code-review --skill writing-plans --skill executing-plans \
  --skill using-git-worktrees --skill finishing-a-development-branch

# PowerShell 7.7.1 and Nushell 0.118.0 (official GitHub release tarballs)
# extracted under ~/.local/opt/... with symlinks ~/.local/bin/pwsh and ~/.local/bin/nu
```

Notes:

- The apt package set is the one documented by GPUI Kit 1.1.0 for Ubuntu 24.04, plus `pkg-config`, `cmake`, diagnostics, tooling, and test shells. `libwebkit2gtk-4.1-dev` and `libasound2-dev` relate to optional WebView/speech features; they are installed now because the smoke build uses the default feature set. Re-check `ldd` before packaging to avoid unnecessary runtime dependencies.
- Wild OS / Debian trixie is not an upstream-verified GPUI Kit platform (Ubuntu 24.04 is). The compile/link gate passed; the first interactive window run, Wayland/X11 behavior, and UI test harness remain Phase 0 exit criteria.
- The first GPUI build compiles a large dependency graph (~2m44s here for a clean debug build) and uses ~5 GB of `target/` space; `environ-core`, `environ-shells`, and most `environ-services` tests do not compile GPUI and stay fast. `cargo nextest`, `bacon`, and `sccache` are installed to speed the loop.
- The `skills` CLI's security panel listed a Snyk "Medium" advisory for `gpui-kit`; its `SKILL.md` and references were inspected and contain documentation/guidance only (no shell commands, network calls, or credential handling). All installed skills are copied under `~/.agents/skills`; update them with `npx skills update -g -y`.
- PowerShell and Nushell are user-level installs under `~/.local`; they are on `PATH` for this session. CI containers must install them system-wide (or on `PATH`) from pinned official release tarballs so every job sees them.

---

## Appendix B — Worked example: one shared variable and one override

Draft:

- Shared: `EDITOR` Set `"nvim"`, applies to All shells.
- Shared: `PATH` Prepend `~/.local/bin`, applies to All shells.
- Override: `EDITOR` Set `"hx"`, applies only to fish.
- Integrated shells: bash (`~/.bashrc`), fish (`~/.config/fish/config.fish`).

Resolved for bash: `EDITOR=nvim`, `PATH` prepend `/home/you/.local/bin`.
Resolved for fish: `EDITOR=hx`, `PATH` prepend `/home/you/.local/bin`.

Generated `~/.config/environ/generated/bash.sh`:

```sh
# Generated by Environ 1.0.0. Do not edit; changes are overwritten on apply.
# Shell: bash

export EDITOR='nvim'
export PATH='/home/you/.local/bin'${PATH:+:$PATH}
```

Generated `~/.config/environ/generated/fish.fish`:

```fish
# Generated by Environ 1.0.0. Do not edit; changes are overwritten on apply.
# Shell: fish

set -gx EDITOR 'hx'
set -gx --path PATH '/home/you/.local/bin' $PATH
```

Loader appended to `~/.bashrc`:

```sh
# >>> environ:managed-loader v1 >>>
if [ -r '/home/you/.config/environ/generated/bash.sh' ]; then
    . '/home/you/.config/environ/generated/bash.sh'
fi
# <<< environ:managed-loader v1 <<<
```

Loader appended to `~/.config/fish/config.fish`:

```fish
# >>> environ:managed-loader v1 >>>
if test -r '/home/you/.config/environ/generated/fish.fish'
    source '/home/you/.config/environ/generated/fish.fish'
end
# <<< environ:managed-loader v1 <<<
```

After apply, a **new** bash shell exports `EDITOR=nvim` and a prefixed `PATH`; a **new** fish shell exports `EDITOR=hx` and the same prefixed `PATH`. Existing terminals are unchanged until reloaded or restarted.

Because bash and fish are installed and both changed, the **Restart shells?** prompt appears immediately after the transaction commits, with both rows checked: `/usr/bin/bash` (interactive, reads `~/.bashrc`) and `/usr/bin/fish` (interactive, reads `config.fish`). Choosing **Restart now** opens one fresh terminal window for each selected shell and clears their pending flags; choosing **Restart later** opens nothing, writes both shells to `pending_restarts.toml`, and shows a pending badge/banner in the workspace. If the user then deletes the override, the next apply rewrites `fish.fish` with `set -gx EDITOR 'nvim'`; new fish shells see `nvim`, and because fish changed again the restart prompt reappears.

---

## Appendix C — Implementation status and verification (2026-12-23)

All phases in §10 have been implemented as the `environ` workspace (`environ-core`, `environ-shells`, `environ-services`, `environ-app`) plus packaging and docs. This appendix records the exact state, including honest deviations and remaining manual QA.

### What exists

| Area | Location | Status |
|---|---|---|
| Domain, resolution, validation, catalog | `crates/environ-core` | Implemented (12 unit tests) |
| Eleven shell adapters + live tests | `crates/environ-shells` | Implemented; 117 lib tests incl. 18 adapter live tests when `--features live-shells`; uniform cross-shell live probe in `tests/live_all_shells.rs` |
| State, planner, transaction, backups, restore, pending restarts, launcher, verify | `crates/environ-services` | Implemented (7 unit + 15 integration tests) |
| GPUI Kit UI | `crates/environ-app` | Implemented; 7 headless GPUI integration tests (`--features test-support`) |
| Packaging | `packaging/` | Desktop entry, AppStream metadata, SVG/PNG icons; `.deb`, Fedora/AlmaLinux/openSUSE `.rpm`, Arch `.pkg.tar.zst`, AppImage (linuxdeploy + appimagetool) and portable `.tar.gz` builders |
| Dependency setup | `script/install-linux-deps.sh`, `script/install-rust.sh` | Distro-aware build-dependency installer (apt, dnf/EPEL+CRB, pacman, zypper, apk) and pinned Rust 1.100.1 installer |
| Docs | `README.md`, `docs/shell-matrix.md`, `docs/safety-model.md`, `SECURITY.md`, `CHANGELOG.md`, `AGENTS.md`, this plan | Written, with per-distro install and build instructions |

### Commands verified

- `cargo fmt --all -- --check` — clean.
- `cargo clippy --workspace --all-targets -- -D warnings` — clean; also clean with `cargo clippy -p environ-app --all-targets --features test-support -- -D warnings`.
- `cargo test -p environ-core --lib` — 12 passed.
- `REQUIRE_SHELLS=1 cargo test -p environ-shells --features live-shells --lib -- --test-threads=1` — 117 passed (includes 18 per-adapter live tests).
- `REQUIRE_SHELLS=1 cargo test -p environ-shells --features live-shells --test live_all_shells` — 1 passed; all eleven shells round-trip Set (adversarial value and empty string), PATH Prepend, Append to unset, and Unset in a clean environment.
- `cargo test -p environ-services` — 7 unit + 15 engine integration tests passed, including all-eleven-shells apply + clean-shell verification, conflict, symlink preservation, write-failure rollback, restore-as-new-transaction, disabling a shell, shared `.profile` for sh+ksh, and planner idempotence.
- `cargo test -p environ-app --features test-support ui_tests` — 7 passed: apply + Restart now; Restart later + pending reopen; launch failure keeps pending; invalid name blocked; startup target toggling; import dialog literals vs dynamic; override create/delete with confirmation.
- `cargo build --release --locked -p environ-app` — succeeded (5m36s clean release build, 42 MB binary, no missing shared libraries); rebuilt for the `--version`/`--help` CLI metadata.
- `./target/release/environ --version` — `environ 0.1.0`; `--help` prints usage and license. These flags exit before opening the GUI so packaging smoke tests work headlessly.
- `./packaging/build-deb.sh` — built `dist/environ_0.1.0_amd64.deb`; `dpkg-deb --info/--contents` verified (now includes the 512×512 PNG icon as well); extracted release binary launched under an isolated HOME and stayed running for a 5-second smoke window with no errors.
- `./packaging/build-tarball.sh` — built `dist/environ-0.1.0-x86_64-linux.tar.gz`.
- **Ubuntu 22.04 container clean build:** `./script/install-linux-deps.sh && ./script/install-rust.sh && ./packaging/build-deb.sh && ./packaging/build-tarball.sh` — release build finished in 6m33s (without WebKitGTK/ALSA headers); produced `environ_0.1.0_amd64.deb` (`Depends: libc6 (>= 2.35), libgcc-s1, libxcb1, libxkbcommon-x11-0, libxkbcommon0`; max binary symbol `GLIBC_2.35`) and `environ-0.1.0-x86_64-linux.tar.gz` (644/755 entries); `environ --version` printed `environ 0.1.0`.
- **AlmaLinux 9 container clean build:** `./script/install-linux-deps.sh && ./script/install-rust.sh && ./packaging/build-rpm.sh el9 && ./packaging/build-appimage.sh` — produced `environ-0.1.0-1.el9.x86_64.rpm` (metadata, requires and payload verified with `rpm -qpi/-qpR/-qpl`) and `dist/Environ-0.1.0-x86_64.AppImage` (15 MB). The AppImage embeds the binary with max symbol `GLIBC_2.34`, bundles libxkbcommon/xcb-xkb/Xau (plus host libxcb/display stack), includes desktop file, icons, AppStream metainfo, license and docs; extracted-file permissions verified and both `--version` and `--appimage-extract-and-run --version` print `environ 0.1.0`.
- `./packaging/build-appimage.sh` (Debian 13 host smoke) — earlier run of the same script with linuxdeploy/appimagetool on the host also succeeded (15 MB AppImage, direct and `--appimage-extract-and-run` execution).
- **Arch Linux container packaging:** `./script/install-linux-deps.sh` passed; `./packaging/build-arch.sh` ran `makepkg` as an unprivileged user and produced `environ-0.1.0-1-x86_64.pkg.tar.zst` with `.PKGINFO` metadata (`license = custom:LicenseRef-MITNC-1.0`, dependencies including `libxcb`/`libxkbcommon`/`libxkbcommon-x11`), binary, desktop file, icons, docs and `/usr/share/licenses/environ/LICENSE`. Packaging test used the prebuilt host binary plus a cargo shim; the release workflow performs the native compile in the same container.
- **openSUSE Tumbleweed container packaging:** `./script/install-linux-deps.sh` passed and `./packaging/build-rpm.sh opensuse` (prebuilt host binary plus cargo shim) produced `environ-0.1.0-1.opensuse.x86_64.rpm`; `rpm -qpi/-qpl` verified metadata and payload. Fedora uses the same RPM builder and a native container compile in the release matrix.
- `shellcheck -S warning` — clean on all build/packaging scripts. `actionlint` — clean on `.github/workflows/ci.yml` and `.github/workflows/release.yml`; all workflow/issue YAML parsed with PyYAML.
- `script/install-linux-deps.sh` — exercised in containers on Ubuntu 22.04, AlmaLinux 9, openSUSE Tumbleweed, Arch Linux and Alpine Linux (bash + package set; all `rc=0`); Ubuntu 24.04 is covered by CI.
- `appstreamcli validate --no-net packaging/dev.environ.Environ.metainfo.xml` — validation successful (developer id added). `desktop-file-validate` — valid (only a multi-category hint).
- Visual check: the real debug app was driven over the GPUI Kit driver socket under an isolated HOME; Spectacle screenshots confirmed the onboarding, workspace, add-variable editor and About screens in dark and light system themes. Driver `screenshot` is not implemented by this GPUI backend on this platform, so external screenshots were used during development (not committed).

### Design deviations from early plan sections

- **Modal UI:** overlays (editor, review & apply, restart prompt, import, targets, delete confirmation, add shell) are rendered as in-window modal layers built from GPUI Kit `Button`, `Input`, `Checkbox`, and theme tokens rather than `window.open_dialog`/`open_sheet` builders. This keeps them driven directly by `EnvironApp` state and allowed full headless UI testing. Notifications still go through GPUI Kit's `Notification` API.
- **Variable table:** a virtualized `DataTable` delegate was not used; the table is a scrollable list of GPUI Kit controls with search/filter and an explicit accessible **Edit** button per row (plus row-click editing). Filtering, enabled toggles, scope badges, override action and empty states are implemented.
- **Restart prompt launch:** every changed installed shell is written to `pending_restarts.toml` immediately after a successful apply. **Restart now** launches selected shells and clears each successful flag; **Restart later** simply closes the prompt and leaves the flags pending. This is equivalent to the §5.10 user-visible semantics and makes "later" robust against closing the app. The "Restart later" toast was replaced by an inline flash so it cannot cover the header's **Restart pending** button.
- **Keyboard shortcuts / command palette actions:** the optional command palette and global shortcut layer (`actions!`, `Ctrl+N`, `Ctrl+Enter`, etc.) were not implemented; buttons are pointer-operable and inputs accept normal keyboard input. This is the main follow-up for accessibility parity.
- **Verify generated snippet:** implemented and tested in `WorkspaceService::verify_snippet` (clean-environment probe, 5 s timeout) but not yet surfaced as a button in the UI.
- **History diff viewer:** History lists completed transactions and supports **Restore…** through the normal preview; a standalone read-only diff viewer for old transactions is not included.
- **Nushell colon-PATH fix:** live testing after the first implementation found that Nu omits PATH from child environments when a list element contains `:`. The Nu adapter now splits colon-separated PATH values into separate list elements; live tests cover this.
- **tcsh/csh quoting:** live tests showed the plan's original `"$NAME"` form breaks for inherited newlines; the implementation uses guarded `$NAME:q` plus an empty-string branch, verified live.

### Remaining manual QA / release follow-ups

- Real end-to-end **Restart now** launch through `xdg-terminal-exec` was not automated on this desktop: argv plans and terminal discovery are unit-tested and the UI flow is tested with a fake launcher. `xdg-terminal-exec` resolves the desktop's default terminal (`wildos-terminal`), but a full manual run (apply → Restart now → verify new variable in the opened terminal) remains for release sign-off.
- Clean-VM/container install and uninstall were replaced by `dpkg-deb -x` extraction, AppImage extraction and release-binary launch; a real clean-VM install per package family (`.deb`, `.rpm`, Arch package, AppImage on a graphical desktop) is still recommended before publishing.
- The multi-distro release matrix (`.deb`, Fedora/AlmaLinux/openSUSE `.rpm`, Arch `.pkg.tar.zst`, AppImage, tarball) is defined in `.github/workflows/release.yml`; the first green tag run is the release gate for those container builds.
- Alpine's musl build path is experimental and is not part of the release matrix; glibc distributions and the AppImage are the supported release targets.
- Keyboard-only, IME, screen-reader (Orca), HiDPI and X11-session manual passes were not performed in this headless/remote session.
- Final packaging signing keys and any future repository hosting remain owner decisions. The license is MITNC-1.0 and the public repository is `https://github.com/yehoshu1/environ`.

