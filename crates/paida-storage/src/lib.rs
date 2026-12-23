//! Headless, device-only SQLite persistence and shared monotonic ID utility.
#![forbid(unsafe_code)]

pub mod conversations;

use std::{
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

/// Monotonically increasing microsecond-based identifier shared by storage and core.
pub fn uid() -> u64 {
    static LAST: AtomicU64 = AtomicU64::new(0);
    let time = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_micros() as u64;
    let next = |previous: u64| time.max(previous + 1);
    let prev = LAST
        .try_update(Ordering::Relaxed, Ordering::Relaxed, |v| Some(next(v)))
        .unwrap();
    next(prev)
}
