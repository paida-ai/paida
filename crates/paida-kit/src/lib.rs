//! Application-independent chat transport, SSE decoder, model discovery, and
//! error sanitization primitives.
#![forbid(unsafe_code)]

pub mod chat;
mod endpoint;
pub mod errors;

pub use endpoint::ProviderEndpoint;

use std::sync::atomic::{AtomicBool, Ordering};

/// Checks a cooperative cancellation flag before or during external I/O.
pub fn check_stop(stop: &AtomicBool) -> Result<(), String> {
    if stop.load(Ordering::Acquire) {
        return Err("已停止接收结果，外部服务可能仍在执行".into());
    }
    Ok(())
}
