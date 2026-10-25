//! Cooperative cancellation for downloads.
//!
//! The desktop shell runs one install at a time and users press one "cancel"
//! button, so a process-wide flag is enough. Callers that never cancel (the
//! CLI) leave it untouched. Every install command in the shell calls
//! [`begin`] first, so a cancel only affects the operation that is running.

use std::sync::atomic::{AtomicBool, Ordering};

use crate::SourceError;

static CANCELLED: AtomicBool = AtomicBool::new(false);

/// Clear a previous cancel before a new cancellable operation starts.
pub fn begin() {
    CANCELLED.store(false, Ordering::SeqCst);
}

/// Ask the running download to stop at the next chunk.
pub fn request() {
    CANCELLED.store(true, Ordering::SeqCst);
}

pub fn is_cancelled() -> bool {
    CANCELLED.load(Ordering::SeqCst)
}

pub(crate) fn check() -> Result<(), SourceError> {
    if is_cancelled() {
        Err(SourceError::Cancelled)
    } else {
        Ok(())
    }
}
