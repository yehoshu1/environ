//! Builds an in-memory `ApplyPlan` from a working copy without touching user files.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use environ_core::{
    APP_VERSION, AppliedInfo, ApplyPlan, Diagnostic, EnvironmentState, FileFingerprint, FileKind,
    LOADER_END, LOADER_START, PersistedState, PlanSummary, PlannedFile, ShellId, new_id,
    now_rfc3339, resolve_for_shell, validate_state,
};
use environ_shells::{
    adapter, all_adapters,
    markers::{contains_any_marker, remove_loader_block, upsert_loader_block},
    quoting::quote_posix,
};
use similar::{ChangeTag, TextDiff};

use crate::error::ServiceError;
use crate::fsutil;
use crate::paths::AppPaths;
use crate::state_store::{fingerprint_bytes, load_state, serialize_state};

/// Startup files larger than this are refused rather than loaded/rewritten.
pub const MAX_DOTFILE_BYTES: usize = 2 * 1024 * 1024;

/// Build a plan for `working`. Pure with respect to user files: only reads.
pub fn build_plan(paths: &AppPaths, working: &EnvironmentState) -> Result<ApplyPlan, ServiceError> {
    let loaded = load_state(paths)?;
    let base = &loaded.persisted;
    let base_env = base.environment();
    let plan_id = new_id();
    let applied_at = now_rfc3339();
    let new_revision = base.revision + 1;

    let mut diagnostics = validate_state(working);
    for var in &working.variables {
        for adapter in all_adapters() {
            diagnostics.extend(adapter.validate(var));
        }
    }

    let mut planned: Vec<PlannedFile> = Vec::new();
    let mut fingerprints: Vec<FileFingerprint> = Vec::new();
    let mut changed_shells: BTreeSet<ShellId> = BTreeSet::new();

    // ------------------------------------------------------------------
    // 1. Generated snippets
    // ------------------------------------------------------------------
    let mut generated_desired: BTreeMap<ShellId, String> = BTreeMap::new();
    for shell in ShellId::ALL {
        let path = paths.generated_path(shell);
        if working.is_enabled(shell) {
            let vars = resolve_for_shell(working, shell);
            match adapter(shell).render_snippet(&vars, APP_VERSION) {
                Ok(snippet) => {
                    generated_desired.insert(shell, snippet.clone());
                    let current = match fsutil::read_optional_string(&path) {
                        Ok(c) => c,
                        Err(e) => {
                            diagnostics.push(
                                Diagnostic::error(
                                    "generated_read_failed",
                                    format!("Could not read {}: {e}", path.display()),
                                )
                                .with_shell(shell)
                                .with_file(&path),
                            );
                            continue;
                        }
                    };
                    if current.as_deref() != Some(snippet.as_str()) {
                        let fp = fingerprint_bytes(
                            &path,
                            Some(current.as_ref().map(|s| s.as_bytes()).unwrap_or_default()),
                        );
                        let fp = if current.is_some() {
                            fp
                        } else {
                            FileFingerprint::absent(&path)
                        };
                        fingerprints.push(fp);
                        planned.push(PlannedFile {
                            diff: make_diff(&path, current.as_deref(), Some(&snippet)),
                            path: path.clone(),
                            kind: FileKind::Generated,
                            shell: Some(shell),
                            before: current,
                            after: Some(snippet.clone()),
                        });
                        changed_shells.insert(shell);
                    }
                }
                Err(e) => diagnostics.push(
                    Diagnostic::error(
                        "render_failed",
                        format!("Could not generate {} snippet: {e}", shell.display_name()),
                    )
                    .with_shell(shell),
                ),
            }
        } else if let Ok(Some(current)) = fsutil::read_optional_string(&path) {
            // A disabled shell must not leave a stale generated file behind.
            fingerprints.push(fingerprint_bytes(&path, Some(current.as_bytes())));
            planned.push(PlannedFile {
                diff: make_diff(&path, Some(&current), None),
                path: path.clone(),
                kind: FileKind::Generated,
                shell: Some(shell),
                before: Some(current),
                after: None,
            });
        }
    }

    // ------------------------------------------------------------------
    // 2. Loader blocks in startup files
    // ------------------------------------------------------------------
    // Candidate target files: every enabled working target plus every target known to the
    // previously applied state (so removed/disabled shells get their loader removed).
    let mut candidates: BTreeSet<PathBuf> = BTreeSet::new();
    let mut target_shells: BTreeMap<PathBuf, Vec<ShellId>> = BTreeMap::new();
    for shell in ShellId::ALL {
        if working.is_enabled(shell) {
            for target in working.targets(shell) {
                candidates.insert(target.clone());
                target_shells.entry(target.clone()).or_default().push(shell);
            }
        }
        if let Some(cfg) = base.shells.get(&shell) {
            for target in &cfg.targets {
                candidates.insert(target.clone());
            }
        }
    }
    for shells in target_shells.values_mut() {
        shells.sort();
        shells.dedup();
    }

    let mut loader_after: BTreeMap<PathBuf, String> = BTreeMap::new();
    for path in &candidates {
        let desired_shells = target_shells.get(path).cloned().unwrap_or_default();
        let current = match read_target(path, &mut diagnostics) {
            Some(c) => c,
            None => continue,
        };

        if desired_shells.is_empty() {
            let Some(current) = current else { continue };
            if !contains_any_marker(&current) {
                continue;
            }
            match remove_loader_block(&current) {
                Ok(Some(new_content)) if new_content != current => {
                    fingerprints.push(fingerprint_bytes(path, Some(current.as_bytes())));
                    planned.push(PlannedFile {
                        diff: make_diff(path, Some(&current), Some(&new_content)),
                        path: path.clone(),
                        kind: FileKind::Startup,
                        shell: None,
                        before: Some(current),
                        after: Some(new_content),
                    });
                }
                Ok(_) => {}
                Err(e) => diagnostics.push(
                    Diagnostic::error(
                        "malformed_loader_markers",
                        format!(
                            "Cannot safely remove the Environ loader block from {}: {e}.",
                            path.display()
                        ),
                    )
                    .with_file(path)
                    .with_hint(
                        "Repair or remove the marker lines manually, then rebuild the preview.",
                    ),
                ),
            }
            continue;
        }

        let block = match render_loader_block(paths, &desired_shells) {
            Ok(b) => b,
            Err(message) => {
                diagnostics.push(
                    Diagnostic::error("shared_target_unsupported", message)
                        .with_file(path)
                        .with_hint("Choose different startup files in Startup targets."),
                );
                continue;
            }
        };
        let base_content = current.clone().unwrap_or_default();
        match upsert_loader_block(&base_content, &block) {
            Ok(new_content) => {
                if current.as_deref() != Some(new_content.as_str()) {
                    let fp = match &current {
                        Some(c) => fingerprint_bytes(path, Some(c.as_bytes())),
                        None => FileFingerprint::absent(path),
                    };
                    fingerprints.push(fp);
                    planned.push(PlannedFile {
                        diff: make_diff(path, current.as_deref(), Some(&new_content)),
                        path: path.clone(),
                        kind: FileKind::Startup,
                        shell: None,
                        before: current.clone(),
                        after: Some(new_content.clone()),
                    });
                    for shell in &desired_shells {
                        changed_shells.insert(*shell);
                    }
                }
                loader_after.insert(path.clone(), new_content);
            }
            Err(e) => diagnostics.push(
                Diagnostic::error(
                    "malformed_loader_markers",
                    format!(
                        "Cannot update the Environ loader block in {}: {e}.",
                        path.display()
                    ),
                )
                .with_file(path)
                .with_hint("Repair or remove the marker lines manually, then rebuild the preview."),
            ),
        }
    }

    // Changed shells are only enabled shells whose environment files changed or that were
    // newly integrated in this working copy.
    changed_shells.retain(|s| working.is_enabled(*s));
    for shell in ShellId::ALL {
        if working.is_enabled(shell) && !base_env.is_enabled(shell) {
            changed_shells.insert(shell);
        }
    }

    // ------------------------------------------------------------------
    // 3. Summary + applied fingerprints + new state
    // ------------------------------------------------------------------
    let (added, updated, removed) = variable_counts(&base_env, working);
    planned.sort_by(|a, b| {
        let order = |k: FileKind| match k {
            FileKind::Generated => 0,
            FileKind::Startup => 1,
            FileKind::State => 2,
        };
        (order(a.kind), &a.path).cmp(&(order(b.kind), &b.path))
    });
    fingerprints.sort_by(|a, b| a.path.cmp(&b.path));
    fingerprints.dedup_by(|a, b| a.path == b.path);
    let files_created = planned
        .iter()
        .filter(|f| f.before.is_none() && !f.is_delete())
        .count();
    let files_deleted = planned.iter().filter(|f| f.is_delete()).count();
    let summary = PlanSummary {
        added_variables: added,
        updated_variables: updated,
        removed_variables: removed,
        files_changed: planned.len(),
        files_created,
        files_deleted,
    };

    let mut applied_files: BTreeMap<String, String> = BTreeMap::new();
    for (shell, snippet) in &generated_desired {
        applied_files.insert(
            paths.generated_path(*shell).to_string_lossy().to_string(),
            environ_core::sha256_hex(snippet.as_bytes()),
        );
    }
    for (path, content) in &loader_after {
        applied_files.insert(
            path.to_string_lossy().to_string(),
            environ_core::sha256_hex(content.as_bytes()),
        );
    }

    let new_persisted = PersistedState {
        schema_version: environ_core::CURRENT_SCHEMA_VERSION,
        revision: new_revision,
        active_shell: working.active_shell,
        variables: working.variables.clone(),
        shells: working.shells.clone(),
        applied: Some(AppliedInfo {
            transaction_id: plan_id.clone(),
            applied_at,
            files: applied_files,
        }),
    };
    let new_state_toml = serialize_state(&new_persisted)?;

    let state_changed = working.variables != base.variables || working.shells != base.shells;

    Ok(ApplyPlan {
        id: plan_id,
        base_revision: base.revision,
        new_revision,
        state_fingerprint: loaded.fingerprint,
        fingerprints,
        files: planned,
        new_state_toml,
        summary,
        diagnostics,
        changed_shells: changed_shells.into_iter().collect(),
        state_changed,
    })
}

