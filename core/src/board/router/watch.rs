//! What a running autorouter does now, and the wish to stop it. Both belong to
//! the whole program, because one board is routed at a time. A stop works like a
//! time limit that is over, so every stage ends soon. The caller then drops
//! the result.
use super::*;
use std::sync::{
    Mutex,
    atomic::{AtomicBool, Ordering},
};

static STOP: AtomicBool = AtomicBool::new(false);
static NOW: Mutex<Option<Progress>> = Mutex::new(None);

#[derive(Clone, Copy)]
pub struct Progress {
    pub step: &'static str,
    /// Connections that are still open, of all that this run has to make.
    pub open: usize,
    pub total: usize,
    pub begin: Instant,
    pub limit: Duration,
    again: bool,
}
/// Ask a running search to end, or take that back before a new one.
pub fn stop(yes: bool) {
    STOP.store(yes, Ordering::Relaxed)
}
pub fn stopped() -> bool {
    STOP.load(Ordering::Relaxed)
}
pub(super) fn late(deadline: Instant) -> bool {
    stopped() || Instant::now() >= deadline
}
fn now() -> std::sync::MutexGuard<'static, Option<Progress>> {
    NOW.lock().unwrap_or_else(|e| e.into_inner())
}
pub fn progress() -> Option<Progress> {
    *now()
}
/// Shows progress until it is dropped.
pub struct Watch(());
impl Watch {
    pub fn start(limit: Duration) -> Self {
        *now() = Some(Progress {
            step: "Preparing the board",
            open: 0,
            total: 0,
            begin: Instant::now(),
            limit,
            again: false,
        });
        Self(())
    }
}
impl Drop for Watch {
    fn drop(&mut self) {
        *now() = None
    }
}
pub(super) fn show(step: &'static str, open: usize, total: usize) {
    if let Some(p) = now().as_mut() {
        p.step = if p.again { "Moving saved tracks" } else { step };
        (p.open, p.total) = (open, total)
    }
}
/// From here on saved tracks are taken up and routed again.
pub(super) fn again() {
    if let Some(p) = now().as_mut() {
        p.again = true
    }
}
