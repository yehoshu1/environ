# Security policy

Environ edits shell startup files and holds environment values in local files. Security issues are taken seriously.

## Reporting a vulnerability

Report vulnerabilities privately through [GitHub Security Advisories](https://github.com/yehoshu1/environ/security/advisories/new) for this repository. Include:

- Environ version and how it was installed;
- shell(s) and version(s) involved;
- a minimal description or proof of concept (for example a value that breaks quoting or a launch scenario);
- whether any real dotfiles were affected.

Please do not open a public issue that includes real secrets or personal dotfiles. If GitHub Security Advisories are unavailable, contact the maintainer privately via GitHub ([@yehoshu1](https://github.com/yehoshu1)).

## Security properties

- No network access, telemetry, analytics, or auto-update.
- No `sudo`, polkit, or writes outside the user's own files and the selected startup targets.
- Generated snippets pass every value through per-shell quoting; live-shell tests cover injection strings such as `$(...)`, backticks, quotes, newlines, `!`, semicolons and canary payloads.
- Only marked `environ:managed-loader v1` regions are edited inside startup files; atomically written, backed up before any change, and rolled back on failure.
- Restart now launches programs directly (no shell command strings, no variable values in arguments). It never signals, closes, or types into existing terminals.
- Secrets are masked in the UI and never logged, but startup snippets are plaintext by nature; Environ is not a secret vault.

## Out of scope

- Other users or processes with read access to your `0600` generated files or startup files.
- A compromised local account, terminal emulator, or shell binary.
- Values that a user explicitly imports or writes by hand outside Environ.

See [docs/safety-model.md](docs/safety-model.md) for the full model.
