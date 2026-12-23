//! Deterministic per-shell resolution: shared definitions plus shell-specific overrides.

use std::collections::BTreeMap;

use crate::model::{EnvironmentState, Origin, ResolvedVar, ShellId, Variable};

/// Resolve the effective variables for one shell.
///
/// Rules:
/// - only enabled variables whose scope applies to `shell` are considered;
/// - a shell-specific definition wins over the shared definition for that name;
/// - output is sorted by variable name for stable generated snippets.
pub fn resolve_for_shell(state: &EnvironmentState, shell: ShellId) -> Vec<ResolvedVar> {
    struct Chosen {
        var: Variable,
        origin: Origin,
    }

    let mut chosen: BTreeMap<String, Chosen> = BTreeMap::new();
    for var in &state.variables {
        if !var.enabled || !var.scope.applies_to(shell) {
            continue;
        }
        let origin = if var.scope.is_all() {
            Origin::Shared
        } else {
            Origin::ShellSpecific
        };
        match chosen.get(&var.name) {
            Some(existing)
                if existing.origin == Origin::ShellSpecific && origin == Origin::Shared =>
            {
                // Shell-specific wins.
            }
            _ => {
                chosen.insert(
                    var.name.clone(),
                    Chosen {
                        var: var.clone(),
                        origin,
                    },
                );
            }
        }
    }

    chosen
        .into_values()
        .map(|Chosen { var, origin }| ResolvedVar {
            variable_id: var.id,
            name: var.name,
            operation: var.operation,
            value: var.value,
            secret: var.secret,
            origin,
        })
        .collect()
}

/// Whether a variable is effective for a given shell (enabled and in scope).
pub fn is_effective(var: &Variable, shell: ShellId) -> bool {
    var.enabled && var.scope.applies_to(shell)
}

/// Count roots changed between two effective sets for a shell.
pub fn resolved_difference_count(a: &[ResolvedVar], b: &[ResolvedVar]) -> usize {
    let mut count = 0;
    let mut i = 0;
    let mut j = 0;
    while i < a.len() || j < b.len() {
        match (a.get(i), b.get(j)) {
            (Some(x), Some(y)) if x.name == y.name => {
                if x != y {
                    count += 1;
                }
                i += 1;
                j += 1;
            }
            (Some(x), Some(y)) if x.name < y.name => {
                count += 1;
                i += 1;
            }
            (Some(_), Some(_)) | (None, Some(_)) => {
                count += 1;
                j += 1;
            }
            (Some(_), None) => {
                count += 1;
                i += 1;
            }
            (None, None) => break,
        }
    }
    count
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Operation, Scope};

    fn scoped(name: &str, value: &str, scope: Scope) -> Variable {
        let mut v = Variable::new(name, Operation::Set, value);
        v.scope = scope;
        v
    }

    #[test]
    fn specific_overrides_shared_and_is_sorted() {
        let state = EnvironmentState {
            variables: vec![
                scoped("ZED", "z", Scope::All),
                scoped("EDITOR", "vim", Scope::All),
                scoped(
                    "EDITOR",
                    "hx",
                    Scope::Shells {
                        shells: [ShellId::Fish].into(),
                    },
                ),
                scoped(
                    "ONLY_ZSH",
                    "1",
                    Scope::Shells {
                        shells: [ShellId::Zsh].into(),
                    },
                ),
                scoped("ALPHA", "a", Scope::All),
            ],
            ..Default::default()
        };
        let bash = resolve_for_shell(&state, ShellId::Bash);
        assert_eq!(
            bash.iter()
                .map(|v| (v.name.as_str(), v.value.as_str()))
                .collect::<Vec<_>>(),
            vec![("ALPHA", "a"), ("EDITOR", "vim"), ("ZED", "z")]
        );
        let fish = resolve_for_shell(&state, ShellId::Fish);
        assert_eq!(
            fish.iter()
                .map(|v| (v.name.as_str(), v.value.as_str(), v.origin))
                .collect::<Vec<_>>(),
            vec![
                ("ALPHA", "a", Origin::Shared),
                ("EDITOR", "hx", Origin::ShellSpecific),
                ("ZED", "z", Origin::Shared)
            ]
        );
    }

    #[test]
    fn disabled_and_unset() {
        let mut state = EnvironmentState::default();
        let mut a = scoped("A", "1", Scope::All);
        a.enabled = false;
        let mut b = scoped(
            "A",
            "2",
            Scope::Shells {
                shells: [ShellId::Zsh].into(),
            },
        );
        b.enabled = true;
        state.variables = vec![a, b, Variable::new("GONE", Operation::Unset, "")];
        let zsh = resolve_for_shell(&state, ShellId::Zsh);
        assert_eq!(
            zsh.iter()
                .map(|v| (v.name.as_str(), v.operation))
                .collect::<Vec<_>>(),
            vec![("A", Operation::Set), ("GONE", Operation::Unset)]
        );
        let bash = resolve_for_shell(&state, ShellId::Bash);
        assert_eq!(
            bash.iter().map(|v| v.name.as_str()).collect::<Vec<_>>(),
            vec!["GONE"]
        );
    }

    #[test]
    fn override_with_multiple_shells() {
        let state = EnvironmentState {
            variables: vec![
                scoped("EDITOR", "vim", Scope::All),
                scoped(
                    "EDITOR",
                    "hx",
                    Scope::Shells {
                        shells: [ShellId::Fish, ShellId::Zsh].into(),
                    },
                ),
            ],
            ..Default::default()
        };
        assert_eq!(resolve_for_shell(&state, ShellId::Fish)[0].value, "hx");
        assert_eq!(resolve_for_shell(&state, ShellId::Zsh)[0].value, "hx");
        assert_eq!(resolve_for_shell(&state, ShellId::Bash)[0].value, "vim");
    }
}
