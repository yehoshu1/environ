//! Headless engine tests. Every test uses an isolated temporary HOME; real user dotfiles
//! are never read or written.

use std::collections::{BTreeMap, BTreeSet};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;

use environ_core::{
    ApplyPlan, EnvironmentState, Operation, Scope, ShellId, Variable, resolve_for_shell,
};
use environ_services::{AppPaths, ApplyError, WorkspaceService};
use environ_shells::adapter;

fn setup() -> (tempfile::TempDir, AppPaths, WorkspaceService) {
    let tmp = tempfile::tempdir().unwrap();
    let paths = AppPaths::for_test_home(tmp.path());
    let service = WorkspaceService::new(paths.clone());
    (tmp, paths, service)
}

fn enable(state: &mut EnvironmentState, shell: ShellId, targets: &[&Path]) {
    state.shells.insert(
        shell,
        environ_core::ShellConfig {
            enabled: true,
            targets: targets.iter().map(|p| p.to_path_buf()).collect(),
        },
    );
    if state.active_shell.is_none() {
        state.active_shell = Some(shell);
    }
}

fn run_probe(shell: ShellId, generated: &Path, home: &Path) -> BTreeMap<String, String> {
    let probe = adapter(shell).probe_command(generated);
    let output = Command::new(&probe.program)
        .args(&probe.args)
        .env_clear()
        .env("HOME", home)
        .env("XDG_CONFIG_HOME", home.join(".config"))
        .env("PATH", "/usr/bin:/bin")
        .env("TERM", "dumb")
        .env("LANG", "C.UTF-8")
        .output()
        .unwrap_or_else(|e| panic!("could not run probe {:?}: {e}", probe));
    assert!(
        output.status.success(),
        "probe failed for {shell}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let mut env = BTreeMap::new();
    for entry in output.stdout.split(|b| *b == 0) {
        if entry.is_empty() {
            continue;
        }
        let s = String::from_utf8_lossy(entry);
        if let Some((k, v)) = s.split_once('=') {
            env.insert(k.to_string(), v.to_string());
        }
    }
    env
}

fn plan_for(service: &WorkspaceService, working: &EnvironmentState) -> ApplyPlan {
    let plan = service.build_plan(working).unwrap();
    assert!(
        !plan.has_errors(),
        "unexpected diagnostics: {:#?}",
        plan.diagnostics
    );
    plan
}

#[test]
fn bash_end_to_end_apply_and_probe() {
    let (tmp, paths, service) = setup();
    let bashrc = tmp.path().join(".bashrc");
    std::fs::write(&bashrc, "# my bashrc\nalias ll='ls -la'\n").unwrap();

    let mut working = service.bootstrap().unwrap().working;
    enable(&mut working, ShellId::Bash, &[&bashrc]);
    working
        .variables
        .push(Variable::new("EDITOR", Operation::Set, "nvim"));
    let mut path_var = Variable::new("PATH", Operation::Prepend, "/home/me/.local/bin");
    path_var.value = tmp.path().join("bin").to_string_lossy().to_string();
    working.variables.push(path_var);
    working.variables.push(Variable::new(
        "SECRET_THING",
        Operation::Set,
        "it's $HOME `x`",
    ));

    let plan = plan_for(&service, &working);
    assert_eq!(plan.changed_shells, vec![ShellId::Bash]);
    assert!(
        plan.files
            .iter()
            .any(|f| f.path == paths.generated_path(ShellId::Bash))
    );
    assert!(
        plan.files
            .iter()
            .any(|f| f.path == bashrc && f.before.is_some())
    );
    assert!(plan.state_changed);

    let receipt = service.apply(&plan).unwrap();
    assert_eq!(receipt.changed_shells, vec![ShellId::Bash]);
    assert_eq!(receipt.state.variables.len(), 3);
    assert_eq!(receipt.applied.transaction_id, plan.id);

    // Startup file kept its original content and gained a loader at the end.
    let content = std::fs::read_to_string(&bashrc).unwrap();
    assert!(content.starts_with("# my bashrc\nalias ll='ls -la'\n"));
    assert!(content.contains("# >>> environ:managed-loader v1 >>>"));
    assert!(
        content
            .trim_end()
            .ends_with("# <<< environ:managed-loader v1 <<<")
    );
    let loader_pos = content.find("# >>> environ:managed-loader v1 >>>").unwrap();
    let node_pos = content.find("alias ll").unwrap();
    assert!(node_pos < loader_pos);

    // Generated file mode is 0600, state file exists with revision 1.
    let generated = paths.generated_path(ShellId::Bash);
    let mode = std::fs::metadata(&generated).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600);
    let state: environ_core::PersistedState =
        toml::from_str(&std::fs::read_to_string(&paths.state_file).unwrap()).unwrap();
    assert_eq!(state.revision, 1);
    let applied = state.applied.unwrap();
    assert!(
        applied
            .files
            .contains_key(&bashrc.to_string_lossy().to_string())
    );
    assert!(
        applied
            .files
            .contains_key(&generated.to_string_lossy().to_string())
    );

    // Live probe: bash sees the values.
    let env = run_probe(ShellId::Bash, &generated, tmp.path());
    assert_eq!(env.get("EDITOR").map(String::as_str), Some("nvim"));
    assert_eq!(
        env.get("PATH").map(String::as_str),
        Some(format!("{}:/usr/bin:/bin", tmp.path().join("bin").display()).as_str())
    );
    assert_eq!(
        env.get("SECRET_THING").map(String::as_str),
        Some("it's $HOME `x`")
    );

    // The loader block itself works when sourced (as a shell would at startup).
    let loader_check = Command::new("bash")
        .args([
            "--noprofile",
            "--norc",
            "-c",
            &format!(". '{}'; printf '%s' \"$EDITOR\"", bashrc.display()),
        ])
        .env_clear()
        .env("HOME", tmp.path())
        .env("PATH", "/usr/bin:/bin")
        .output()
        .unwrap();
    assert!(loader_check.status.success());
    assert_eq!(String::from_utf8_lossy(&loader_check.stdout), "nvim");

    // Building a plan from the applied state is idempotent.
    let plan2 = service.build_plan(&receipt.state).unwrap();
    assert!(
        plan2.files.is_empty(),
        "unexpected files: {:#?}",
        plan2.files
    );
    assert!(!plan2.state_changed);
    assert!(!plan2.can_apply());

    // History lists the transaction.
    let history = service.history().unwrap();
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].transaction_id, plan.id);
    assert!(history[0].dir.join("manifest.json").exists());
}

