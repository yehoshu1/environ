//! Validation rules shared by every shell adapter.

use std::collections::BTreeSet;

use crate::model::{Diagnostic, EnvironmentState, Operation, Scope, ShellId, Variable};

/// Linux limits one `NAME=value` environment string to 32 pages (128 KiB on 4 KiB pages).
pub const MAX_SINGLE_ENV_BYTES: usize = 131_072;
pub const LARGE_VALUE_WARN_BYTES: usize = 65_536;
pub const MAX_TOTAL_MANAGED_BYTES: usize = 131_072;

/// `^[A-Za-z_][A-Za-z0-9_]*$`
pub fn is_valid_name(name: &str) -> bool {
    let mut bytes = name.bytes();
    let Some(first) = bytes.next() else {
        return false;
    };
    if !(first.is_ascii_alphabetic() || first == b'_') {
        return false;
    }
    bytes.all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

const SHELL_MANAGED: &[&str] = &[
    "PWD",
    "OLDPWD",
    "SHLVL",
    "_",
    "UID",
    "EUID",
    "PPID",
    "SHELLOPTS",
    "BASHOPTS",
    "RANDOM",
    "SECONDS",
    "LINENO",
    "FUNCNAME",
    "PIPESTATUS",
];

const STARTUP_RESOLUTION: &[&str] = &["HOME", "ZDOTDIR", "XDG_CONFIG_HOME", "ENV", "BASH_ENV"];

/// Validate one variable against the library it belongs to.
pub fn validate_variable(var: &Variable, all: &[Variable]) -> Vec<Diagnostic> {
    let mut out = Vec::new();
    let with_var = |mut d: Diagnostic| {
        d.variable_id = Some(var.id.clone());
        d
    };

    if !is_valid_name(&var.name) {
        out.push(with_var(Diagnostic::error(
            "invalid_name",
            "Use letters, digits, and underscores, starting with a letter or underscore (for example EDITOR or XDG_DATA_HOME).",
        ).with_hint("Names may not contain spaces, dashes, or '='.")));
    }

    if var.value.contains('\0') {
        out.push(with_var(Diagnostic::error(
            "nul_in_value",
            "Environment values cannot contain a NUL character.",
        )));
    }

    match var.operation {
        Operation::Unset => {
            if !var.value.is_empty() {
                out.push(with_var(Diagnostic::error(
                    "unset_has_value",
                    "Unset removes a variable and does not take a value.",
                )));
            }
        }
        Operation::Set => {
            // Empty string is a valid, meaningful value (different from Unset).
        }
        Operation::Prepend | Operation::Append => {
            if var.value.is_empty() {
                out.push(with_var(
                    Diagnostic::error(
                        "empty_path_entries",
                        "Enter at least one path entry to add.",
                    )
                    .with_hint("Prepend and Append operate on colon-separated lists such as PATH."),
                ));
            }
        }
    }

    let bytes = var.name.len() + 1 + var.value.len() + 1;
    if bytes > MAX_SINGLE_ENV_BYTES {
        out.push(with_var(Diagnostic::error(
            "value_too_large",
            format!(
                "This variable is {} bytes; Linux allows at most {} bytes for one NAME=value entry.",
                bytes, MAX_SINGLE_ENV_BYTES
            ),
        )));
    } else if var.value.len() > LARGE_VALUE_WARN_BYTES {
        out.push(with_var(Diagnostic::warning(
            "value_large",
            "This value is very large and may exceed process environment limits when combined with others.",
        )));
    }

    // Duplicate scope rules.
    match &var.scope {
        Scope::All => {
            for other in all {
                if other.id == var.id || other.name != var.name {
                    continue;
                }
                if other.scope.is_all() {
                    out.push(with_var(Diagnostic::error(
                        "duplicate_shared",
                        format!("{} is already defined as a shared variable. Edit that definition or make this one shell-specific.", var.name),
                    )));
                    break;
                }
            }
        }
        Scope::Shells { shells } => {
            if shells.is_empty() {
                out.push(with_var(Diagnostic::error(
                    "empty_scope",
                    "Choose at least one shell, or apply the variable to all shells.",
                )));
            }
            'shell_loop: for shell in shells {
                for other in all {
                    if other.id == var.id || other.name != var.name {
                        continue;
                    }
                    if let Scope::Shells {
                        shells: other_shells,
                    } = &other.scope
                        && other_shells.contains(shell)
                    {
                        out.push(with_var(
                            Diagnostic::error(
                                "duplicate_override",
                                format!(
                                    "{} already has a shell-specific definition for {}.",
                                    var.name,
                                    shell.display_name()
                                ),
                            )
                            .with_shell(*shell),
                        ));
                        break 'shell_loop;
                    }
                }
            }
        }
    }

    // Case-collision warning on Linux shells where env names are case-sensitive but confusing.
    if is_valid_name(&var.name)
        && let Some(other) = all.iter().find(|other| {
            other.id != var.id
                && other.name != var.name
                && other.name.eq_ignore_ascii_case(&var.name)
        })
    {
        out.push(with_var(Diagnostic::warning(
            "case_collision",
            format!(
                "{} differs only by letter case from {}. Linux shells treat these as separate variables.",
                var.name, other.name
            ),
        )));
    }

    // Special-name catalog.
    if SHELL_MANAGED.contains(&var.name.as_str()) {
        out.push(with_var(
            Diagnostic::error(
                "shell_managed",
                format!(
                    "{} is managed by the shell itself; setting it is unreliable or ignored.",
                    var.name
                ),
            )
            .with_hint("Remove this variable; the shell sets it automatically."),
        ));
    }

    if STARTUP_RESOLUTION.contains(&var.name.as_str()) {
        out.push(with_var(Diagnostic::warning(
            "startup_resolution",
            format!("Changing {} changes which configuration files shells read and may affect whether Environ's loader is found.", var.name),
        ).with_hint("Test the change in a new terminal before relying on it.")));
    }

    match var.name.as_str() {
        "PATH" if var.operation == Operation::Set => {
            out.push(with_var(Diagnostic::warning(
                "path_replaced",
                "Setting PATH replaces your existing path. Use Prepend or Append unless you are sure.",
            )));
        }
        "PATH" if matches!(var.operation, Operation::Prepend | Operation::Append) => {
            let bad = var
                .value
                .split(':')
                .any(|seg| seg.is_empty() || !(seg.starts_with('/') || seg.starts_with('~')));
            if bad {
                out.push(with_var(Diagnostic::warning(
                    "path_relative_entry",
                    "This PATH change contains an empty or relative entry. Empty PATH entries mean the current directory and are a security risk.",
                )));
            }
        }
        "IFS" => {
            out.push(with_var(Diagnostic::warning(
                "ifs_changed",
                "Changing IFS can break shell scripts and startup files.",
            )));
        }
        _ => {}
    }

    out
}

