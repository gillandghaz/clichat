# Clichat

[![CI](https://github.com/gillandghaz/clichat/actions/workflows/ci.yml/badge.svg)](https://github.com/gillandghaz/clichat/actions/workflows/ci.yml)
[![License: GPL-3.0-or-later](https://img.shields.io/badge/license-GPL--3.0--or--later-blue)](LICENSE)
![Platforms: Windows and Linux](https://img.shields.io/badge/platforms-Windows%20%7C%20Linux-lightgrey)

**A desktop chat app for Claude Code.**

Clichat runs the real `claude` command-line tool in the background and shows it
as a chat you can read, search and navigate. Your settings, `CLAUDE.md`, memory,
MCP servers, plugins and sign-in stay exactly as they are in the terminal,
because it *is* the same Claude Code underneath.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/chat-dark.png">
  <img src="docs/screenshots/chat-light.png" alt="Clichat showing a chat in which Claude adds a --json flag to a command-line tool: tool rows for Read, Edit and Bash, a JSON code block with a Copy button, the chat history grouped by date in the sidebar, and the usage meter under the message box." width="900">
</picture>

## How it works

```
 ┌───────────────────────┐   your messages (JSON)    ┌───────────────────────────────┐
 │ Clichat window        │ ────────────────────────> │ claude -p                     │
 │ messages, tool rows,  │                           │   --input-format  stream-json │
 │ permission cards      │ <──────────────────────── │   --output-format stream-json │
 └───────────────────────┘   events, one per line    └───────────────────────────────┘
```

Clichat starts `claude` as a hidden child process and talks to it over
stream-json. It never calls the Claude API itself and sends nothing anywhere on
its own.

## Features

**Reading**

- Streaming answers with Markdown, syntax highlighting and a Copy button on every code block.
- Tool calls grouped into compact rows; each opens to show the command, the edit or the output in its own scrollable box.
- Find in chat, a turn index for jumping through long chats, export to Markdown and clickable file paths.

**Working**

- A live status line while Claude works, like the terminal's: what it is doing (thinking, writing, running a tool), for how long, and how many tokens so far; tool rows appear as soon as a call starts, with a stopwatch.
- Keep typing while Claude works: **Enter** queues the message for when it finishes, **Ctrl+Enter** gives it to Claude at its next step.
- Permission requests answered inside the chat: allow once, allow for the session, or deny.
- Folder, permission-mode, model and effort pickers; `@` to mention files, `/` for commands; attachments by drag and drop.
- A usage meter for the 5-hour and weekly limits, and desktop notifications when Claude finishes or needs an answer while the window is in the background.

**History**

- Every chat on the machine, including the ones started in the terminal.
- Grouped by date (Today, Yesterday, Last week, Last 30 days, Older) or by working folder; star, rename, delete, and search by title *or* content.

**Everywhere**

- Every error says what happened, why, and how to fix it.
- Light and dark themes; the first launch follows the system.

## Requirements

- Windows 10 or 11 (64-bit), or 64-bit Linux with X11 or Wayland and glibc 2.35 or
  newer (Ubuntu 22.04, Debian 12, Fedora 36 and later). Nothing else to install:
  the setup file carries everything Clichat needs.
- [Claude Code](https://code.claude.com/docs/en/setup), installed and signed in. Clichat checks for it and explains what to do if it is missing.

## Install

[![Download for Windows](https://img.shields.io/badge/Download-Windows-2b5797?style=for-the-badge)](https://github.com/gillandghaz/clichat/releases/latest/download/Clichat-Setup.exe)
[![Download for Linux](https://img.shields.io/badge/Download-Linux-E95420?style=for-the-badge)](https://github.com/gillandghaz/clichat/releases/latest/download/clichat-setup-linux-x86_64)

The buttons always fetch the latest version. Older versions and release notes
are on the [Releases](../../releases) page.

<img src="docs/screenshots/setup.png" alt="The Clichat setup wizard: steps on the left, and a welcome page confirming that Claude Code was found." width="560">

**Windows**: run `Clichat-Setup.exe`. It installs for your account only,
without administrator rights, adds a Start menu entry (and a desktop shortcut
if you want one) and registers an uninstaller in **Settings › Apps**.

> [!NOTE]
> The setup file is not code-signed, so Windows SmartScreen may say
> *"Windows protected your PC"* and show *Unknown publisher*. If you downloaded
> it from this repository, choose **More info**, then **Run anyway**.

**Linux**: make the file executable and run it:

```sh
chmod +x clichat-setup-linux-x86_64
./clichat-setup-linux-x86_64
```

It installs to `~/.local/opt/clichat`, adds a menu entry, and links a `clichat`
command into `~/.local/bin`.

Running setup again updates Clichat in place and keeps your choices. If any step
fails, everything it changed is undone. Setup checks every file it writes against
its SHA-256, and when Clichat is already installed it checks those files first and
repairs any that are missing or damaged.

### Updates

Each time Clichat opens it asks GitHub for a newer version and, if there is one,
shows a banner: **Update**, **What's new** or **Skip this version**. To check
again later, press **Settings › Check for updates**. Nothing is downloaded until
you press Update. The download is checked against the release's size and
SHA-256 while you keep working; then Clichat asks you to restart. Press
**Restart now**, or close the notice and restart from Settings when it suits
you. Clichat reopens on the new version.

**Checking the download** (optional): every release lists the SHA-256 of each
file in `SHA256SUMS.txt`. Compare it with yours:

```sh
certutil -hashfile Clichat-Setup.exe SHA256        # Windows
sha256sum clichat-setup-linux-x86_64               # Linux
```

### Uninstall

Use **Settings › Apps › Clichat** on Windows, or run `~/.local/opt/clichat/uninstall`
on Linux. Your chat history is kept unless you tick the box to delete it: it
belongs to Claude Code and is shared with the terminal.

## Build from source

You need a recent stable Rust toolchain. On Linux, install the libraries GPUI
needs first (Debian and Ubuntu package names):

```sh
sudo apt install build-essential pkg-config clang cmake libxkbcommon-dev \
  libxkbcommon-x11-dev libwayland-dev libvulkan-dev mesa-vulkan-drivers \
  libx11-xcb-dev libxcb1-dev libfontconfig-dev libfreetype-dev libssl-dev libzstd-dev
```

Then:

```sh
cargo run -p clichat           # the app
cargo test --workspace         # the tests
```

To build the setup file people download:

```sh
powershell -File scripts/package.ps1   # Windows: dist/Clichat-Setup-<version>.exe
sh scripts/package.sh                  # Linux:   dist/clichat-setup-<version>-linux-x86_64
```

### Project layout

| Path | What it holds |
| --- | --- |
| `crates/core` (`clichat-core`) | Everything without a UI: the CLI process, the conversation model, chat history, settings, sign-in, usage, error explanations and platform differences. Unit-tested. |
| `crates/app` (`clichat`) | The window, built with GPUI (the UI framework of the Zed editor) through GPUI Kit. |
| `crates/setup` (`clichat-setup`) | The installer and uninstaller, one program. |
| `scripts/` | Packaging for Windows and Linux. |

## Contributing and security

Contributions are welcome: bug reports, ideas and pull requests. See
[CONTRIBUTING.md](CONTRIBUTING.md) for how to get started, and
[SECURITY.md](SECURITY.md) for reporting a vulnerability privately. Changes are
listed in [CHANGELOG.md](CHANGELOG.md).

## License

Copyright (C) 2026 gillandghaz and Clichat contributors.

Clichat is free software: you can redistribute it and/or modify it under the
terms of the [GNU General Public License](LICENSE) as published by the Free
Software Foundation, either version 3 of the License, or (at your option) any
later version. It is distributed in the hope that it will be useful, but
WITHOUT ANY WARRANTY; see the license for details.

In short: you may use, study, change and share Clichat, including for
commercial purposes. If you share it, changed or not, you must keep the
copyright and license notices, mark your changes, and share the source under
the same license.

Third-party components keep their own licenses; see
[THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).

### Name and logo

The license covers the code, not the name. Under section 7(e) of the GPL, the
name "Clichat" and its logo are not licensed for use by modified versions: if
you distribute a changed version, give it a different name and icon so people
can tell it apart from the original. Saying that your version is *based on
Clichat* is welcome.

Clichat is an independent project. It is not made by, affiliated with, or
endorsed by Anthropic. "Claude" and "Claude Code" are trademarks of Anthropic.
