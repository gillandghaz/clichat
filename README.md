# Clichat

**A desktop chat app for Claude Code.**

Clichat runs the real `claude` command-line tool in the background and shows
it as a chat you can read, search and navigate. Your settings, `CLAUDE.md`,
memory, MCP servers, plugins and sign-in stay exactly as they are in the
terminal, because it *is* the same Claude Code underneath.

```
┌──────────────────── Clichat (Rust + GPUI) ────────────────────┐
│                                                                │
│  chat window   ◄── JSON events ───  claude -p                  │
│  (messages,                         --input-format stream-json │
│   tool rows,   ─── your messages ─► --output-format stream-json│
│   permission                        --permission-prompt-tool   │
│   cards)                              stdio                    │
└────────────────────────────────────────────────────────────────┘
```

## Features

- Streaming answers with Markdown, code highlighting and a Copy button on every block.
- Tool calls grouped into compact rows; each opens to show the command, diff or output
  in its own scrollable box.
- Permission requests answered inside the chat (allow once, allow for the session, deny).
- Every chat on the machine, including the ones started in the terminal: grouped by date
  or by working folder, starred, renamed, deleted, and searched by title *or* content.
- Folder, permission-mode, model and effort pickers; `@` file mentions and `/` commands;
  attachments by drag and drop.
- Find in chat, a turn index for long chats, export to Markdown, clickable file paths.
- Usage meter for the 5-hour and weekly limits, desktop notifications when Claude
  finishes or needs an answer while the window is in the background.
- Every error explains what happened, why, and how to fix it.
- Light and dark themes (the first launch follows the system).

## Requirements

- Windows 10/11 or Linux (X11 or Wayland).
- [Claude Code](https://code.claude.com/docs/en/setup) installed and signed in.
  Clichat checks for it and tells you if it is missing.

## Install

Download `Clichat-Setup-<version>.exe` from the Releases page and run it. Setup
installs for your account only (no administrator rights), adds a Start menu
entry, and registers an uninstaller in **Settings › Apps**. Uninstalling keeps
your chat history unless you choose otherwise: it belongs to Claude Code and is
shared with the terminal.

## Build from source

You need a recent stable Rust toolchain.

```
cargo run -p clichat            # the app
cargo run -p clichat-setup      # the setup wizard (nothing to install without a payload)
```

On Linux, install the GPUI system libraries first (Debian/Ubuntu names):

```
sudo apt install build-essential pkg-config clang cmake libxkbcommon-dev \
  libxkbcommon-x11-dev libwayland-dev libvulkan-dev mesa-vulkan-drivers \
  libx11-xcb-dev libxcb1-dev libfontconfig-dev libfreetype-dev libssl-dev libzstd-dev
```

To build the setup file people download:

```
powershell -File scripts/package.ps1   # Windows → dist/Clichat-Setup-<version>.exe
sh scripts/package.sh                  # Linux   → dist/clichat-setup-<version>-linux-x86_64
```

### Layout

| Crate | What it holds |
| --- | --- |
| `crates/core` (`clichat-core`) | Everything without a UI: talking to the CLI, the conversation model, chat history, settings, error explanations, platform differences. Unit-tested. |
| `crates/app` (`clichat`) | The window, built with GPUI (the UI framework from the Zed editor) through GPUI Kit. |
| `crates/setup` (`clichat-setup`) | The installer and uninstaller (one program). |

## License

Clichat is source-available under the [PolyForm Strict License 1.0.0](LICENSE.md):
you may use it for any noncommercial purpose, but not distribute it or make
changes or new works based on it.

**No AI training.** The source code in this repository may not be used to train,
fine-tune or evaluate machine-learning models, or be included in datasets for
that purpose.

Third-party components keep their own licenses; see
[THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).

Clichat is an independent project. It is not made by, affiliated with, or
endorsed by Anthropic. "Claude" and "Claude Code" are trademarks of Anthropic.
