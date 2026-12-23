## Summary

<!-- What does this PR change and why? Link related issues with "Closes #123". -->

## Type of change

- [ ] Bug fix
- [ ] Feature / enhancement
- [ ] New or updated shell adapter
- [ ] Documentation / packaging / CI
- [ ] Refactor with no user-visible behaviour change

## Verification

<!-- List the exact commands you ran and their results. Do not claim checks you did not run. -->

```text
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p environ-core --lib
REQUIRE_SHELLS=1 cargo test -p environ-shells --features live-shells -- --test-threads=1
cargo test -p environ-services -- --test-threads=1
cargo test -p environ-app --features test-support ui_tests
```

## Safety checklist

- [ ] Tests and demos use temporary HOME/XDG directories; no real user dotfiles were touched.
- [ ] No secrets, tokens, or real environment values are included in code, tests, logs, or this PR.
- [ ] User values are quoted by the shell adapter; live-shell tests cover any changed shell syntax.
- [ ] Restart now still only opens a fresh terminal window via fixed argv and never signals/closes/injects into existing terminals.
- [ ] `PLAN.md` and docs (`README.md`, `docs/shell-matrix.md`, `docs/safety-model.md`, `CHANGELOG.md`) are updated when behaviour, coverage, or dependencies change.
