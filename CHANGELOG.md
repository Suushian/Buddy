# Changelog

All notable changes to Buddy are recorded here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and versions follow
[Semantic Versioning](https://semver.org/).

## [Unreleased]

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
