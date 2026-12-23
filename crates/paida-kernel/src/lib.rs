//! Headless shell kernel primitives shared by feature crates and desktop shells.
#![forbid(unsafe_code)]

pub mod geometry;
pub mod slot;
pub mod window;

pub use geometry::{Bounds, Rect, Size};
pub use slot::{Slot, StateSlots};
pub use window::{DragDelta, DragPhase, HostEvent, HostFeedback, WindowEnv};
