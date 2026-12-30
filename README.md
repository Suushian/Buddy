# Buddy

A Dynamic Island for Windows 11: a glass capsule at the top centre of the screen that shows the clock
when nothing is playing and turns into a compact or extended media player while music plays — with the
current track's artwork and its colours in the glass.

Buddy is one native Rust program drawn by the compositor Windows itself uses. No WebView, no Electron,
no background service. Its stack follows [Smooth](https://github.com/fursonek/smooth):
`Windows.UI.Composition` for everything that moves, Direct2D and DirectWrite for everything that is
painted, and the `windows` crate for the Win32 and WinRT surface.

## States

| State | Logical size | Content |
| --- | --- | --- |
| Compact — idle | `120×36` | The clock (`HH:MM`, 24-hour), drawn when the minute changes |
| Compact — playing | `~248×36` | Animated wave and the track title |
| Extended — media | `~320×150` | Artwork, title and artist, wave, progress bar with times, previous / play-pause / next |
| Extended — idle | `~320×120` | Clock and date, battery and network chips |

Hovering with intent (about 80 ms) or clicking opens the island; clicking outside closes it. Nothing
takes focus, nothing appears in the taskbar or Alt+Tab, and clicks outside the capsule go through to
whatever is underneath.

## Stack

| Piece | Crate | Role |
| --- | --- | --- |
| `buddy-motion` | none | Interruptible springs and motion tokens |
| `buddy-shapes` | none | Colours, cover-derived palettes, rectangles |
| `buddy-compose` | `windows`, `buddy-motion`, `buddy-shapes` | Glass, shadows, text and painted layers on the compositor |
| `buddy-core` | `buddy-shapes` | State machine, layout and other logic without Windows |
| `buddy-platform` | `windows` | Media sessions (SMTC), artwork decoding, overlay windows, tray, power |
| `buddy-shell` | all of the above | State, views, input and the message loop; builds `buddy.exe` |

The `windows`, `windows-core` and `windows-numerics` versions are pinned in the workspace manifest
(`=0.62.2` for the first two), and `rust-toolchain.toml` pins Rust 1.90.0.

## Roadmap

| Phase | Scope | Status |
| --- | --- | --- |
| 1 | Workspace, toolchain pin, CI | done |
| 2 | `motion`, `shapes`, `core`: springs, cover palettes, state machine | done |
| 3 | `compose`: compositor glass, painted layers, `--selftest` | planned |
| 4 | `platform`: overlay windows, click-through, DPI, tray, single instance | planned |
| 5 | `platform::media`: SMTC worker, controls, artwork decoding | planned |
| 6 | `shell`: the four states wired to real media and the clock | planned |
| 7 | Motion, artwork and polish: springs, hover/click, cover-tinted glass, wave | planned |
| 8 | Release `v0.1.0`: manifest, icon, README, release workflow | planned |

## Build and test

Every build and test runs on GitHub Actions (`windows-latest`), because the development machine has
no local Rust or MSVC toolchain. Pushing a branch runs `.github/workflows/ci.yml`:

- `cargo fmt --all --check`
- `cargo clippy --workspace --all-targets --locked`
- `cargo test --workspace --locked`
- `cargo build --release --locked -p buddy-shell` (static CRT, no Visual C++ runtime needed)

The release executable is uploaded as the `buddy-windows-x64` artifact of each run. On a machine with
Rust 1.90+ and the MSVC build tools the same commands work locally.

```sh
cargo test --workspace
cargo build --release -p buddy-shell
target/release/buddy.exe --version
```

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or [MIT license](LICENSE-MIT)
at your option.

Buddy is an independent implementation. [Smooth](https://github.com/fursonek/smooth) is its
architectural reference; no GPL-licensed Smooth code is used.
