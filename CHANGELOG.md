# Changelog

All notable changes to this project are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow
[Semantic Versioning](https://semver.org/).

## [Unreleased]

## [0.2.5] - 2027-04-16

### Fixed

- Windows: a white strip no longer stays at the bottom of the window when it is
  restored from minimized after the screen's work area changed meanwhile (for
  example when the taskbar started auto-hiding). The fix is a one-line patch to
  GPUI's Windows platform crate, kept in `third_party/`.

## [0.2.4] - 2027-04-13

### Fixed

- Esc while Claude is idle now pauses auto-continue and cancels an automatic
  continue that is counting down. It used to do nothing unless Claude was
  working.

## [0.2.3] - 2027-04-11

### Added

- "auto-continue on (esc to pause)" next to the background-task line, like the
  terminal's mode notes, and a "Continue automatically" switch in Settings.
  Esc pauses it until you send your next message.
- A note in the chat when a background shell or agent finishes, fails or stops.
- **Settings › Check for updates** checks on demand, with a spinner, then
  offers **Update** and **Not now**.

### Changed

- Update checks happen once each time Clichat opens; the switch to turn them
  off is gone.
- **Update** now downloads and checks the new version while you keep working,
  then asks you to restart: **Restart now**, or close the notice and restart
  later from Settings.
- Shorter descriptions in Settings.

### Fixed

- When Claude Code starts working by itself (for instance after a background
  shell finishes), Clichat now shows it as a normal turn, with the status line,
  stopwatch and Esc to stop. Its status used to appear next to the Effort chip.
- The Settings popup stays inside the window and scrolls on short windows.

## [0.2.2] - 2027-04-07

### Fixed

- A message sent with Ctrl+Enter now joins the chat when Claude actually reads
  it (shown as "Sent" until then), so the replies under it are its replies.
  Before, it appeared where it was typed, above the answer Claude was still
  writing to the previous message, which looked like a doubled reply.

- Clichat now continues by itself after a usage limit resets. It didn't
  recognise the current wording ("You've hit your 5-hour limit · resets
  5:10pm"), couldn't read that reset time, and only planned to continue when
  the CLI marked the turn as failed. When no reset time can be read, it now
  looks again every 15 minutes.
- If the Claude Code process stops mid-turn (for example when the connection
  drops), Clichat now plans to continue as it does for other connection
  problems.

### Changed

- The status line and the rows under it sit a little higher above the message
  box.

## [0.2.1] - 2027-04-03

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
- Keeps going like the terminal: the CLI's own retries show a countdown, and
  after a connection or server failure Clichat continues by itself (after 10 s,
  then longer), or when a usage limit resets. "Continue now", "Cancel" and Esc
  are always there; stopping Claude yourself plans nothing.
- Updates: Clichat offers a newer version in a banner (Update, What's new, Skip
  this version), downloads it only when you press Update, checks its size and
  SHA-256 against the release, installs it and reopens. It can be turned off in
  Settings.
- Setup verifies everything it writes against SHA-256 checksums, records them,
  and repairs an existing installation whose files are missing or damaged.

### Fixed

- Windows: Clichat and its setup no longer need the Visual C++ Redistributable
  (`VCRUNTIME140.dll`) on a fresh system.
- Linux: the setup file is built for glibc 2.35, so it also runs on Ubuntu 22.04
  and Debian 12.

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

[Unreleased]: https://github.com/gillandghaz/clichat/compare/v0.2.5...HEAD
[0.2.5]: https://github.com/gillandghaz/clichat/compare/v0.2.4...v0.2.5
[0.2.4]: https://github.com/gillandghaz/clichat/compare/v0.2.3...v0.2.4
[0.2.3]: https://github.com/gillandghaz/clichat/compare/v0.2.2...v0.2.3
[0.2.2]: https://github.com/gillandghaz/clichat/compare/v0.2.1...v0.2.2
[0.2.1]: https://github.com/gillandghaz/clichat/compare/v0.2.0...v0.2.1
[0.2.0]: https://github.com/gillandghaz/clichat/releases/tag/v0.2.0
