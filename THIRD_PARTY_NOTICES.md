# Third-party notices

Clichat itself is licensed under the PolyForm Strict License 1.0.0 (see
LICENSE.md). It includes or links the following third-party components, which
remain under their own licenses.

## Fonts (embedded)

| Font | License | File |
| --- | --- | --- |
| Atkinson Hyperlegible Next | SIL Open Font License 1.1 | `crates/app/assets/fonts/OFL-Atkinson.txt` |
| JetBrains Mono | SIL Open Font License 1.1 | `crates/app/assets/fonts/OFL-JetBrainsMono.txt` |

## Main libraries

| Library | License |
| --- | --- |
| GPUI | Apache-2.0 |
| GPUI Kit / GPUI Component | Apache-2.0 |
| notify-rust | MIT OR Apache-2.0 |
| mimalloc (Rust bindings) | MIT |
| jiff | Unlicense OR MIT |
| serde, serde_json | MIT OR Apache-2.0 |
| winreg | MIT |
| mslnk | MIT |
| miniz_oxide | MIT OR Zlib OR Apache-2.0 |

The complete list of Rust dependencies and their licenses can be produced with
`cargo deny list` or `cargo metadata`; CI checks that every dependency uses a
license allowed in `deny.toml`.

The Apache License 2.0 is available at <https://www.apache.org/licenses/LICENSE-2.0>,
the MIT License at <https://opensource.org/license/mit>.
