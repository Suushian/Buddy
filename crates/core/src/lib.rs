//! State machine, geometry and other logic of Buddy that does not need Windows.
//!
//! Everything here is decided without the operating system and tested on any platform.

pub mod layout;
pub mod state;

pub use layout::{layout, Hit, Layout, PAD};
pub use state::{Input, State, View};
