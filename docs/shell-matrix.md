# Shell support matrix (v1.0)

All eleven shell IDs ship in v1.0. Each adapter is validated by unit tests, golden rendering tests, import-scanner tests, and live-shell tests that source generated code in an isolated environment and compare `/usr/bin/env -0` bytes. `REQUIRE_SHELLS=1 cargo test -p environ-shells --features live-shells` is a release gate.

| Shell | ID | Default target(s) | Set / list / unset syntax | Fresh-session args (`Restart now`) | Probe flags |
|---|---|---|---|---|---|
| bash | `bash` | `~/.bashrc`; optional `.profile`, `.bash_profile`, `.bash_login` | `export NAME='…'`; `export NAME='prefix'${NAME:+:$NAME}`; `export NAME="${NAME:+$NAME:}"'suffix'`; `unset NAME` | `[]`; `["-l"]` if a login target is selected | `--noprofile --norc -c ". file; env -0"` |
| zsh | `zsh` | `${ZDOTDIR:-$HOME}/.zshenv`; optional `.zshrc`, `.zprofile`, `.zlogin` | same POSIX forms | `[]`; `["-l"]` if `.zprofile`/`.zlogin` is selected | `-f -c ". file; env -0"` |
| fish | `fish` | `${XDG_CONFIG_HOME}/fish/config.fish` | `set -gx NAME '…'`; `set -gx --path NAME 'entry' $NAME`; `set -gx --path NAME $NAME 'entry'`; `set -e NAME` | `[]` | `--no-config -c "source file; env -0"` |
| sh / dash | `sh` | `~/.profile`; optional `$ENV` file | POSIX forms | `["-l"]` when `.profile` is selected, else `[]` | `-c ". file; env -0"` |
| ksh (ksh93/mksh) | `ksh` | `~/.profile`; optional `~/.kshrc` (read only when `$ENV` points to it) | POSIX forms | `["-l"]` when `.profile` is selected, else `[]` | `-c ". file; env -0"` |
| tcsh | `tcsh` | `~/.tcshrc`, else existing `~/.cshrc`, else new `~/.tcshrc`; optional `.login` | `setenv NAME '…'`; guarded `if ( $?NAME )` prepend/append using `$NAME:q`; `unsetenv NAME` | `[]` | `-f -c "source file; env -0"` |
| csh | `csh` | `~/.cshrc`; optional `.login` | same as tcsh | `[]` | `-f -c "source file; env -0"` |
| PowerShell 7+ | `pwsh` | `${XDG_CONFIG_HOME}/powershell/profile.ps1` (CurrentUserAllHosts); optional `Microsoft.PowerShell_profile.ps1` | `$env:NAME = '…'`; `if ([string]::IsNullOrEmpty($env:NAME)) { … } else { … }`; `Remove-Item Env:NAME -ErrorAction SilentlyContinue` | `[]` | `-NoProfile -NonInteractive -Command ". file; & /usr/bin/env -0"` |
| Nushell | `nu` | `${XDG_CONFIG_HOME}/nushell/env.nu` (`$nu.env-path`); optional `config.nu` | `$env.NAME = …`; `PATH` list ops with empty/unset guard; colon-text guard for other variables; `hide-env -i NAME` | `[]` | `--no-config-file -c "source r#'file'#; /usr/bin/env -0"` |
| Elvish | `elvish` | `${XDG_CONFIG_HOME}/elvish/rc.elv` | `set E:NAME = '…'`; guarded prepend/append; `unset-env NAME` | `[]` | `-norc -c "eval (slurp < 'file'); /usr/bin/env -0"` |
| Xonsh | `xonsh` | `${XDG_CONFIG_HOME}/xonsh/rc.xsh` | `$NAME = '…'`; guarded prepend/append via `__xonsh__.env.get_stringified`; `del $NAME` | `[]` | `--no-rc -c "source 'file'; /usr/bin/env -0"` |

## Tested versions in the development environment

- bash 5.2.37
- zsh 5.9
- fish 4.0.2
- dash 0.5.12
- ksh 93u+m 1.0.10
- mksh R59
- tcsh 6.24.13 and csh (Debian packages)
- PowerShell 7.7.1
- Nushell 0.118.0
- Elvish 0.21.0+Debian
- Xonsh 0.19.4 locally; CI installs pinned Xonsh 0.19.3 from PyPI (the Debian `0.19.4+dfsg` package version is not a PyPI release)

The live-shell suite (`--features live-shells`) covers Set (normal, empty, quotes, `$HOME`, backticks, newlines, `!`, punctuation, Unicode), Prepend/Append on unset/empty/set variables, Unset, and loader behavior. It also checks that adversarial values (canary files) remain literal.

## Quoting summary

- **POSIX family:** single quotes; `'` → `'\''`. Values are literal; only the variable's own prior value is expanded for Prepend/Append.
- **fish:** single quotes; inside them `\` → `\\` and `'` → `\'` only.
- **tcsh/csh:** single quotes with `'` → `'\''`; `!` is escaped as `\!`; embedded newlines are represented by backslash-newline inside the quoted string (live-verified). NUL is rejected.
- **PowerShell:** single-quoted literal strings; `'` is doubled (`''`); everything else (including `$` and newlines) is literal.
- **Nushell:** raw strings with an adaptive number of `#` delimiters (`r#'…'#`, `r##'…'##`, …), so quotes, `#`, backslashes, `$` and newlines round-trip literally.
- **Elvish:** raw single-quoted strings with `''` for an embedded quote; all other characters are literal.
- **Xonsh:** Python-style single-quoted literals with escapes for quotes, backslashes, newlines and control characters.

