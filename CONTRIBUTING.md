# Contributing

Thanks for your interest in Clichat. Because of its license (PolyForm Strict
1.0.0) the project does not accept code changes made in forks; the best ways to
help are:

- **Report a bug** with the bug template: what you did, what you expected, what
  happened, your OS and your `claude --version`.
- **Suggest a feature** with the feature template, starting from the problem it
  solves.
- **Report a security issue** privately, as described in [SECURITY.md](SECURITY.md).

## How changes land (maintainers)

1. Work on a branch named after the change (`feat/…`, `fix/…`, `docs/…`).
2. Commit with [Conventional Commits](https://www.conventionalcommits.org/)
   (`feat(app): add turn index`, `fix(core): …`).
3. Open a pull request with the template filled in. CI must pass: formatting,
   Clippy, tests on Windows and Linux, and `cargo-deny` (licenses and security
   advisories). CodeQL code scanning runs too once it is enabled for the
   repository.
4. The code owner reviews it; `main` only moves by fast-forward.

Before pushing:

```
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

All UI text, comments and documentation are in English.
