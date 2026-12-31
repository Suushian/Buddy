//! Everything Buddy asks of Windows: overlay windows, DPI, tray, single instance and media.
//!
//! This crate draws nothing; the shell decides what to show.

pub mod dpi;
pub mod media;
pub mod overlay;
pub mod screen;
pub mod selftest;
pub mod single;
pub mod status;
pub mod theme;
pub mod tray;

pub use media::{Artwork, Media, Track, Update};
pub use overlay::{HitArea, Overlay, OverlayEvent, OverlayOptions};
pub use screen::{Bounds, Monitor};
pub use single::Instance;
pub use status::{Network, Power};
pub use tray::{Tray, TrayCommand, TrayEvent};
