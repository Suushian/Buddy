# Changelog

All notable changes to Buddy are recorded here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and versions follow
[Semantic Versioning](https://semver.org/).

## [Unreleased]

### Added — phase 5 (`1ec83e6`)

**`buddy-platform`**

- `media`: SMTC worker on a dedicated MTA thread. `Media::start()` acquires the
  `GlobalSystemMediaTransportControlsSessionManager`, subscribes to manager and session change
  events (`CurrentSessionChanged`, `SessionsChanged`, `MediaPropertiesChanged`,
  `PlaybackInfoChanged`, `TimelinePropertiesChanged`) and refreshes the timeline every 500 ms;
  `poll()` returns deduplicated `Update { track, at }` snapshots and dropping the handle stops the
  worker.
- Transport controls: `send(Command)` drives `Play`, `Pause`, `Toggle`, `Next`, `Previous` and
  `Seek(milliseconds)` on the current session.
- `Track`: title, artist (album artist fallback), album, source app ID, playing state, transport
  capabilities, timeline position/duration in milliseconds and `Option<Arc<Artwork>>`.
  `Update::position_ms(now)` advances the position locally while playing.
- `Artwork`: premultiplied BGRA8 cover art decoded through WIC (`BitmapDecoder`), oriented by EXIF
  and scaled down to at most 256 px on the longest edge, with `rgba()` straight-alpha conversion for
  palette extraction.
- `selftest::run()`: now also starts and stops the media worker, checking the SMTC session manager.
- Unit tests for timeline conversion, seek ticks, local position advance, artwork scaling,
  validation and BGRA-to-RGBA conversion.

**Workspace**

- `windows` features extended with `Graphics_Imaging`, `Media_Control` and `Storage_Streams`.

### Added — phase 4 (`ab59bb7`)

**`buddy-platform`**

- `dpi`: per-monitor v2 awareness (idempotent), DPI-to-scale conversion, window and monitor scale
  queries, logical-to-physical pixel rounding.
- `screen`: physical-pixel `Bounds` and `Monitor` (full area, work area, DPI), primary monitor and
  monitor-from-window queries.
- `Overlay`: topmost, non-activating, tool-window overlay with `WS_EX_NOREDIRECTIONBITMAP`, centred at
  the top of the work area; rounded `HitArea` window region for click-through outside the capsule;
  show/hide; `hwnd()`, `scale()`, `bounds()`, `hit_area()`; low-level mouse hook while extended for
  `OutsideClick` without swallowing the click; 80 ms hover intent before `Hover(true)` and immediate
  `Hover(false)` on leave; `Click`; `WM_DPICHANGED` re-layout with `ScaleChanged(scale)`; event polling.
- `Tray`: notification-area icon with Show/Quit menu, left-click activation, `TaskbarCreated` re-add
  after Explorer restarts, removal on drop; `TrayEvent` / `TrayCommand` polling.
- `Instance`: named-mutex single-instance guard that refuses a second Buddy and releases on drop.
- `selftest::run()`: DPI awareness, monitor geometry/scale, single-instance mutex, overlay window
  styles/hit area/show/hide/hook and tray icon checks.
- Unit tests for DPI scale and pixel rounding, bounds geometry, single instance, rounded hit-testing,
  overlay defaults/styles and tray menu ids.

**Shell and workspace**

- `buddy --demo-overlay`: live preview of the overlay — compact clock capsule expanding on hover or
  click with the phase-2 springs, closing on leave or outside click, repainting and updating its hit
  area on DPI change, exiting through the tray menu, guarded by the single-instance mutex.
- `buddy --selftest` now runs the platform checks after the compositor checks.
- `buddy-platform` depends on `windows`; `buddy-shell` depends on `buddy-core`, `buddy-motion`,
  `buddy-platform`, `buddy-shapes` and `windows`.
- Workspace `windows` features extended with `Win32_Security`, `Win32_System_Threading`,
  `Win32_UI_Input_KeyboardAndMouse` and `Win32_UI_Shell`; `Cargo.lock` updated.

### Added — phase 3 (`d36fb8b`)

**`buddy-compose`**

- `Gfx`: compositor, Direct2D factory, WARP-first D3D11 device with hardware fallback, shared fonts,
  compositor graphics device, device recovery and trimming, offscreen painting to premultiplied BGRA.
  Owns a per-thread dispatcher queue, which the compositor requires before creation.
- `Layer` / `Gfx::layer()`: a painted compositor surface with size-change recreation, `stretch()` and
  `stale()` tracking of the rendering device generation.
- `Painter` / `Shared` / `Bitmap` / `TextStyle` / `Align`: rounded rectangles, strokes, circles, rings,
  lines, polygons, polylines, triangles, DirectWrite text, rounded-corner bitmaps and the wave bars;
  right-to-left mirroring; cached text formats, stroke styles and measurements.
- `Glass` / `GlassStyle` / `Backdrop` / `Shape`: glass with backdrop (`Live`, `Wallpaper`, `Solid`),
  tint, rim and shadow, all driven by five scalars (`x`, `y`, `w`, `h`, `r`) in a compositor property
  set through expression animations; soft nine-grid shadow texture; springs via the phase-2 motion
  crate; clipped `content` and unclipped `above` containers; show/hide/opacity.
- `selftest::run()` — `buddy --selftest` checks the compositor stack without a window.
- `demo::demo_glass()` — `buddy --demo-glass` opens a demo window with the glass, artwork, text, wave,
  progress bar and transport controls.

**CLI and workspace**

- `buddy --selftest` and `buddy --demo-glass` flags, with parser tests.
- Workspace `windows` features extended for Direct2D, DirectWrite, D3D11, DXGI, DWM, composition
  interop, dispatcher queues and Win32 windowing; `Cargo.lock` updated.
- CI runs `cargo run --locked -p buddy-shell -- --selftest` after the tests.

### Added — phase 2 (`b9eb2ed`)

**`buddy-motion`**

- `Spring`: analytic position and velocity for underdamped, critically damped and overdamped springs,
  plus `settle`, `overshoot` and `period`.
- `Animated`: an interruptible spring value that keeps position and velocity when its target changes.
- `Motion`: motion tokens (`open`, `close`, `feedback`, `content_in`, `content_out`) with a `reduced`
  mode that makes movement instant.

**`buddy-shapes`**

- `Color` with mixing, WCAG luminance and contrast, HSL conversion, hex formatting and parsing.
- `accent(rgba)`, `vivid` and `readable`: cover-derived accent colours, `None` for grey images.
- `Palette`: the full glass palette from the cover accent, plus `Palette::neutral`.
- `Rect` / `rect`: containment, inset, inflate, offset, centring, mirroring and overlap tests.

**`buddy-core`**

- `View`: the four island states with their sizes and corner radii.
- `State` / `Input`: state machine for media presence and playback, hover, click-to-pin and
  outside-click.
- `Layout` / `layout(view)`: rectangles for every element of each view, hit testing (`Hit`) and
  progress-bar seeking (`seek_fraction`).

**Workspace**

- `buddy-core` now depends on `buddy-shapes`.
- Unit tests cover all three crates.

### Added — phase 1 (`f5cdc93`)

- Cargo workspace with `buddy-motion`, `buddy-shapes`, `buddy-compose`, `buddy-core`, `buddy-platform`
  and `buddy-shell`, pinned to Rust 1.90.0 and `windows = "=0.62.2"`.
- `.cargo/config.toml` with static CRT linking and a `fast` release profile.
- GitHub Actions CI (`ci.yml`): format check, clippy with `-Dwarnings`, tests, static-CRT release build
  and artifact upload.
- `buddy.exe` entry point with `--version`, `--help` and argument parsing tests.
- MIT OR Apache-2.0 dual license and README.