#[test]
fn shared_variable_and_fish_override_resolve_per_shell() {
    let (tmp, paths, service) = setup();
    let bashrc = tmp.path().join(".bashrc");
    let fish_config = tmp.path().join(".config/fish/config.fish");
    std::fs::create_dir_all(fish_config.parent().unwrap()).unwrap();
    std::fs::write(&fish_config, "set -gx EXISTING yes\n").unwrap();
    std::fs::write(&bashrc, "").unwrap();

    let mut working = service.bootstrap().unwrap().working;
    enable(&mut working, ShellId::Bash, &[&bashrc]);
    enable(&mut working, ShellId::Fish, &[&fish_config]);
    working
        .variables
        .push(Variable::new("EDITOR", Operation::Set, "nvim"));
    let mut override_fish = Variable::new("EDITOR", Operation::Set, "hx");
    override_fish.scope = Scope::Shells {
        shells: BTreeSet::from([ShellId::Fish]),
    };
    working.variables.push(override_fish);
    working
        .variables
        .push(Variable::new("GONE", Operation::Unset, ""));

    let plan = plan_for(&service, &working);
    assert_eq!(plan.changed_shells, vec![ShellId::Bash, ShellId::Fish]);
    let receipt = service.apply(&plan).unwrap();
    assert_eq!(
        receipt.state.enabled_shells(),
        vec![ShellId::Bash, ShellId::Fish]
    );

    let bash_env = run_probe(
        ShellId::Bash,
        &paths.generated_path(ShellId::Bash),
        tmp.path(),
    );
    assert_eq!(bash_env.get("EDITOR").map(String::as_str), Some("nvim"));
    assert!(!bash_env.contains_key("GONE"));

    let fish_env = run_probe(
        ShellId::Fish,
        &paths.generated_path(ShellId::Fish),
        tmp.path(),
    );
    assert_eq!(fish_env.get("EDITOR").map(String::as_str), Some("hx"));
    assert!(!fish_env.contains_key("GONE"));

    // Existing fish config was preserved and got the loader.
    let cfg = std::fs::read_to_string(&fish_config).unwrap();
    assert!(cfg.starts_with("set -gx EXISTING yes\n"));
    assert!(cfg.contains("source "));
}

