# Changelog

All notable changes to Buddy are recorded here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and versions follow
[Semantic Versioning](https://semver.org/).

## [Unreleased]

### Added — phase 7 (`feb8361`)

**`buddy-shell`**

- Animated wave: the 5-bar compact wave and 31-bar extended wave ripple with a phase that advances
  every 100 ms tick while a track is playing (`wave_phase`, one cycle per 0.9 s); paused tracks stay
  flattened and reduced motion keeps the phase still. Only the two wave layers repaint for the phase.
- Elapsed and total playback times under the progress bar (`time_text`, `M:SS` or `H:MM:SS` past an
  hour), laid out by new `Layout::elapsed` / `Layout::total` rectangles. A second tick repaints only
  the extended media layer.
- Hover and press feedback on the media controls: pointer moves are tracked through the new
  `OverlayEvent::Move`, the previous/next buttons gain a circle highlight, the play button a ring, the
  progress bar a soft band and a larger knob; pressed controls show an accent fill with on-accent icons
  for 140 ms.
- Light and dark glass: the island now builds its palette for the Windows app theme
  (`theme::dark_mode()`), both for cover-tinted and neutral glass, and refreshes it when
  `OverlayEvent::ThemeChanged` arrives from `WM_SETTINGCHANGE`; the reduced-motion preference is
  re-read at the same time.
- A finished capsule spring is re-asserted once through `Glass::settle` so a display power event
  cannot leave the shape behind.
- `format`: `wave_heights` now takes the animation phase, new `wave_phase` and `time_text`, with unit
  tests. New tests for palettes per theme, control-only hover targets, and time labels in scenes.

**`buddy-core`**

- `Layout` gains `elapsed` and `total` time-label rectangles for `ExtendedMedia`, included in
  `content()` and checked by the layout tests.

**`buddy-platform`**

- `theme`: `dark_mode()` reads `AppsUseLightTheme` from
  `HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize` with `RegGetValueW` and defaults
  to dark, with unit tests.
- `OverlayEvent::Move { x, y }` reports pointer movement in logical pixels over the capsule;
  `OverlayEvent::ThemeChanged` is sent on `WM_SETTINGCHANGE`. `--demo-overlay` ignores both.

**Workspace**

- `windows` features extended with `Win32_System_Registry`.

### Added — phase 6 (`baa6f37`)

**`buddy-shell`**

- `island`: `buddy` with no arguments now runs the real island instead of the placeholder message.
  It opens the click-through overlay, starts the SMTC media worker and the tray icon, and runs the
  message loop with a 100 ms thread timer that wakes it for media updates, the clock, battery/network
  readings and playback progress.
- Four painted layers (`CompactIdle`, `CompactPlaying`, `ExtendedMedia`, `ExtendedIdle`) share
  `buddy_core::layout` for both painting and hit testing and are placed centred under the top margin;
  only the layer of the current view is visible, and only dirty layers are repainted.
- Compact idle shows the live `HH:MM` clock; compact playing shows a 5-bar wave and the track title;
  extended media shows the cover artwork (or an accent-coloured fallback), title and artist with
  `Unknown title` / `Unknown artist` fallbacks, a 31-bar wave flattened while paused, the progress bar
  and previous / play-pause / next controls with disabled states dimmed.
- Extended idle shows a large clock, the local date and battery/network chips (`Power` text and an
  online/offline dot with label). Battery and network are sampled every 2 s, the clock every tick.
- Interactivity: clicking a control sends `Command::Previous` / `Toggle` / `Next` to the media session,
  and clicking the progress bar maps the click through `Layout::seek_fraction` and `seek_target` to
  `Command::Seek(milliseconds)`; clicking elsewhere on the capsule pins or unpins the panel, an outside
  click closes it, hovering opens the matching extended view, and the tray menu shows the overlay or
  quits. View changes animate with the phase-2 open/close springs (expanding uses `open`, shrinking uses
  `close`), honouring `SPI_GETCLIENTAREAANIMATION` through `Motion { reduced }`; DPI changes repaint all
  layers, snap the capsule to the new scale and renew the hit area.
- Cover art: when the track's `Arc<Artwork>` changes it is uploaded once as a `Bitmap` and its dominant
  colour from `accent(rgba)` builds `Palette::new(true, colour, 0.62)` for the glass tint, rim, accent
  and control colours; tracks without cover art use `Palette::neutral(true)`. Progress is tracked in
  thousandths and repaints only the extended media layer.
- `format`: pure helpers for clock/date text, battery/network labels, paused/playing wave heights,
  seek targets, progress thousandths and track label fallbacks, with unit tests.
- `host`: shared helper that attaches a compositor root visual to an overlay HWND; `--demo-overlay` now
  uses it instead of its own copy.
- Unit tests for view placement/scaling/hit areas/layer indices and for building the idle and media
  scenes from `Update`, clock and status.

**`buddy-platform`**

- `status`: `Power { percent: Option<u8>, charging }` from `GetSystemPowerStatus` (no battery reads as
  `None`, AC line below 100% counts as charging) and `Network { online }` from
  `InternetGetConnectedState`; `sample()`, `power()` and `network()`, never failing, with unit tests.
- `OverlayEvent::Click` now carries `{ x, y }` in logical pixels from the overlay's top-left corner
  (mouse client coordinates divided by the current scale), with a unit test.
- `selftest::run()` now also samples the power/network status and rejects a battery reading above 100%.

**Workspace**

- `windows` features extended with `Win32_Networking_WinInet`, `Win32_System_Power` and
  `Win32_System_SystemInformation`.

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
