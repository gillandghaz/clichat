# Contributing

Thanks for helping with Clichat! Bug reports, ideas, documentation fixes and
code are all welcome.

## Before you start

- **Bugs**: open an issue with the bug form: what you did, what you expected,
  what happened, your OS and your `claude --version`.
- **Features**: open an issue with the feature form first, starting from the
  problem it solves, so we can agree on the approach before you write code.
- **Security issues**: report them privately, as described in
  [SECURITY.md](SECURITY.md), never in a public issue.

## Making a change

1. Fork the repository and create a branch named after the change
   (`feat/…`, `fix/…`, `docs/…`).
2. Keep each crate's role: `core` has no UI and holds the logic and its tests,
   `app` draws the window, `setup` installs and uninstalls.
3. Follow the house rules:
   - every user-facing error says what happened, why, and how to fix it;
   - UI text, comments and docs are in English;
   - new files start with the SPDX and copyright header used everywhere else.
4. Check your work:

   ```sh
   cargo fmt --all
   cargo clippy --workspace --all-targets -- -D warnings
   cargo test --workspace
   ```

5. Commit with [Conventional Commits](https://www.conventionalcommits.org/)
   (`feat(app): add turn index`, `fix(core): …`) and sign off each commit
   (see below).
6. Open a pull request with the template filled in. CI must pass: formatting,
   Clippy, tests on Windows and Linux, and `cargo-deny` (licenses and security
   advisories). CodeQL code scanning runs too once it is enabled for the
   repository. The code owner reviews every pull request.

## Sign-off (Developer Certificate of Origin)

Clichat uses the [Developer Certificate of Origin](https://developercertificate.org/)
instead of a contributor agreement. By adding a `Signed-off-by` line to a
commit, you state that you wrote the change, or otherwise have the right to
submit it, under the project's license. Git adds the line for you:

```sh
git commit -s -m "fix(core): read titles from older sessions"
```

Use your real name or your GitHub username, and an email address you control
(GitHub's `noreply` address is fine).

## License of contributions

Clichat is licensed under the GNU General Public License, version 3 or later
([LICENSE](LICENSE)). Your contributions are licensed the same way, and you keep
the copyright on what you write. By contributing you agree to the
[code of conduct](CODE_OF_CONDUCT.md).
