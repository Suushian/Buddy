//! Everything Buddy asks of Windows: overlay windows, DPI, tray and single instance.
//!
//! This crate draws nothing; the shell decides what to show. Media sessions and artwork
//! decoding arrive in the next phase.

pub mod dpi;
pub mod overlay;
pub mod screen;
pub mod selftest;
pub mod single;
pub mod tray;

pub use overlay::{HitArea, Overlay, OverlayEvent, OverlayOptions};
pub use screen::{Bounds, Monitor};
pub use single::Instance;
pub use tray::{Tray, TrayCommand, TrayEvent};