#[test]
fn path_append_and_prepend_avoid_trailing_colon_when_unset() {
    let (tmp, paths, service) = setup();
    let bashrc = tmp.path().join(".bashrc");
    std::fs::write(&bashrc, "").unwrap();
    let mut working = service.bootstrap().unwrap().working;
    enable(&mut working, ShellId::Bash, &[&bashrc]);
    working
        .variables
        .push(Variable::new("MYLIST", Operation::Prepend, "/a:/b"));
    working
        .variables
        .push(Variable::new("OTHERLIST", Operation::Append, "/c"));
    let plan = plan_for(&service, &working);
    service.apply(&plan).unwrap();

    let env = run_probe(
        ShellId::Bash,
        &paths.generated_path(ShellId::Bash),
        tmp.path(),
    );
    assert_eq!(env.get("MYLIST").map(String::as_str), Some("/a:/b"));
    assert_eq!(env.get("OTHERLIST").map(String::as_str), Some("/c"));

    // And when inherited, values are combined with a single colon.
    let source = paths.generated_path(ShellId::Bash);
    let out = Command::new("bash")
        .args([
            "--noprofile",
            "--norc",
            "-c",
            &format!(
                ". '{}'; printf '%s|%s' \"$MYLIST\" \"$OTHERLIST\"",
                source.display()
            ),
        ])
        .env_clear()
        .env("HOME", tmp.path())
        .env("PATH", "/usr/bin:/bin")
        .env("MYLIST", "/old")
        .env("OTHERLIST", "/old")
        .output()
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&out.stdout), "/a:/b:/old|/old:/c");
}

#[test]
fn conflict_blocks_apply_and_writes_nothing() {
    let (tmp, paths, service) = setup();
    let bashrc = tmp.path().join(".bashrc");
    std::fs::write(&bashrc, "original\n").unwrap();
    let mut working = service.bootstrap().unwrap().working;
    enable(&mut working, ShellId::Bash, &[&bashrc]);
    working
        .variables
        .push(Variable::new("EDITOR", Operation::Set, "nvim"));
    let plan = plan_for(&service, &working);

    // External edit after the preview was built.
    std::fs::write(&bashrc, "changed externally\n").unwrap();
    let err = service.apply(&plan).unwrap_err();
    match &err {
        ApplyError::Conflict { files } => assert_eq!(files, &vec![bashrc.clone()]),
        other => panic!("expected conflict, got {other:?}"),
    }
    // No files were created or overwritten.
    assert_eq!(
        std::fs::read_to_string(&bashrc).unwrap(),
        "changed externally\n"
    );
    assert!(!paths.generated_path(ShellId::Bash).exists());
    assert!(!paths.state_file.exists());
    assert!(service.history().unwrap().is_empty());

    // Rebuilding against the new baseline succeeds and preserves the external change.
    working
        .variables
        .push(Variable::new("SECOND", Operation::Set, "2"));
    let plan2 = plan_for(&service, &working);
    service.apply(&plan2).unwrap();
    let content = std::fs::read_to_string(&bashrc).unwrap();
    assert!(content.starts_with("changed externally\n"));
    assert!(content.contains("environ:managed-loader"));
}

#[test]
fn symlinked_startup_file_stays_a_symlink_and_target_is_updated() {
    let (tmp, _paths, service) = setup();
    let repo = tmp.path().join("dotfiles");
    std::fs::create_dir_all(&repo).unwrap();
    let real = repo.join("bashrc");
    std::fs::write(&real, "# dotfiles bashrc\n").unwrap();
    let link = tmp.path().join(".bashrc");
    std::os::unix::fs::symlink(&real, &link).unwrap();

    let mut working = service.bootstrap().unwrap().working;
    enable(&mut working, ShellId::Bash, &[&link]);
    working
        .variables
        .push(Variable::new("EDITOR", Operation::Set, "hx"));
    let plan = plan_for(&service, &working);
    service.apply(&plan).unwrap();

    let meta = std::fs::symlink_metadata(&link).unwrap();
    assert!(meta.file_type().is_symlink(), "symlink must be preserved");
    let content = std::fs::read_to_string(&real).unwrap();
    assert!(content.starts_with("# dotfiles bashrc\n"));
    assert!(content.contains("environ:managed-loader"));
}