/// Validate the whole working state (library + enabled shells/targets).
pub fn validate_state(state: &EnvironmentState) -> Vec<Diagnostic> {
    let mut out = Vec::new();
    for var in &state.variables {
        out.extend(validate_variable(var, &state.variables));
    }

    let mut seen_names: BTreeSet<(&str, bool)> = BTreeSet::new();
    let mut total_bytes: usize = 0;
    for var in state.variables.iter().filter(|v| v.enabled) {
        total_bytes += var.name.len() + 1 + var.value.len() + 1;
        if seen_names.insert((var.name.as_str(), var.scope.is_all()))
            && total_bytes > MAX_TOTAL_MANAGED_BYTES
        {
            out.push(Diagnostic::warning(
                "total_environment_large",
                "The managed environment is larger than 128 KiB and may hit process environment limits.",
            ));
            break;
        }
    }

    for shell in ShellId::ALL {
        let Some(cfg) = state.shells.get(&shell) else {
            continue;
        };
        if !cfg.enabled {
            continue;
        }
        if cfg.targets.is_empty() {
            out.push(
                Diagnostic::error(
                    "shell_without_targets",
                    format!(
                        "{} is enabled but has no startup file selected.",
                        shell.display_name()
                    ),
                )
                .with_shell(shell)
                .with_hint(
                    "Open Startup targets and choose at least one file, or disable this shell.",
                ),
            );
        }
        for var in &state.variables {
            if let Scope::Shells { shells } = &var.scope {
                for target_shell in shells {
                    if !state.is_enabled(*target_shell) {
                        out.push(
                            Diagnostic::warning(
                                "scope_shell_disabled",
                                format!(
                                    "{} is limited to {}, which is not currently integrated; it will have no effect until that shell is enabled.",
                                    var.name,
                                    target_shell.display_name()
                                ),
                            )
                            .with_variable(var.id.clone())
                            .with_shell(*target_shell),
                        );
                    }
                }
            }
        }
    }

    // De-duplicate warnings produced once per shell iteration above.
    out.sort_by(|a, b| {
        (
            a.severity as u8,
            &a.code,
            &a.variable_id,
            a.shell,
            &a.message,
        )
            .cmp(&(
                b.severity as u8,
                &b.code,
                &b.variable_id,
                b.shell,
                &b.message,
            ))
    });
    out.dedup_by(|a, b| {
        a.code == b.code
            && a.variable_id == b.variable_id
            && a.shell == b.shell
            && a.message == b.message
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn var(name: &str, op: Operation, value: &str) -> Variable {
        Variable::new(name, op, value)
    }

    #[test]
    fn accepts_common_variables() {
        let vars = vec![var("EDITOR", Operation::Set, "nvim")];
        assert!(validate_variable(&vars[0], &vars).is_empty());
    }

    #[test]
    fn rejects_invalid_names() {
        for name in ["", "1ABC", "FOO-BAR", "FOO BAR", "FOO=BAR", "ÉDIT"] {
            let v = var(name, Operation::Set, "x");
            let diags = validate_variable(&v, std::slice::from_ref(&v));
            assert!(diags.iter().any(|d| d.code == "invalid_name"), "{name}");
        }
        for name in ["_A", "A1", "XDG_DATA_HOME", "a_b"] {
            assert!(is_valid_name(name), "{name}");
        }
    }

    #[test]
    fn set_empty_is_valid_but_prepend_empty_is_not() {
        let set = var("FOO", Operation::Set, "");
        assert!(validate_variable(&set, std::slice::from_ref(&set)).is_empty());
        let prepend = var("PATH", Operation::Prepend, "");
        let diags = validate_variable(&prepend, std::slice::from_ref(&prepend));
        assert!(diags.iter().any(|d| d.code == "empty_path_entries"));
    }

    #[test]
    fn unset_must_not_have_value() {
        let v = var("FOO", Operation::Unset, "x");
        let diags = validate_variable(&v, std::slice::from_ref(&v));
        assert!(diags.iter().any(|d| d.code == "unset_has_value"));
    }

    #[test]
    fn duplicate_shared_and_overlap_are_errors() {
        let a = var("EDITOR", Operation::Set, "vim");
        let b = var("EDITOR", Operation::Set, "nano");
        let diags = validate_variable(&b, &[a.clone(), b.clone()]);
        assert!(diags.iter().any(|d| d.code == "duplicate_shared"));

        let mut a2 = a.clone();
        a2.scope = Scope::Shells {
            shells: BTreeSet::from([ShellId::Fish, ShellId::Zsh]),
        };
        let mut b2 = b.clone();
        b2.scope = Scope::Shells {
            shells: BTreeSet::from([ShellId::Fish]),
        };
        let diags = validate_variable(&b2, &[a2, b2.clone()]);
        assert!(
            diags
                .iter()
                .any(|d| d.code == "duplicate_override" && d.shell == Some(ShellId::Fish))
        );
    }

    #[test]
    fn shared_plus_specific_is_allowed() {
        let shared = var("EDITOR", Operation::Set, "vim");
        let mut specific = var("EDITOR", Operation::Set, "hx");
        specific.scope = Scope::Shells {
            shells: BTreeSet::from([ShellId::Fish]),
        };
        let all = vec![shared, specific.clone()];
        assert!(validate_variable(&specific, &all).is_empty());
    }

    #[test]
    fn value_size_limit() {
        let v = var("BIG", Operation::Set, &"x".repeat(MAX_SINGLE_ENV_BYTES));
        let diags = validate_variable(&v, std::slice::from_ref(&v));
        assert!(diags.iter().any(|d| d.code == "value_too_large"));
    }

    #[test]
    fn special_names() {
        let v = var("PATH", Operation::Set, "/usr/bin");
        let diags = validate_variable(&v, std::slice::from_ref(&v));
        assert!(
            diags
                .iter()
                .any(|d| d.code == "path_replaced" && d.severity == crate::Severity::Warning)
        );
        let v = var("PWD", Operation::Set, "/tmp");
        let diags = validate_variable(&v, std::slice::from_ref(&v));
        assert!(
            diags
                .iter()
                .any(|d| d.code == "shell_managed" && d.severity == crate::Severity::Error)
        );
    }

    #[test]
    fn relative_path_entries_warn() {
        let v = var("PATH", Operation::Prepend, "bin:/usr/bin");
        let diags = validate_variable(&v, std::slice::from_ref(&v));
        assert!(diags.iter().any(|d| d.code == "path_relative_entry"));
    }
}
