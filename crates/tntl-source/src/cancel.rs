//! Cooperative cancellation for downloads.
//!
//! The desktop shell runs one install at a time and users press one "cancel"
//! button, so a process-wide flag is enough. Callers that never cancel (the
//! CLI) leave it untouched. Every install command in the shell calls
//! [`begin`] first and keeps the returned guard alive, so a cancel only
//! affects operations that can actually be cancelled: a request left over
//! from a finished install no longer fails the next search or skin download.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use crate::SourceError;

static CANCELLED: AtomicBool = AtomicBool::new(false);
static ACTIVE: AtomicUsize = AtomicUsize::new(0);

/// Marks one cancellable operation for as long as it is alive.
pub struct Guard(());

impl Drop for Guard {
    fn drop(&mut self) {
        ACTIVE.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Clear a previous cancel before a new cancellable operation starts.
pub fn begin() -> Guard {
    ACTIVE.fetch_add(1, Ordering::SeqCst);
    CANCELLED.store(false, Ordering::SeqCst);
    Guard(())
}

/// Ask the running download to stop at the next chunk.
pub fn request() {
    CANCELLED.store(true, Ordering::SeqCst);
}

pub fn is_cancelled() -> bool {
    CANCELLED.load(Ordering::SeqCst)
}

pub(crate) fn check() -> Result<(), SourceError> {
    // Without a live cancellable operation, a stale flag must not turn
    // unrelated downloads (search, skins, imports) into "cancelled" errors.
    if is_cancelled() && ACTIVE.load(Ordering::SeqCst) > 0 {
        Err(SourceError::Cancelled)
    } else {
        Ok(())
    }
}
