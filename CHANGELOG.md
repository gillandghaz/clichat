# Changelog

All notable changes to this project are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow
[Semantic Versioning](https://semver.org/).

## [Unreleased]

### Added

- A live status line while Claude works, like the terminal's: what it is doing
  (thinking, writing, running a tool and its command), for how long, and how
  many output tokens so far. The turn summary now includes the token count.
- Tool rows appear as soon as Claude starts a tool call, with a stopwatch while
  the tool runs.
- Shells and agents left running in the background are counted in the status
  line, and after the turn as "2 shells still running", until they finish.
- Keep typing while Claude works: Enter queues the message and sends it when
  Claude finishes; Ctrl+Enter (or "Send now" on a queued message) gives it to
  Claude at its next step, as the terminal does.

## [0.2.0] - 2027-03-24

First public release: a native desktop chat app for Claude Code, written in
Rust with GPUI, for Windows and Linux.

### Added

- Chat window for the Claude Code CLI: streaming answers, grouped tool rows with
  scrollable output, permission cards, and error cards that explain what
  happened, why, and how to fix it.
- Chat history from `~/.claude/projects`, including chats started in the
  terminal, grouped by date or working folder, with star, rename, delete and
  full-text search.
- Folder, permission-mode, model and effort pickers; `@` and `/` menus;
  attachments by drag and drop.
- Find in chat, turn index, Markdown export, clickable file paths.
- Usage meter for the 5-hour and weekly limits, and desktop notifications.
- Light and dark themes.
- Setup wizard and uninstaller: per-user install without administrator rights,
  Start menu and desktop shortcuts or a Linux menu entry and `clichat` command,
  a Settings › Apps entry on Windows, and rollback if a step fails.
- Download buttons in the README that always fetch the latest setup file, and
  a `SHA256SUMS.txt` with every release to check the downloads.

### Licensing

- Clichat is free software under the GNU General Public License, version 3 or
  later. Contributions are welcome; see CONTRIBUTING.md.

[Unreleased]: https://github.com/gillandghaz/clichat/compare/v0.2.0...HEAD
[0.2.0]: https://github.com/gillandghaz/clichat/releases/tag/v0.2.0
