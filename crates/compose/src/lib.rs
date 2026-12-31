//! Glass, shadows, text and motion on the Windows compositor.
//!
//! Nothing here knows about the island's states; the shell tells it what to draw.

pub mod demo;
pub mod gfx;
pub mod glass;
pub mod painter;
pub mod selftest;

pub use gfx::{Gfx, Layer};
pub use glass::{Backdrop, Glass, GlassStyle, Shape};
pub use painter::{Align, Bitmap, Painter, Shared, TextStyle};
