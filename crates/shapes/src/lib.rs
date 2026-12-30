//! Colours, palettes and rectangles shared by the drawing code and the shell.
//!
//! No OS code lives here: everything is plain arithmetic and can be tested anywhere.

pub mod color;
pub mod geom;

pub use color::{accent, readable, rgb, vivid, Color, Palette};
pub use geom::{rect, Rect};