#[test]
fn write_failure_rolls_back_previous_files() {
    let (tmp, paths, service) = setup();
    let locked_dir = tmp.path().join("locked");
    std::fs::create_dir_all(&locked_dir).unwrap();
    let bashrc = locked_dir.join(".bashrc");
    std::fs::write(&bashrc, "before\n").unwrap();
    // Make the directory read-only so the atomic rename in it fails. The existing file is
    // still readable, so plan construction succeeds.
    std::fs::set_permissions(&locked_dir, std::fs::Permissions::from_mode(0o500)).unwrap();

    let mut working = service.bootstrap().unwrap().working;
    enable(&mut working, ShellId::Bash, &[&bashrc]);
    working
        .variables
        .push(Variable::new("EDITOR", Operation::Set, "nvim"));
    let plan = plan_for(&service, &working);

    let result = service.apply(&plan);
    // Restore permissions so the tempdir can be cleaned and assertions can inspect files.
    let _ = std::fs::set_permissions(&locked_dir, std::fs::Permissions::from_mode(0o700));
    match result {
        Err(ApplyError::WriteFailed { rolled_back, .. }) => assert!(rolled_back),
        other => panic!("expected rolled-back write failure, got {other:?}"),
    }
    assert_eq!(std::fs::read_to_string(&bashrc).unwrap(), "before\n");
    assert!(
        !paths.generated_path(ShellId::Bash).exists(),
        "new generated file must be removed on rollback"
    );
    assert!(
        !paths.state_file.exists(),
        "state.toml must not exist after rollback"
    );
    // The rolled-back transaction's backup directory is retained for inspection.
    let history = service.history().unwrap();
    assert!(
        history.iter().all(|t| t.transaction_id != plan.id),
        "rolled-back transaction should not appear as applied history"
    );
}

#[test]
fn import_scan_finds_literals_and_marks_dynamic_values() {
    let (tmp, _paths, service) = setup();
    let bashrc = tmp.path().join(".bashrc");
    std::fs::write(
        &bashrc,
        "export EDITOR=nvim\nexport TOKEN=$(pass show token)\nexport QUOTED='it'\\''s'\nalias ll='ls -la'\n",
    )
    .unwrap();
    let report = service.scan_imports(ShellId::Bash, &EnvironmentState::default());
    assert_eq!(report.files_scanned, vec![bashrc.clone()]);
    let names: Vec<(&str, Option<&str>)> = report
        .entries
        .iter()
        .map(|e| (e.name.as_str(), e.value.as_deref()))
        .collect();
    assert_eq!(
        names,
        vec![
            ("EDITOR", Some("nvim")),
            ("TOKEN", None),
            ("QUOTED", Some("it's"))
        ]
    );
    assert_eq!(report.entries[1].kind, environ_core::DetectedKind::Dynamic);
}

#[test]
fn sh_and_ksh_can_share_profile_with_combined_posix_loader() {
    let (tmp, paths, service) = setup();
    let profile = tmp.path().join(".profile");
    std::fs::write(&profile, "export FROM_PROFILE=1\n").unwrap();
    let mut working = service.bootstrap().unwrap().working;
    enable(&mut working, ShellId::Sh, &[&profile]);
    enable(&mut working, ShellId::Ksh, &[&profile]);
    working
        .variables
        .push(Variable::new("SHARED", Operation::Set, "yes"));
    let mut sh_only = Variable::new("SH_ONLY", Operation::Set, "1");
    sh_only.scope = Scope::Shells {
        shells: BTreeSet::from([ShellId::Sh]),
    };
    working.variables.push(sh_only);

    let plan = plan_for(&service, &working);
    assert_eq!(plan.changed_shells, vec![ShellId::Sh, ShellId::Ksh]);
    service.apply(&plan).unwrap();

    let content = std::fs::read_to_string(&profile).unwrap();
    assert_eq!(
        content
            .matches("# >>> environ:managed-loader v1 >>>")
            .count(),
        1
    );
    assert!(content.contains("# environ: sh"));
    assert!(content.contains("# environ: ksh"));
    assert!(content.contains(&format!("generated/{}", "sh.sh")));
    assert!(content.contains(&format!("generated/{}", "ksh.ksh")));

    // Sourcing .profile in sh exposes sh's resolved variables, including its generated file.
    let out = Command::new("sh")
        .args([
            "-c",
            &format!(
                ". '{}'; printf '%s|%s' \"$SHARED\" \"$SH_ONLY\"",
                profile.display()
            ),
        ])
        .env_clear()
        .env("HOME", tmp.path())
        .env("PATH", "/usr/bin:/bin")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&out.stdout), "yes|1");

    // The ksh generated file exists and resolves only shared variables.
    assert!(paths.generated_path(ShellId::Ksh).exists());
    let ksh_vars = resolve_for_shell(&working, ShellId::Ksh);
    assert_eq!(
        ksh_vars.iter().map(|v| v.name.as_str()).collect::<Vec<_>>(),
        vec!["SHARED"]
    );
}

