# Buddy

A Dynamic Island for Windows 11: a glass capsule at the top centre of the screen that shows the clock
when nothing is playing and turns into a compact or extended media player while music plays — with the
current track's artwork and its colours in the glass.

Buddy is one native Rust program drawn by the compositor Windows itself uses. No WebView, no Electron,
no background service. Its stack follows [Smooth](https://github.com/fursonek/smooth):
`Windows.UI.Composition` for everything that moves, Direct2D and DirectWrite for everything that is
painted, and the `windows` crate for the Win32 and WinRT surface.

## Project status

- **Latest code commit on `main`:** `1ec83e6` — *feat: add the media worker with SMTC sessions,
  transport controls and artwork decoding* (this document update and `CHANGELOG.md` follow it)
- **Completed phases:** 1 of 8 (workspace, toolchain pin, CI), 2 of 8 (motion, shapes, core),
  3 of 8 (compose: compositor glass, painted layers, `--selftest`, `--demo-glass`),
  4 of 8 (platform: overlay window, click-through, DPI, tray, single instance, `--demo-overlay`) and
  5 of 8 (platform::media: SMTC worker, transport controls, artwork decoding).
- **Next phase:** 6 — `shell`: the four states wired to real media and the clock. Not started.
- **CI:** green on `windows-latest` for `1ec83e6` — format, clippy, tests, `buddy --selftest` (config,
  platform and media checks) and the release build.
- **Repository:** clean working tree, only `main` exists; phase branches are merged and deleted.
- **What runs today:** `buddy-motion`, `buddy-shapes`, `buddy-core`, `buddy-compose` and
  `buddy-platform` are implemented and tested as libraries. `buddy.exe --selftest` checks offscreen
  painting, the compositor glass and surface, DPI awareness, the primary monitor, single instance, the
  overlay window styles/hit area/click-through, the SMTC session manager and the tray icon;
  `buddy.exe --demo-glass` opens a small window with the glass, shadow, painted text/artwork and wave;
  `buddy.exe --demo-overlay` opens the real overlay preview with the capsule, hover/click expansion,
  outside-click closing, the tray menu and the single-instance guard. The island itself with real media
  arrives in phases 6–7.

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
| Compose | `buddy-compose` | `windows`, `windows-core`, `windows-numerics`, `buddy-motion`, `buddy-shapes` | Glass, shadows, text and painted layers on the compositor | done |
| Platform | `buddy-platform` | `windows` | Overlay windows, DPI, tray, single instance, media sessions and artwork | done |
| Shell | `buddy-shell` | all of the above | State, views, input and the message loop; builds `buddy.exe` | in progress |

The first five crates are implemented; `buddy-shell` holds the CLI entry point and the phase 3/4
demos, while the four-state island itself arrives in phases 6–7. The `windows`, `windows-core` and
`windows-numerics` versions are pinned in the workspace manifest (`=0.62.2` for the first two), and
`rust-toolchain.toml` pins Rust 1.90.0.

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

### `buddy-compose`

- `Gfx` — one per UI thread: creates the compositor, the Direct2D factory and a WARP-first D3D11 device
  (hardware as fallback), the `CompositionGraphicsDevice`, and owns the thread's dispatcher queue.
  `recover()` rebuilds the rendering device after a driver reset and returns whether surfaces must be
  repainted; `trim()` returns cached video memory when nothing is visible. `offscreen(w, h, scale, draw)`
  paints premultiplied BGRA pixels into memory without a window.
- `Layer` + `Gfx::layer()` — a sprite visual backed by a compositor surface that is painted through
  `Painter`; the surface is recreated only when its pixel size changes, `stretch()` lets it scale with
  its visual and `stale()` tells whether the device generation changed since the last paint.
- `Painter` — drawing in logical pixels: `fill`, `stroke`, `circle`, `ring`, `line`, `polygon`,
  `polyline`, `triangle`, `text`, `image` (rounded-corner bitmap mask) and `wave` (rounded bars).
  `set_mirrored` / `physical` support right-to-left layouts; `Shared` caches DirectWrite formats, rounded
  stroke styles and text measurements; `TextStyle { size, weight, align, color }`; `Bitmap::new(w, h, bgra)`
  uploads a cover image once per device generation.
- `Glass` — backdrop, tint, rim, shadow and content that all follow one shape. The shape is five scalars
  (`x`, `y`, `w`, `h`, `r`) in a compositor property set; geometric clip, backdrop, tint, rim, shadow and
  content are expression animations of those numbers, so nothing can drift apart. `GlassStyle::new(gfx,
  backdrop, scale, strength)` bakes the soft shadow texture into a nine-grid brush; `Backdrop` is `Live`
  (host backdrop blur), `Wallpaper(brush)` or `Solid` (transparency effects off). `style(&style,
  &palette)` applies the cover-derived palette, `set_shape` / `move_to(shape, Some(spring))` drive the
  five numbers with the phase-2 springs, `settle` re-asserts settled values, and `shape(now)`, `target()`,
  `settled(now)`, `left(now)`, `show()` / `hide()` / `set_opacity()` read and control it. `content` is
  clipped to the capsule; `above` sits above the rim unclipped.
- `selftest::run()` — `buddy --selftest`: initialises COM, builds `Gfx`, paints an offscreen capsule,
  text/wave and rounded bitmap, paints a compositor surface layer and builds styled glass with a
  property set and a spring; returns the names of the checks that passed.
- `demo::demo_glass()` — `buddy --demo-glass`: a topmost popup window with the glass over the desktop,
  example artwork, title/artist, wave, progress bar and transport controls; click or Esc closes it.

### `buddy-platform`

- `dpi` — `enable_per_monitor_v2()` (idempotent), `scale_of(dpi)` (96 DPI = `1.0`), `scale_for_window`,
  `scale_for_monitor`, `to_pixels(logical, scale)`.
- `screen` — `Bounds { x, y, width, height }` in physical pixels with `right`, `bottom`, `centered_x`
  and `contains`; `Monitor { bounds, work, dpi }` with `scale()`; `primary_monitor()` and
  `monitor_from_window(hwnd)`.
- `Overlay` — the transparent island window: topmost popup with `WS_EX_NOACTIVATE`,
  `WS_EX_TOOLWINDOW`, `WS_EX_TOPMOST` and `WS_EX_NOREDIRECTIONBITMAP`, centred at the top of the
  primary monitor's work area (`OverlayOptions { width, height, margin_top }` in logical pixels).
  `set_hit_area(HitArea { x, y, w, h, radius })` installs a rounded window region in physical pixels so
  only the capsule receives mouse input and everything around it clicks through; `show()` shows without
  activating or taking focus; `hide()`; `hwnd()`, `scale()`, `bounds()`, `hit_area()`, `is_visible()`.
  `set_extended(true)` installs a low-level mouse hook that reports clicks outside the capsule as
  `OverlayEvent::OutsideClick` without swallowing them. `poll()` returns `Hover(bool)` after the pointer
  rests on the capsule for about 80 ms (and `false` on leave), `Click`, `OutsideClick` and
  `ScaleChanged(scale)`; `WM_DPICHANGED` re-centres and resizes the window, renews the region and
  reports the new scale.
- `Tray` — notification-area icon with a `Show Buddy` / `Quit Buddy` menu. `poll()` returns
  `TrayEvent::Activate` (icon click) or `TrayEvent::Command(TrayCommand::Show | Quit)`; the icon is
  re-added when Explorer restarts (`TaskbarCreated`) and removed on drop.
- `Instance` — named-mutex single-instance guard: `Instance::acquire()` returns `None` when another
  Buddy already owns it; dropping it releases the mutex.
- `media` — the SMTC worker. `Media::start()` runs a dedicated MTA worker thread that acquires the
  `GlobalSystemMediaTransportControlsSessionManager`, follows the current session and subscribes to
  session and manager change events plus a 500 ms timeline tick. `poll()` returns deduplicated
  `Update { track, at }` snapshots; `send(Command)` drives `Play`, `Pause`, `Toggle`, `Next`,
  `Previous` and `Seek(milliseconds)`; dropping the handle stops the worker. `Track` carries title,
  artist (falling back to album artist), album, source app ID, playing state, transport capabilities,
  position and duration, and `artwork: Option<Arc<Artwork>>`. `Update::position_ms(now)` advances the
  position locally while playing. `Artwork { width, height, bgra }` stores premultiplied BGRA8 cover
  art decoded through WIC (`BitmapDecoder`) and scaled down to at most 256 px, with `rgba()` for
  palette extraction.
- `selftest::run()` — `buddy --selftest` checks DPI awareness, the primary monitor, the single-instance
  mutex, the overlay window styles/hit area/show/hide/hook, the SMTC session manager and the tray icon.

### `buddy-shell`

- `buddy --demo-overlay` — a working preview of the overlay: a compact clock capsule that expands on
  hover or click with the phase-2 springs, closes when the pointer leaves or a click lands outside,
  repaints and renews its hit area on DPI change, and exits from the tray menu; a second launch reports
  that Buddy is already running.

## Roadmap

| Phase | Scope | Status |
| --- | --- | --- |
| 1 | Workspace, toolchain pin, CI | done (`f5cdc93`) |
| 2 | `motion`, `shapes`, `core`: springs, cover palettes, state machine, layouts | done (`b9eb2ed`) |
| 3 | `compose`: compositor glass, painted layers, `--selftest`, `--demo-glass` | done (`d36fb8b`) |
| 4 | `platform`: overlay windows, click-through, DPI, tray, single instance | done (`ab59bb7`) |
| 5 | `platform::media`: SMTC worker, controls, artwork decoding | done (`1ec83e6`) |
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
- `cargo test --workspace --locked` (includes tests that create the compositor and WARP device and
  take the single-instance mutex)
- `cargo run --locked -p buddy-shell -- --selftest` (compositor and platform checks, including an
  overlay window, tray icon and SMTC session manager on the runner's desktop)
- `cargo build --release --locked -p buddy-shell` with `-Ctarget-feature=+crt-static` (no Visual C++
  runtime needed)

The release executable is uploaded as the `buddy-windows-x64` artifact of each run. On a machine with
Rust 1.90+ and the MSVC build tools the same commands work locally.

```sh
cargo test --workspace
cargo build --release -p buddy-shell
target/release/buddy.exe --version
target/release/buddy.exe --selftest       # checks the compositor and platform stacks offscreen and on screen
target/release/buddy.exe --demo-glass     # opens the glass and painter demo window
target/release/buddy.exe --demo-overlay   # opens the click-through overlay preview with tray menu
```

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or [MIT license](LICENSE-MIT)
at your option.

Buddy is an independent implementation. [Smooth](https://github.com/fursonek/smooth) is its
architectural reference; no GPL-licensed Smooth code is used.