/// Reads a startup target. Returns `Ok(None)` if it cannot be used (a diagnostic is pushed).
fn read_target(path: &Path, diagnostics: &mut Vec<Diagnostic>) -> Option<Option<String>> {
    let bytes = match fsutil::read_optional(path) {
        Ok(b) => b,
        Err(e) => {
            diagnostics.push(
                Diagnostic::error(
                    "target_read_failed",
                    format!("Could not read startup file {}: {e}", path.display()),
                )
                .with_file(path),
            );
            return None;
        }
    };
    match bytes {
        None => Some(None),
        Some(bytes) => {
            if bytes.len() > MAX_DOTFILE_BYTES {
                diagnostics.push(
                    Diagnostic::error(
                        "target_too_large",
                        format!(
                            "{} is larger than {} MiB and was not modified.",
                            path.display(),
                            MAX_DOTFILE_BYTES / (1024 * 1024)
                        ),
                    )
                    .with_file(path),
                );
                return None;
            }
            match String::from_utf8(bytes) {
                Ok(content) => Some(Some(content)),
                Err(_) => {
                    diagnostics.push(
                        Diagnostic::error(
                            "target_invalid_utf8",
                            format!(
                                "{} is not valid UTF-8 and was not modified.",
                                path.display()
                            ),
                        )
                        .with_file(path)
                        .with_hint("Only UTF-8 startup files can be edited safely."),
                    );
                    None
                }
            }
        }
    }
}