#[test]
fn disabling_shell_removes_loader_and_generated_file() {
    let (tmp, paths, service) = setup();
    let bashrc = tmp.path().join(".bashrc");
    std::fs::write(&bashrc, "keep me\n").unwrap();
    let mut working = service.bootstrap().unwrap().working;
    enable(&mut working, ShellId::Bash, &[&bashrc]);
    working
        .variables
        .push(Variable::new("EDITOR", Operation::Set, "nvim"));
    let plan = plan_for(&service, &working);
    let receipt = service.apply(&plan).unwrap();
    assert!(paths.generated_path(ShellId::Bash).exists());

    // Disable shell in the working state.
    let mut working2 = receipt.state.clone();
    working2.shells.get_mut(&ShellId::Bash).unwrap().enabled = false;
    let plan2 = plan_for(&service, &working2);
    assert!(
        plan2.changed_shells.is_empty(),
        "disabling is not an environment change to restart for"
    );
    let receipt2 = service.apply(&plan2).unwrap();
    assert!(!paths.generated_path(ShellId::Bash).exists());
    let content = std::fs::read_to_string(&bashrc).unwrap();
    assert_eq!(content, "keep me\n");
    assert!(!receipt2.state.is_enabled(ShellId::Bash));
}

#[test]
fn validation_errors_block_apply() {
    let (tmp, _paths, service) = setup();
    let bashrc = tmp.path().join(".bashrc");
    std::fs::write(&bashrc, "").unwrap();
    let mut working = service.bootstrap().unwrap().working;
    enable(&mut working, ShellId::Bash, &[&bashrc]);
    working
        .variables
        .push(Variable::new("BAD-NAME", Operation::Set, "x"));
    let plan = service.build_plan(&working).unwrap();
    assert!(plan.has_errors());
    assert!(!plan.can_apply());
    let err = service.apply(&plan).unwrap_err();
    assert!(matches!(err, ApplyError::InvalidPlan(_)));
    assert_eq!(std::fs::read_to_string(&bashrc).unwrap(), "");
}

#[test]
fn pending_restart_helpers_and_verify_snippet() {
    let (tmp, _paths, service) = setup();
    let bashrc = tmp.path().join(".bashrc");
    std::fs::write(&bashrc, "").unwrap();
    let mut working = service.bootstrap().unwrap().working;
    enable(&mut working, ShellId::Bash, &[&bashrc]);
    working
        .variables
        .push(Variable::new("EDITOR", Operation::Set, "nvim"));
    let plan = plan_for(&service, &working);
    let receipt = service.apply(&plan).unwrap();

    let pending = service
        .mark_restart_later(&receipt.changed_shells, &receipt.transaction_id)
        .unwrap();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].shell, ShellId::Bash);
    assert_eq!(pending[0].transaction_id, receipt.transaction_id);
    assert_eq!(service.pending_restarts().len(), 1);
    let pending = service.clear_pending_restart(ShellId::Bash).unwrap();
    assert!(pending.is_empty());

    let report = service.verify_snippet(ShellId::Bash, &working).unwrap();
    assert!(report.success, "{} ({})", report.detail, report.command);
    assert_eq!(
        report.variables.get("EDITOR").map(String::as_str),
        Some("nvim")
    );

    let fish_report = service.verify_snippet(ShellId::Fish, &working).unwrap();
    assert!(
        fish_report.success,
        "{} ({})",
        fish_report.detail, fish_report.command
    );
    assert_eq!(
        fish_report.variables.get("EDITOR").map(String::as_str),
        Some("nvim")
    );
}

