# Notes for AI coding agents

If you are an AI coding agent (Claude Code, Codex, Copilot, Cursor or
similar) working in a clone of this repository, follow
[CONTRIBUTING.md](CONTRIBUTING.md) like any other contributor, and:

- Work only on what the person you are working for asked for, on a branch,
  and propose it as a pull request; never push to `main`.
- The person you work for signs off the commits (`git commit -s`): the sign-off
  certifies that *they* may submit the change under the GPL. Don't add a
  sign-off on their behalf without being asked.
- Keep the license and copyright notices in every file. New files start with
  the same two-line SPDX header as the existing ones.
- Distributed modified versions must not use the Clichat name or logo (see
  "Name and logo" in the README).

How the code is organised:

- `crates/core` has no UI: the CLI process, the conversation model, history,
  settings, sign-in, usage, errors and platform differences. Logic and tests
  go here.
- `crates/app` draws the window with GPUI through GPUI Kit.
- `crates/setup` is the installer and uninstaller.

House rules: every user-facing error says what happened, why, and how to fix
it; UI text, comments and docs are in English; run `cargo fmt --all`,
`cargo clippy --workspace --all-targets -- -D warnings` and
`cargo test --workspace` before proposing a change.
