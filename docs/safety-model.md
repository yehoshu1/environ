# Environ safety model

Environ edits shell startup files, which are among the most sensitive files in a user account. This document explains exactly what it touches and how failures are handled.

## Files Environ owns

All paths respect XDG base directories (`XDG_CONFIG_HOME`, `XDG_STATE_HOME`; defaults `~/.config` and `~/.local/state`).

| Path | Content | Mode |
|---|---|---|
| `<config>/environ/state.toml` | Desired library (variables, shells, targets), revision, applied file fingerprints | `0600` |
| `<config>/environ/settings.toml` | UI/behaviour preferences; no environment values | `0600` |
| `<config>/environ/generated/<shell>.<ext>` | Generated snippet: only assignments + a two-line header | `0600` |
| Selected startup files | One marked loader block, appended at end and replaced in place | Existing mode preserved; new files `0600` |
| `<state>/environ/backups/<txn-id>/` | `manifest.json`, `journal.json`, before-state copies under `files/` | dir `0700`, files `0600` |
| `<state>/environ/pending_restarts.toml` | Shells waiting for a **Restart later** reminder | `0600` |
| `<state>/environ/app.lock` | Advisory transaction lock | `0600` |

Environ never writes `/etc`, `/proc`, systemd units, or other users' files. It never invokes `sudo` or `pkexec`.

## What is allowed inside startup files

Only this block is inserted or replaced:

```text
# >>> environ:managed-loader v1 >>>
...loader...
# <<< environ:managed-loader v1 <<<
```

- A new block is appended at the end of the file (a missing trailing newline is added first). Existing content is copied byte-for-byte.
- An existing block is replaced in place, preserving surrounding lines.
- If the file's line endings are CRLF, the block uses CRLF; generated files always use LF.
- A single marker, duplicate markers, or reversed markers are errors. Environ refuses to modify that file and reports the path; it does not guess which region to edit.
- Files that are not valid UTF-8, contain NUL, or exceed 2 MiB are refused rather than lossily converted.
- Symlinked startup files are resolved to their final target and written there; the symlink stays a symlink. Dangling symlinks are errors.
- A startup file shared by multiple POSIX-family shells (e.g. `~/.profile` for sh and ksh) receives one combined POSIX loader block with a comment per shell. Mixing incompatible shell families in one file is rejected as a validation error.

## Planning vs applying

`build_plan` is read-only. It compares the working library with the on-disk state and produces:

- generated-snippet writes/deletions,
- startup-file loader writes/removals,
- a per-file display diff,
- diagnostics (blocking errors and warnings),
- SHA-256 fingerprints of every file the plan will change and of `state.toml`,
- the exact next `state.toml` document,
- the `changed_shells` set used by the restart prompt.

Nothing is written until **Apply changes** is confirmed.

## Apply transaction

1. Acquire the advisory lock (`app.lock`). A concurrent apply fails cleanly.
2. Re-hash `state.toml` and every planned file. Any mismatch → **Conflict**; no files are written.
3. Create the transaction directory, copy before-state bytes of `state.toml` and every affected file into `files/`, write `manifest.json`, then `journal.json` with `status = "in_progress"`.
4. Write each planned non-delete file atomically: temp file in the destination directory (same permissions as the original; new files `0600`), `fsync`, `rename`, then `fsync` the directory. Planned deletions use `remove_file`.
5. Write `state.toml` atomically **last** — it is the commit point.
6. Mark the journal `complete`, prune old completed backups beyond the configured retention (10/20/50, default 20).

### Failure and rollback

If any step 3–5 fails, Environ restores every affected file from the backup (files whose current bytes already match the snapshot are left untouched so an unmodifiable file does not cause a false rollback failure), removes files that did not exist before, and leaves `state.toml` in its previous state. The journal is marked `rolled_back`. The error reports whether rollback succeeded and where the backup lives.

### Crash recovery

`journal.json` is written before the first mutation. On the next startup, any transaction still marked `in_progress` is rolled back from its manifest automatically, and a warning is shown. Rolled-back transactions do not appear in History & backups.

## Backups and restore

- History lists only completed transactions, newest first.
- **Restore…** does not copy files blindly. It reads the archived `state.toml` from the chosen backup's before-state, then builds a fresh normal plan that reconciles the current files toward that library. The diff is previewed; the restore becomes a new transaction with its own backups. Current external modifications are detected by the normal fingerprint check.
- Backups contain the same plaintext secrets as the original files. They live under the state directory with `0700`/`0600` permissions.

## Secrets

- `secret = true` masks the value in the table, editor and diff preview. **Reveal secret values** is per-preview and never persisted.
- Values are never logged. Logs and notifications contain counts, shell names, paths and error messages only.
- Generated files, backups and any new startup file are created with `0600`; existing startup-file modes are preserved. Environ warns that startup files are plaintext and is not a secret vault.

## Restart now and Restart later

After a successful apply, `changed_shells` drives the restart prompt.

- **Pending flags:** every changed *installed* shell is written to `pending_restarts.toml` immediately after commit. **Restart later** simply closes the prompt and leaves them pending. **Restart now** launches selected shells and clears each flag only after a successful launch; unchecked or failed shells stay pending.
- **Launch plan:** the adapter's `launch_binaries()` are resolved to absolute paths on `PATH`; `fresh_session_args(targets)` is fixed adapter-owned argv; the terminal is `xdg-terminal-exec -- <shell> <args…>` if available, otherwise the first matching emulator in a fixed table (`konsole`, `xterm`, `kitty`, `alacritty`, `foot`, `wezterm`, `kgx`, `ptyxis`, `gnome-terminal`, `xfce4-terminal`, `tilix`, `terminator`, `qterminal`, `lxterminal`). `$TERMINAL` is never parsed into a command line by Environ.
- **No shell strings:** `std::process::Command` receives program + argument vector directly. Variable names and values are never part of launch arguments.
- **Liveness:** the spawned terminal gets a 300 ms window. An immediate non-zero exit is reported with a stderr excerpt; a running process or clean exit is treated as launched. A background thread drains stderr and reaps the child.
- **What it does not do:** Environ never sends signals to, types into, or closes existing terminals. A fresh terminal window inherits the app's environment and then reads startup files, so managed variables are loaded; non-managed inherited variables may reflect the desktop session.
- **Dismiss:** users who already restarted a shell manually can clear the reminder with **Dismiss**. Pending state is advisory.

## Verify snippet

**Verify generated snippet** runs only the generated file inside a clean probe environment (`env_clear`, temporary HOME/XDG, `PATH=/usr/local/bin:/usr/bin:/bin`, `TERM=dumb`) with a 5-second timeout; it never sources a real user rc file. It verifies code generation, not the full startup sequence.

## Import scanning

Import reads known startup files (≤ 2 MiB, UTF-8) with a conservative per-shell tokenizer. Only literals that the shell would produce without expansion, command substitution, globbing, or tilde expansion are importable. Dynamic expressions are shown with their raw line and marked *not importable*. Imported variables are added to the in-memory draft scoped to that shell; original lines are never modified.