/// Build the loader block for one startup target.
///
/// A single shell uses its adapter's loader. Multiple POSIX-family shells (for example
/// sh and ksh sharing `~/.profile`) get one combined POSIX block that sources each
/// generated snippet. Mixing incompatible shell families in one file is rejected.
fn render_loader_block(paths: &AppPaths, shells: &[ShellId]) -> Result<String, String> {
    if shells.len() == 1 {
        let shell = shells[0];
        return adapter(shell)
            .render_loader(&paths.generated_path(shell))
            .map_err(|e| format!("Could not render loader for {}: {e}", shell.display_name()));
    }
    let all_posix = shells
        .iter()
        .all(|s| matches!(s, ShellId::Bash | ShellId::Zsh | ShellId::Sh | ShellId::Ksh));
    if !all_posix {
        let names = shells
            .iter()
            .map(|s| s.display_name())
            .collect::<Vec<_>>()
            .join(", ");
        return Err(format!(
            "This startup file is selected for {names}, which do not share compatible loader syntax. Use a separate startup file for each shell."
        ));
    }
    let mut out = String::new();
    out.push_str(LOADER_START);
    out.push('\n');
    for shell in shells {
        let generated = paths.generated_path(*shell);
        let q = quote_posix(&generated.to_string_lossy());
        out.push_str(&format!("# environ: {}\n", shell.as_str()));
        out.push_str(&format!("if [ -r {q} ]; then\n    . {q}\nfi\n"));
    }
    out.push_str(LOADER_END);
    out.push('\n');
    Ok(out)
}

fn variable_counts(base: &EnvironmentState, working: &EnvironmentState) -> (usize, usize, usize) {
    let base_by_id: BTreeMap<&str, _> = base.variables.iter().map(|v| (v.id.as_str(), v)).collect();
    let work_by_id: BTreeMap<&str, _> = working
        .variables
        .iter()
        .map(|v| (v.id.as_str(), v))
        .collect();
    let added = work_by_id
        .keys()
        .filter(|id| !base_by_id.contains_key(*id))
        .count();
    let removed = base_by_id
        .keys()
        .filter(|id| !work_by_id.contains_key(*id))
        .count();
    let updated = work_by_id
        .iter()
        .filter(|(id, var)| base_by_id.get(*id).map(|old| old != *var).unwrap_or(false))
        .count();
    (added, updated, removed)
}

/// A readable unified-style diff. UI components mask secret lines before display.
pub fn make_diff(path: &Path, before: Option<&str>, after: Option<&str>) -> String {
    let old = before.unwrap_or("");
    let new = after.unwrap_or("");
    let display = path.to_string_lossy();
    let mut out = String::new();
    match before {
        Some(_) => out.push_str(&format!("--- a/{display}\n")),
        None => out.push_str("--- /dev/null\n"),
    }
    match after {
        Some(_) => out.push_str(&format!("+++ b/{display}\n")),
        None => out.push_str("+++ /dev/null\n"),
    }
    let diff = TextDiff::from_lines(old, new);
    for change in diff.iter_all_changes() {
        let sign = match change.tag() {
            ChangeTag::Delete => '-',
            ChangeTag::Insert => '+',
            ChangeTag::Equal => ' ',
        };
        out.push(sign);
        out.push_str(change.value());
        if !change.value().ends_with('\n') {
            out.push('\n');
        }
    }
    out
}
