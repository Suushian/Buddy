# Buddy

A Dynamic Island for Windows 11: a glass capsule at the top centre of the screen that shows the clock
when nothing is playing and turns into a compact or extended media player while music plays — with the
current track's artwork and its colours in the glass.

Buddy is one native Rust program drawn by the compositor Windows itself uses. No WebView, no Electron,
no background service. Its stack follows [Smooth](https://github.com/fursonek/smooth):
`Windows.UI.Composition` for everything that moves, Direct2D and DirectWrite for everything that is
painted, and the `windows` crate for the Win32 and WinRT surface.

## Project status

- **Latest code commit on `main`:** `b9eb2ed` — *test: loosen spring settle tolerance for critical damping*
  (this document update and `CHANGELOG.md` follow it)
- **Completed phases:** 1 of 8 (workspace, toolchain pin, CI) and 2 of 8 (motion, shapes, core).
- **Next phase:** 3 — `buddy-compose` (compositor glass, painted layers, `--selftest`). Not started.
- **CI:** green on `windows-latest` for `b9eb2ed` — format, clippy, tests and the release build.
- **Repository:** clean working tree, only `main` exists; phase branches are merged and deleted.
- **What runs today:** `buddy-motion`, `buddy-shapes` and `buddy-core` are implemented and tested as
  libraries. The `buddy.exe` entry point only answers `--version` and `--help`; there is no window yet —
  phases 3–7 build it.

See [CHANGELOG.md](CHANGELOG.md) for what each commit added.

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

| Piece | Crate | Depends on | Role | Status |
| --- | --- | --- | --- | --- |
| Motion | `buddy-motion` | none | Interruptible springs and motion tokens | done |
| Shapes | `buddy-shapes` | none | Colours, cover-derived palettes, rectangles | done |
| Core | `buddy-core` | `buddy-shapes` | State machine, layout, hit testing | done |
| Compose | `buddy-compose` | `windows`, `buddy-motion`, `buddy-shapes` | Glass, shadows, text and painted layers on the compositor | planned |
| Platform | `buddy-platform` | `windows` | Media sessions (SMTC), artwork decoding, overlay windows, tray, power | planned |
| Shell | `buddy-shell` | all of the above | State, views, input and the message loop; builds `buddy.exe` | planned |

The first three crates are implemented; `buddy-compose` and `buddy-platform` are still empty stubs and
`buddy-shell` holds only the CLI entry point. The `windows`, `windows-core` and `windows-numerics`
versions are pinned in the workspace manifest (`=0.62.2` for the first two), and `rust-toolchain.toml`
pins Rust 1.90.0.

## Crates

### `buddy-motion`

- `Spring { omega, zeta }` — closed-form position and velocity for underdamped, critically damped and
  overdamped springs (`sample`), plus `settle`, `overshoot` and `period` (`1 / omega`, the value the
  compositor's `SpringAnimation` expects).
- `Animated` — a value driven by a spring that can be interrupted and reversed without a jump, keeping
  its position and velocity (`go`, `set`, `at`, `value`, `settled`, `left`, `target`).
- `Motion { reduced }` — motion tokens for the island: `open`, `close`, `feedback` springs and
  `content_in` / `content_out` fade durations. With `reduced`, springs are `None` (instant jumps) and
  fades have zero duration.

### `buddy-shapes`

- `Color` — straight-alpha RGBA in `0.0..=1.0` with `rgb`, `alpha`, `mix`, `luminance`, `contrast`
  (WCAG), `hsl` / `from_hsl`, `hex` and `parse`.
- `accent(rgba)` — the dominant hue of a cover image, weighted towards vivid mid-tones; `None` for a
  grey or empty image. `vivid` and `readable` keep an accent usable on dark and light glass.
- `Palette` — every colour the glass draws with, derived from the cover accent: text, dim, faint, card,
  track, raised, line, accent, on_accent, tint (top/bottom), solid fallback and rim (top/bottom).
  `Palette::new(dark, accent, strength)` builds it; `Palette::neutral(dark)` is the calm default.
- `Rect` / `rect(x, y, w, h)` — `contains`, `inset`, `inflate`, `offset`, `centered`, `mirror`,
  `overlaps`.

### `buddy-core`

- `View` — the four states (`CompactIdle`, `CompactPlaying`, `ExtendedMedia`, `ExtendedIdle`) with
  `size()`, `radius()`, `extended()`, `media()` and `name()`.
- `State` + `Input` — the state machine: `Media { present, playing }`, `Hover(bool)`, `Click` (pins or
  releases the island) and `OutsideClick` (closes and drops the pin). `State::apply` returns the view.
- `Layout` + `layout(view)` — where artwork, title, artist, wave, progress bar, prev / play-pause / next,
  clock, date, battery and network sit in each view, in logical pixels from the capsule's top-left.
  `hit(x, y)` returns a `Hit` (`Prev`, `PlayPause`, `Next`, `Progress`, `Capsule`) with comfortable
  invisible hit areas, and `seek_fraction(x)` maps a point on the progress bar to `0.0..=1.0`.

## Roadmap

| Phase | Scope | Status |
| --- | --- | --- |
| 1 | Workspace, toolchain pin, CI | done (`f5cdc93`) |
| 2 | `motion`, `shapes`, `core`: springs, cover palettes, state machine, layouts | done (`b9eb2ed`) |
| 3 | `compose`: compositor glass, painted layers, `--selftest` | planned |
| 4 | `platform`: overlay windows, click-through, DPI, tray, single instance | planned |
| 5 | `platform::media`: SMTC worker, controls, artwork decoding | planned |
| 6 | `shell`: the four states wired to real media and the clock | planned |
| 7 | Motion, artwork and polish: springs, hover/click, cover-tinted glass, wave | planned |
| 8 | Release `v0.1.0`: manifest, icon, README, release workflow | planned |

Each phase is developed on a short-lived branch (`feat/phase-N-…` or `chore/…`), merged into `main`
only after CI is green, and the branch is deleted afterwards.

## Build and test

Every full build and test runs on GitHub Actions (`windows-latest`), because the development machine has
no MSVC linker or Windows SDK. Pushing any branch or opening a pull request runs
`.github/workflows/ci.yml`:

- `cargo fmt --all --check`
- `cargo clippy --workspace --all-targets --locked` with `-Dwarnings`
- `cargo test --workspace --locked`
- `cargo build --release --locked -p buddy-shell` with `-Ctarget-feature=+crt-static` (no Visual C++
  runtime needed)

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