## Per-shell notes and limitations

### POSIX family

- `export PATH='prefix'${PATH:+:$PATH}` adds no trailing colon when PATH is unset/empty. Append uses `export PATH="${PATH:+$PATH:}"'/suffix'`.
- zsh's `ZDOTDIR` is read from Environ's environment at startup and used for target suggestions. If you change `ZDOTDIR` inside a variable managed by Environ, review the target paths.
- ksh reads `~/.kshrc` only when `$ENV` points to it; the target picker warns about this. The default target is `~/.profile`.
- sh and ksh (and bash/zsh when explicitly selected) may share a startup file; Environ writes one combined POSIX loader block that sources each shell's generated snippet.
- A single loader block per file means a non-POSIX shell cannot share a target file with another shell; validation reports this before apply.

### fish

- `Prepend`/`Append` use `set -gx --path`, preserving list semantics for `PATH` and other colon-delimited path variables. `$NAME` expands to zero arguments when undefined, so no empty entries are introduced.
- `config.fish` is read for interactive and `fish -c` sessions unless `--no-config` is used.
- Universal variables (`fish_variables`) are never edited; a global `set -gx` in `config.fish` takes precedence in the session.

### tcsh / csh

- Prepend/Append use:

  ```tcsh
  if ( $?NAME ) then
      if ( "$NAME" == "" ) then
          setenv NAME 'prefix'
      else
          setenv NAME 'prefix':"$NAME:q"
      endif
  else
      setenv NAME 'prefix'
  endif
  ```

  This avoids stray colons for unset/empty inherited values and preserves newlines and spaces in inherited values (`:q` quotes the variable's words).
- `!` is escaped as `\!` so history expansion never fires; `$` inside single quotes stays literal.
- `.login` targets are optional/manual. Fresh sessions are plain interactive `tcsh`/`csh`, which read `.tcshrc`/`.cshrc` where the default loader lives. `.login` is not loaded by Restart now; use a login terminal if you chose that target.

### PowerShell

- On Linux, environment names are case-sensitive; `Env:` provider access is case-sensitive.
- Prepend/Append use `[string]::IsNullOrEmpty($env:NAME)` guards. Unset uses `Remove-Item Env:NAME -ErrorAction SilentlyContinue`.
- `profile.ps1` (CurrentUserAllHosts) is loaded for all hosts. If a host-specific profile also exists, it loads afterwards and can override managed values; the target picker and import warnings mention this.
- Probe output preserves raw NUL-delimited environment bytes from `/usr/bin/env -0` in PowerShell 7.7.1 (verified).

### Nushell

- `env.nu` is evaluated at startup; `$env.PATH` is a list. Prepend/Append for `PATH` use guarded list operations, filtering empty entries only for the emptiness check. Colon-separated input values (e.g. `/opt/x:/opt/y`) are split into separate list elements and appended/prepended as a list, because Nu omits `PATH` from child environments when a single list element contains a colon (verified; empty elements are preserved: `/a::/b` becomes three list entries). Other variables use a colon-text guard.
- `Unset` uses `hide-env -i NAME` (verified against Nu 0.118 with `/usr/bin/env -0`).
- The loader uses a parse-time `source r#'<absolute path>'#` inside the markers. Nu cannot conditionally guard a missing `source` target at parse time; generated files are always written before the loader is installed. Removing the generated file manually while the loader remains will cause Nu startup to report the missing file until the next apply or loader removal.
- Plain `nu -c` does not read `env.nu`; interactive Nu and `nu --login` do. Fresh Restart-now sessions are interactive.
- Import of `PATH=""` is treated as a dynamic/edge case; interior empty entries in non-empty paths are preserved.

### Elvish

- Set: `set E:NAME = '…'`. Prepend/Append use `if (not-eq $E:NAME '')` guards with adjacent `':'` to avoid stray separators. Unset: `unset-env NAME`.
- Loader uses `use path` and `if (path:is-regular '<path>') { eval (slurp < '<path>') }`. `path:is-regular` does not follow symlinks to the generated file; Environ creates regular files, so this is safe unless the generated file itself is replaced by a symlink.
- Scanner is line-based and skips multiline quoted values; barewords/concatenations are classified dynamic.

### Xonsh

- Set: `$NAME = '…'` with Python-style escaping. Prepend/Append read the inherited value through `__xonsh__.env.get_stringified('NAME', '')` and rebuild it with colon guards. Unset uses `if 'NAME' in __xonsh__.env: del $NAME`.
- Loader: `if __import__('os').path.isfile('<path>'): source '<path>'`.
- Xonsh treats variables matching `*PATH` / `*DIRS`, plus `XONSHRC`, `XONSHRC_DIR`, `BASH_COMPLETIONS`, `XDG_DATA_DIRS`, as `EnvPath` values that expand `$VAR` and segment-leading `~` on export. To preserve byte-exact round-trips, the adapter rejects Set/Prepend/Append values containing `$` or a colon-separated segment beginning with `~` for those path-like names (`xonsh_path_expansion` diagnostic). Regular variables have no such restriction.
- Import scanner is deliberately conservative: double-quoted strings containing `$`, f-strings, bytes literals, triple-quoted/multiline literals, and expressions are classified dynamic.

## Startup-file blind spots

The loader only runs when the shell reads the selected file. `bash --norc`, `bash --noprofile`, `zsh -f`, `fish --no-config`, `env -i`, non-interactive scripts, systemd user services, cron and some display-manager sessions may skip startup files or read different ones. Use the **Startup targets** dialog to add a loader to more than one file (for example bash `.bashrc` + `.profile`).
