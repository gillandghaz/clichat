# Patched dependencies

Copies of upstream crates with small fixes Clichat needs before they are
fixed upstream. `Cargo.toml` points at them with `[patch.crates-io]`. Each
keeps its own license file; every change is marked with a
`Clichat patch:` comment.

| Crate | Version | License | Fix |
| --- | --- | --- | --- |
| [`gpui_platform_windows`](https://github.com/zed-industries/gpui) | 0.3.0 | Apache-2.0 | `src/events.rs`: resize the renderer when a window is restored from minimized. If the window's size changed meanwhile (for example the taskbar started auto-hiding under a maximized window), the old code kept the swap chain at the previous size and left a white strip at the bottom. |

To update a crate, copy the new version from the registry over its folder,
re-apply the marked changes, or drop the folder and the `[patch.crates-io]`
line once upstream has the fix.
