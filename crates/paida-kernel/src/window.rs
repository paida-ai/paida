//! Window input events and object-safe host boundaries shared by feature crates.
use crate::Size;

/// Pointer drag lifecycle phase decoupled from UI framework event types.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DragPhase {
    Down,
    Move,
    Up,
}

/// Relative pointer movement payload delivered during a drag gesture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DragDelta {
    pub phase: DragPhase,
    pub dx: f32,
    pub dy: f32,
    pub cancelled: bool,
}

impl DragDelta {
    pub const fn new(phase: DragPhase, dx: f32, dy: f32, cancelled: bool) -> Self {
        Self {
            phase,
            dx,
            dy,
            cancelled,
        }
    }
}

/// Common host side effects requested by decoupled feature logic.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HostEvent {
    ClearHints,
    RequestRedraw,
}

/// Object-safe read-only window environment supplied by the host shell.
pub trait WindowEnv {
    fn viewport(&self) -> Size;
    fn reduce_motion(&self) -> bool;
}

/// Object-safe feedback channel allowing features to signal the host shell.
pub trait HostFeedback {
    fn emit(&mut self, event: HostEvent);
}
