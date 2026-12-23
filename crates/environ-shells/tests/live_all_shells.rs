//! Cross-shell live probe: sources a generated snippet with every adapter in a clean
//! environment and compares the environment exported to `/usr/bin/env -0`.
//!
//! Run with:
//!   REQUIRE_SHELLS=1 cargo test -p environ-shells --features live-shells --test live_all_shells

#![cfg(feature = "live-shells")]

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::Command;

use environ_core::{Operation, Origin, ResolvedVar, ShellId};
use environ_shells::adapter;

fn rv(name: &str, operation: Operation, value: &str) -> ResolvedVar {
    ResolvedVar {
        variable_id: format!("id-{name}"),
        name: name.to_string(),
        operation,
        value: value.to_string(),
        secret: false,
        origin: Origin::Shared,
    }
}

fn require_shells() -> bool {
    std::env::var("REQUIRE_SHELLS").ok().as_deref() == Some("1")
}

/// Resolves the program on the parent's PATH before `env_clear` replaces the child's PATH.
fn find_program(name: &str) -> Option<PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).find_map(|dir| {
        let candidate = if dir.as_os_str().is_empty() {
            PathBuf::from(name)
        } else {
            dir.join(name)
        };
        let meta = std::fs::metadata(&candidate).ok()?;
        if meta.is_file() && meta.permissions().mode() & 0o111 != 0 {
            Some(candidate)
        } else {
            None
        }
    })
}

fn run_probe(shell: ShellId) -> Option<(bool, BTreeMap<String, String>, String)> {
    let tmp = tempfile::tempdir().unwrap();
    let generated = tmp.path().join(shell.generated_filename());
    let value = "it's \"quoted\" $HOME $(id) `x`\nline2";
    let vars = vec![
        rv("ENVIRON_PROBE", Operation::Set, value),
        rv("ENVIRON_EMPTY", Operation::Set, ""),
        rv("PATH", Operation::Prepend, "/opt/x:/opt/y"),
        rv("ENVIRON_LIST", Operation::Append, "/tail"),
        rv("ENVIRON_GONE", Operation::Unset, ""),
    ];
    let snippet = adapter(shell).render_snippet(&vars, "test").unwrap();
    std::fs::write(&generated, &snippet).unwrap();

    let probe = adapter(shell).probe_command(&generated);
    let Some(program) = find_program(&probe.program) else {
        if require_shells() {
            panic!(
                "{} is required for live tests but {} was not found on PATH",
                shell.as_str(),
                probe.program
            );
        }
        return None;
    };
    let output = match Command::new(&program)
        .args(&probe.args)
        .env_clear()
        .env("HOME", tmp.path())
        .env("XDG_CONFIG_HOME", tmp.path().join("config"))
        .env("PATH", "/usr/bin:/bin")
        .env("TERM", "dumb")
        .env("LANG", "C.UTF-8")
        .env("LC_ALL", "C.UTF-8")
        .env("ENVIRON_GONE", "from-parent")
        .output()
    {
        Ok(o) => o,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            if require_shells() {
                panic!(
                    "{} is required for live tests but could not be started: {e}",
                    shell.as_str()
                );
            }
            return None;
        }
        Err(e) => panic!("could not run probe for {}: {e}", shell.as_str()),
    };
    let command = format!("{} {}", probe.program, probe.args.join(" "));
    if !output.status.success() {
        return Some((
            false,
            BTreeMap::new(),
            format!(
                "{} failed: {} ({command})",
                shell.as_str(),
                String::from_utf8_lossy(&output.stderr)
            ),
        ));
    }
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
    Some((true, env, command))
}

#[test]
fn every_shell_round_trips_generated_snippets_in_a_clean_environment() {
    let mut checked = Vec::new();
    for shell in ShellId::ALL {
        let Some((ok, env, command)) = run_probe(shell) else {
            continue;
        };
        assert!(ok, "{command}");
        assert_eq!(
            env.get("ENVIRON_PROBE").map(String::as_str),
            Some("it's \"quoted\" $HOME $(id) `x`\nline2"),
            "Set round-trip failed for {} ({command})",
            shell.as_str()
        );
        assert_eq!(
            env.get("ENVIRON_EMPTY").map(String::as_str),
            Some(""),
            "empty Set failed for {} ({command})",
            shell.as_str()
        );
        // Some shells (e.g. PowerShell) add their own install directory to PATH at startup;
        // the managed prefix must still come first and the inherited entries must remain.
        let path = env.get("PATH").map(String::as_str).unwrap_or("");
        assert!(
            path.starts_with("/opt/x:/opt/y:") && path.ends_with("/usr/bin:/bin"),
            "PATH prepend failed for {}: {path:?} ({command})",
            shell.as_str()
        );
        assert_eq!(
            env.get("ENVIRON_LIST").map(String::as_str),
            Some("/tail"),
            "append to unset variable failed for {} ({command})",
            shell.as_str()
        );
        assert!(
            !env.contains_key("ENVIRON_GONE"),
            "unset failed for {} ({command})",
            shell.as_str()
        );
        checked.push(shell);
    }
    assert!(
        !checked.is_empty(),
        "no shells were available for live tests"
    );
    if require_shells() {
        assert_eq!(
            checked.len(),
            11,
            "all eleven shells must be live-tested: {checked:?}"
        );
    }
}
