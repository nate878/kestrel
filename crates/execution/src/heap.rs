//! Test-only accounting of requested heap bytes (the sizes asked of the allocator, not resident
//! memory) for the whole process, for Y5's memory bound (storage spec). The counts cover every
//! thread, so they are the test's own only when the process runs one test, as nextest's
//! process-per-test mode does.

use std::{
    alloc::{GlobalAlloc, Layout, System},
    sync::atomic::{AtomicBool, AtomicIsize, Ordering},
};

/// Off until the memory test turns it on, so other tests pay one atomic load per allocation.
static ENABLED: AtomicBool = AtomicBool::new(false);
/// Guards `LIVE` and `PEAK` together, so a peak is read and reset in one step with respect to
/// every allocation. A spin lock: it never allocates, nothing under it can panic, and it is held
/// only for a few atomics.
static LOCK: AtomicBool = AtomicBool::new(false);
static LIVE: AtomicIsize = AtomicIsize::new(0);
static PEAK: AtomicIsize = AtomicIsize::new(0);

struct Counting;

fn locked<T>(f: impl FnOnce() -> T) -> T {
    while LOCK
        .compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed)
        .is_err()
    {
        core::hint::spin_loop();
    }
    let out = f();
    LOCK.store(false, Ordering::Release);
    out
}

fn grow(bytes: isize) {
    if !ENABLED.load(Ordering::Relaxed) {
        return;
    }
    locked(|| {
        let now = LIVE.load(Ordering::Relaxed).wrapping_add(bytes);
        LIVE.store(now, Ordering::Relaxed);
        if now > PEAK.load(Ordering::Relaxed) {
            PEAK.store(now, Ordering::Relaxed);
        }
    });
}

fn size(bytes: usize) -> isize {
    isize::try_from(bytes).unwrap_or(isize::MAX)
}

// SAFETY: every call goes to the system allocator unchanged; only the counters are added.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // SAFETY: the caller's contract for `alloc` is passed on unchanged.
        let ptr = unsafe { System.alloc(layout) };
        if !ptr.is_null() {
            grow(size(layout.size()));
        }
        ptr
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        // SAFETY: the caller's contract for `alloc_zeroed` is passed on unchanged.
        let ptr = unsafe { System.alloc_zeroed(layout) };
        if !ptr.is_null() {
            grow(size(layout.size()));
        }
        ptr
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: the caller's contract for `dealloc` is passed on unchanged.
        unsafe { System.dealloc(ptr, layout) };
        grow(size(layout.size()).wrapping_neg());
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        // SAFETY: the caller's contract for `realloc` is passed on unchanged.
        let new = unsafe { System.realloc(ptr, layout, new_size) };
        if !new.is_null() {
            grow(size(new_size).wrapping_sub(size(layout.size())));
        }
        new
    }
}

#[global_allocator]
static COUNTING: Counting = Counting;

/// Starts counting. Counts are deltas: a free of memory allocated before lowers the live count
/// as it lowers the heap, so differences between readings are exact.
pub(crate) fn enable() {
    ENABLED.store(true, Ordering::Relaxed);
}

/// The most bytes held since the last call (or since counting began), and the bytes held now,
/// at which the next peak starts.
pub(crate) fn take_peak() -> (isize, isize) {
    locked(|| {
        let live = LIVE.load(Ordering::Relaxed);
        let peak = PEAK.swap(live, Ordering::Relaxed);
        (peak, live)
    })
}

/// Whether this process runs only this test, so the counts are its own.
pub(crate) fn alone() -> bool {
    std::env::var("NEXTEST_EXECUTION_MODE").as_deref() == Ok("process-per-test")
}