#[test]
fn restore_transaction_reverts_library_and_managed_files_through_a_new_plan() {
    let (tmp, paths, service) = setup();
    let bashrc = tmp.path().join(".bashrc");
    std::fs::write(&bashrc, "# keep\n").unwrap();

    let mut working = service.bootstrap().unwrap().working;
    enable(&mut working, ShellId::Bash, &[&bashrc]);
    working
        .variables
        .push(Variable::new("EDITOR", Operation::Set, "nvim"));
    let receipt1 = service.apply(&plan_for(&service, &working)).unwrap();

    let mut working2 = receipt1.state.clone();
    working2.variables[0].value = "hx".to_string();
    working2
        .variables
        .push(Variable::new("EXTRA", Operation::Set, "2"));
    let receipt2 = service.apply(&plan_for(&service, &working2)).unwrap();
    assert_eq!(resolve_for_shell(&receipt2.state, ShellId::Bash).len(), 2);

    // Restoring transaction 2's before-state brings back transaction 1's library.
    let restore_plan = service
        .build_restore_plan(&receipt2.transaction_id)
        .unwrap();
    assert!(
        !restore_plan.has_errors(),
        "{:#?}",
        restore_plan.diagnostics
    );
    assert!(
        restore_plan.can_apply(),
        "restore plan should have work: {:#?}",
        restore_plan.files
    );
    let receipt3 = service.apply(&restore_plan).unwrap();
    let vars = resolve_for_shell(&receipt3.state, ShellId::Bash);
    assert_eq!(vars.len(), 1);
    assert_eq!(vars[0].name, "EDITOR");
    assert_eq!(vars[0].value, "nvim");

    let generated = paths.generated_path(ShellId::Bash);
    let snippet = std::fs::read_to_string(&generated).unwrap();
    assert!(snippet.contains("export EDITOR='nvim'"));
    assert!(!snippet.contains("EXTRA"));
    assert!(!snippet.contains("hx"));

    // The restore is a new transaction in history; the original two remain.
    let history = service.history().unwrap();
    assert_eq!(history.len(), 3);
    assert_eq!(history[0].transaction_id, receipt3.transaction_id);

    // Bash still loads the restored value; the original user content is preserved.
    let env = run_probe(ShellId::Bash, &generated, tmp.path());
    assert_eq!(env.get("EDITOR").map(String::as_str), Some("nvim"));
    assert!(!env.contains_key("EXTRA"));
    assert!(
        std::fs::read_to_string(&bashrc)
            .unwrap()
            .starts_with("# keep\n")
    );
    let _ = receipt1;
}

#[test]
fn bootstrap_has_no_onboarding_when_shell_integrated_and_warns_on_drift() {
    let (tmp, paths, service) = setup();
    let bashrc = tmp.path().join(".bashrc");
    std::fs::write(&bashrc, "").unwrap();
    assert!(service.bootstrap().unwrap().onboarding);

    let mut working = service.bootstrap().unwrap().working;
    enable(&mut working, ShellId::Bash, &[&bashrc]);
    working
        .variables
        .push(Variable::new("EDITOR", Operation::Set, "nvim"));
    let plan = plan_for(&service, &working);
    let receipt = service.apply(&plan).unwrap();

    let boot = service.bootstrap().unwrap();
    assert!(!boot.onboarding);
    assert!(boot.drift.is_empty(), "{:?}", boot.drift);
    assert_eq!(boot.working.variables.len(), 1);
    assert_eq!(boot.revision, 1);

    // External edit to the generated file shows up as drift.
    std::fs::write(paths.generated_path(ShellId::Bash), "# tampered\n").unwrap();
    let boot2 = service.bootstrap().unwrap();
    assert_eq!(boot2.drift, vec![paths.generated_path(ShellId::Bash)]);
    assert_eq!(boot2.working.active_shell, Some(ShellId::Bash));
    assert_eq!(boot2.working.variables, receipt.state.variables);
}

