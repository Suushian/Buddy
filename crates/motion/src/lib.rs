//! Interruptible springs and motion tokens for Buddy.
//!
//! The Windows compositor runs the springs on its own thread; this crate keeps the
//! model, so a movement can be interrupted and reversed without a jump.
