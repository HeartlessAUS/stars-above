//! # Counting memory: how many bytes are in use, exactly
//!
//! Windows' own number for a program includes memory it was given and hasn't handed back, so it can't say what ONE
//! planet costs. This allocator can: it passes every request on to the system's own allocator and, while counting is
//! switched on, adds up the bytes in use.
//!
//! **Only the `memory` run switches it on.** Off, it costs one look at a switch per request (far below a nanosecond),
//! so the timed runs aren't slowed by counting. `main.rs` installs it; the library and its tests don't.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering::Relaxed};

/// The system's allocator with a counter beside it.
pub struct Counting;

static ON: AtomicBool = AtomicBool::new(false);
/// Bytes in use, counted since [`start`]. It can go below 0: memory from before is given back too.
static LIVE: AtomicI64 = AtomicI64::new(0);
static PEAK: AtomicI64 = AtomicI64::new(0);

/// Start counting (there is no stopping: a run either counts or it doesn't).
pub fn start() {
    ON.store(true, Relaxed);
}

/// Bytes in use now, compared with when counting started. Only differences mean something.
pub fn live() -> i64 {
    LIVE.load(Relaxed)
}

/// Forget the highest count so far: [`peak`] is measured from now.
pub fn reset_peak() {
    PEAK.store(live(), Relaxed);
}

/// The most bytes in use at once since [`reset_peak`].
pub fn peak() -> i64 {
    PEAK.load(Relaxed)
}

fn note(bytes: i64) {
    let now = LIVE.fetch_add(bytes, Relaxed) + bytes;
    if bytes > 0 {
        PEAK.fetch_max(now, Relaxed);
    }
}

// SAFETY: every call goes to the system's allocator unchanged and its answer is returned unchanged; the counting
// beside it touches only the three numbers above and never asks for memory itself.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let p = unsafe { System.alloc(layout) };
        if ON.load(Relaxed) && !p.is_null() {
            note(layout.size() as i64);
        }
        p
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        let p = unsafe { System.alloc_zeroed(layout) };
        if ON.load(Relaxed) && !p.is_null() {
            note(layout.size() as i64);
        }
        p
    }

    unsafe fn dealloc(&self, p: *mut u8, layout: Layout) {
        unsafe { System.dealloc(p, layout) };
        if ON.load(Relaxed) {
            note(-(layout.size() as i64));
        }
    }

    unsafe fn realloc(&self, p: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let q = unsafe { System.realloc(p, layout, new_size) };
        if ON.load(Relaxed) && !q.is_null() {
            note(new_size as i64 - layout.size() as i64);
        }
        q
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One test for everything: the counters are shared by the whole program, so two tests would disturb each other.
    #[test]
    fn it_counts_what_is_in_use_and_the_most_there_was() {
        let small = Layout::from_size_align(1000, 8).expect("a layout");
        // SAFETY: each block is used with the layout it was made with, and freed once.
        unsafe {
            let before = Counting.alloc(small); // switched off: not counted
            assert_eq!(live(), 0);
            start();
            let a = Counting.alloc(small);
            let a = Counting.realloc(a, small, 5000);
            assert_eq!(live(), 5000);
            Counting.dealloc(a, Layout::from_size_align(5000, 8).expect("a layout"));
            assert_eq!((live(), peak()), (0, 5000));
            reset_peak();
            assert_eq!(peak(), 0);
            Counting.dealloc(before, small);
            assert_eq!(live(), -1000, "from before counting started");
        }
    }
}
