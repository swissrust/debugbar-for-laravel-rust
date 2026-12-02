//! How a future used its thread, and how much it allocated.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::task::{Context, Poll};
use std::time::{Duration, Instant};

use crate::entry::{Allocations, Profile};

static IS_INSTALLED: AtomicBool = AtomicBool::new(false);

thread_local! {
    static COUNTED: Cell<Allocations> = const { Cell::new(Allocations { count: 0, bytes: 0 }) };
    static PAUSES: Cell<u32> = const { Cell::new(0) };
}

/// A global allocator that counts each request's allocations for the debug bar.
///
/// Wrap the application's allocator in `src/main.rs`:
///
/// ```
/// #[global_allocator]
/// static GLOBAL: debugbar::Allocator = debugbar::Allocator::system();
/// ```
///
/// Or, to keep another allocator such as mimalloc underneath, `debugbar::Allocator::new(MiMalloc)`.
/// Counting costs two thread-local additions per allocation, so leave the wrapper out of
/// production builds.
pub struct Allocator<A = System> {
    inner: A,
}

impl Allocator {
    /// Counts on top of the system allocator.
    pub const fn system() -> Self {
        Self::new(System)
    }
}

impl<A> Allocator<A> {
    /// Counts on top of another allocator, such as mimalloc.
    pub const fn new(inner: A) -> Self {
        Self { inner }
    }
}

// SAFETY: every method forwards to the inner allocator with the arguments it was given, and
// counting touches only thread-local `Cell`s, which never allocate...
unsafe impl<A: GlobalAlloc> GlobalAlloc for Allocator<A> {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count(layout.size());
        unsafe { self.inner.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        count(layout.size());
        unsafe { self.inner.alloc_zeroed(layout) }
    }

    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        count(new_size.saturating_sub(layout.size()));
        unsafe { self.inner.realloc(pointer, layout, new_size) }
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        unsafe { self.inner.dealloc(pointer, layout) }
    }
}

fn count(bytes: usize) {
    if !IS_INSTALLED.load(Ordering::Relaxed) {
        IS_INSTALLED.store(true, Ordering::Relaxed);
    }

    let _ = PAUSES.try_with(|pauses| {
        if pauses.get() > 0 {
            return;
        }
        let _ = COUNTED.try_with(|counted| {
            let so_far = counted.get();
            counted.set(Allocations {
                count: so_far.count + 1,
                bytes: so_far.bytes + bytes as u64,
            });
        });
    });
}

fn counted_on_this_thread() -> Option<Allocations> {
    IS_INSTALLED
        .load(Ordering::Relaxed)
        .then(|| COUNTED.try_with(Cell::get).unwrap_or_default())
}

/// Keeps the debug bar's own allocations out of the request's count while the guard lives.
pub(crate) fn pause_counting() -> CountingPause {
    let _ = PAUSES.try_with(|pauses| pauses.set(pauses.get() + 1));

    CountingPause
}

pub(crate) struct CountingPause;

impl Drop for CountingPause {
    fn drop(&mut self) {
        let _ = PAUSES.try_with(|pauses| pauses.set(pauses.get().saturating_sub(1)));
    }
}

/// A future that measures each of its polls: a poll is the time the future holds its thread.
pub(crate) struct Profiled<F> {
    future: Pin<Box<F>>,
    busy: Duration,
    longest_poll: Duration,
    polls: u32,
    allocations: Option<Allocations>,
}

impl<F: Future> Profiled<F> {
    pub(crate) fn new(future: F) -> Self {
        Self {
            future: Box::pin(future),
            busy: Duration::ZERO,
            longest_poll: Duration::ZERO,
            polls: 0,
            allocations: None,
        }
    }
}

impl<F: Future> Future for Profiled<F> {
    type Output = (F::Output, Profile);

    fn poll(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Self::Output> {
        let allocated_before = counted_on_this_thread();
        let started = Instant::now();

        let polled = self.future.as_mut().poll(context);

        let elapsed = started.elapsed();
        self.busy += elapsed;
        self.longest_poll = self.longest_poll.max(elapsed);
        self.polls += 1;

        if let (Some(before), Some(after)) = (allocated_before, counted_on_this_thread()) {
            let so_far = self.allocations.unwrap_or_default();
            self.allocations = Some(Allocations {
                count: so_far.count + (after.count - before.count),
                bytes: so_far.bytes + (after.bytes - before.bytes),
            });
        }

        polled.map(|output| {
            let profile = Profile {
                busy_ms: self.busy.as_secs_f64() * 1000.0,
                longest_poll_ms: self.longest_poll.as_secs_f64() * 1000.0,
                polls: self.polls,
                allocations: self.allocations,
            };

            (output, profile)
        })
    }
}