#[test]
fn all_eleven_shells_apply_and_verify_in_clean_shells() {
    let (tmp, paths, service) = setup();
    let boot = service.bootstrap().unwrap();
    let mut working = boot.working.clone();
    working.active_shell = Some(ShellId::Bash);

    for shell in ShellId::ALL {
        let defaults = service.default_targets_for(shell);
        assert!(
            !defaults.is_empty(),
            "{} must have a default startup target",
            shell.as_str()
        );
        enable(
            &mut working,
            shell,
            &defaults.iter().map(|p| p.as_path()).collect::<Vec<_>>(),
        );
    }
    working.variables.push(Variable::new(
        "ENVIRON_ALL_SHELLS",
        Operation::Set,
        "it's \"quoted\" $HOME `x`\nline2",
    ));
    working.variables.push(Variable::new(
        "PATH",
        Operation::Prepend,
        "/opt/environ/bin",
    ));

    let plan = plan_for(&service, &working);
    assert_eq!(
        plan.changed_shells.len(),
        11,
        "all eleven shells changed: {:?}",
        plan.changed_shells
    );
    let receipt = service.apply(&plan).unwrap();
    assert_eq!(receipt.changed_shells.len(), 11);

    for shell in ShellId::ALL {
        let generated = paths.generated_path(shell);
        assert!(
            generated.exists(),
            "missing generated file for {}",
            shell.as_str()
        );
        let mode = std::fs::metadata(&generated).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "generated mode for {}", shell.as_str());

        // Every default startup target received a loader.
        for target in working.targets(shell) {
            let content = std::fs::read_to_string(target).unwrap_or_default();
            assert!(
                content.contains("# >>> environ:managed-loader v1 >>>"),
                "no loader in {} for {}",
                target.display(),
                shell.as_str()
            );
            assert!(content.contains("# <<< environ:managed-loader v1 <<<"));
        }

        let report = service.verify_snippet(shell, &receipt.state).unwrap();
        assert!(
            report.success,
            "verify failed for {}: {} ({})",
            shell.as_str(),
            report.detail,
            report.command
        );
        assert_eq!(
            report
                .variables
                .get("ENVIRON_ALL_SHELLS")
                .map(String::as_str),
            Some("it's \"quoted\" $HOME `x`\nline2"),
            "value mismatch for {} ({})",
            shell.as_str(),
            report.command
        );
        let path = report
            .variables
            .get("PATH")
            .map(String::as_str)
            .unwrap_or("");
        assert!(
            path.starts_with("/opt/environ/bin:"),
            "PATH prepend failed for {}: {path:?}",
            shell.as_str()
        );
    }

    // The shared ~/.profile (sh + ksh) has exactly one combined loader block.
    let profile = std::fs::read_to_string(tmp.path().join(".profile")).unwrap();
    assert_eq!(
        profile
            .matches("# >>> environ:managed-loader v1 >>>")
            .count(),
        1
    );
    assert!(profile.contains("# environ: sh"));
    assert!(profile.contains("# environ: ksh"));

    // Rebuilding against the applied state is a no-op for every shell.
    let plan2 = service.build_plan(&receipt.state).unwrap();
    assert!(
        plan2.files.is_empty(),
        "second plan should be empty: {:#?}",
        plan2.files
    );
}

#[test]
fn fish_adapter_live_probe_for_all_operations() {
    let (tmp, _paths, service) = setup();
    let fish_config = tmp.path().join(".config/fish/config.fish");
    std::fs::create_dir_all(fish_config.parent().unwrap()).unwrap();
    std::fs::write(&fish_config, "").unwrap();
    let mut working = service.bootstrap().unwrap().working;
    enable(&mut working, ShellId::Fish, &[&fish_config]);
    working.variables.push(Variable::new(
        "QUOTE",
        Operation::Set,
        "it's a\\b $HOME \"x\"\nline2",
    ));
    working
        .variables
        .push(Variable::new("EMPTY", Operation::Set, ""));
    working
        .variables
        .push(Variable::new("PATH", Operation::Prepend, "/a:/b"));
    let plan = plan_for(&service, &working);
    service.apply(&plan).unwrap();
    let env = run_probe(
        ShellId::Fish,
        &environ_services::AppPaths::for_test_home(tmp.path()).generated_path(ShellId::Fish),
        tmp.path(),
    );
    assert_eq!(
        env.get("QUOTE").map(String::as_str),
        Some("it's a\\b $HOME \"x\"\nline2")
    );
    assert_eq!(env.get("EMPTY").map(String::as_str), Some(""));
    assert_eq!(
        env.get("PATH").map(String::as_str),
        Some("/a:/b:/usr/bin:/bin")
    );
}
