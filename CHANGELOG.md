# Changelog

All notable changes to this project are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow
[Semantic Versioning](https://semver.org/).

## [Unreleased]

### Added

- Download buttons in the README that always fetch the latest setup file, and
  a `SHA256SUMS.txt` with every release to check the downloads.

### Changed

- Clichat is now free software under the GNU General Public License, version 3
  or later (previously the PolyForm Strict License 1.0.0). Contributions are
  welcome; see CONTRIBUTING.md.
- The setup wizard shows the license as information instead of asking you to
  accept it, as the GPL does not need to be accepted to run the program.

### Fixed

- Help buttons on error cards open the current Claude Code setup, billing and
  status pages instead of addresses that only redirect there.

## [0.2.0]

First native release: Clichat rewritten in Rust with GPUI.

### Added

- Chat window for the Claude Code CLI: streaming answers, grouped tool rows with
  scrollable output, permission cards, explained error cards and banners.
- Chat history from `~/.claude/projects`, grouped by date or working folder, with
  star, rename, delete and full-text search.
- Folder, permission-mode, model and effort pickers; `@` and `/` menus; attachments.
- Find in chat, turn index, Markdown export, clickable file paths.
- Usage meter and desktop notifications.
- Light and dark themes.
- Setup wizard and uninstaller (per-user install, Start menu and desktop shortcuts,
  Settings › Apps entry, rollback on failure).
