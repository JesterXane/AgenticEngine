//! The Chase-Lev work-stealing deque. One owner pushes and pops at the bottom, and any thread steals
//! from the top.
//!
//! Every memory order and fence below is Figure 1 of Lê, Pop, Cohen and Zappa Nardelli, "Correct and
//! Efficient Work-Stealing for Weak Memory Models", PPoPP 2013
//! (<https://fzn.fr/readings/ppopp13.pdf>), with two differences:
//!
//! - **Consume becomes acquire.** The figure loads `array` with `consume` in `steal`, which Rust doesn't
//!   offer, and acquire is stronger.
//! - **Indices are signed.** The figure's `size_t` would wrap when `take` subtracts one from a bottom of
//!   zero, and `t <= b` would then hold on an empty deque.
//!
//! Slots are atomic pointers, as the figure's are atomic, since a thief can read a slot while the owner
//! writes it, and a value is used only once the thief's compare-and-swap has won. Old arrays are kept
//! until the deque is dropped, and never reused, as the paper's proof assumes, because a thief may still
//! be reading one.

use super::sync::{Arc, AtomicIsize, AtomicPtr, fence};
use std::cell::Cell;
use std::marker::PhantomData;
use std::sync::Mutex as StdMutex;
use std::sync::atomic::Ordering::{Acquire, Relaxed, Release, SeqCst};

/// A deque's starting room, which it doubles as needed (my judgment: a schedule rarely queues more).
const START_CAPACITY: usize = 64;

/// Keeps a value on its own cache line, assumed to be 64 bytes, which is what x86 and most ARM use
/// (my judgment; too large a guess only wastes a little memory).
#[repr(align(64))]
struct CacheLine<T>(T);

/// One array of slots. Its length is a power of two.
struct Buffer {
    slots: Box<[AtomicPtr<()>]>,
    mask: usize,
}

impl Buffer {
    fn new(capacity: usize) -> *mut Buffer {
        assert!(
            capacity.is_power_of_two(),
            "a deque's capacity is a power of two"
        );
        let slots = (0..capacity)
            .map(|_| AtomicPtr::new(std::ptr::null_mut()))
            .collect();
        Box::into_raw(Box::new(Buffer {
            slots,
            mask: capacity - 1,
        }))
    }

    #[inline]
    fn slot(&self, index: isize) -> &AtomicPtr<()> {
        &self.slots[index as usize & self.mask]
    }
}

struct Inner {
    /// Thieves write this, and the owner writes `bottom`, so they get a cache line each, or every steal
    /// would slow the owner down.
    top: CacheLine<AtomicIsize>,
    bottom: CacheLine<AtomicIsize>,
    array: AtomicPtr<Buffer>,
    /// Arrays replaced by a bigger one. A thief may still be reading one, so they live as long as this.
    /// Only the owner adds to it, so this lock is never contended and isn't part of the algorithm.
    retired: StdMutex<Vec<*mut Buffer>>,
}

// SAFETY: the raw pointers in `retired` are only stored there until `drop`, which has exclusive access,
// and everything else here is atomic.
unsafe impl Send for Inner {}
// SAFETY: as above.
unsafe impl Sync for Inner {}

impl Drop for Inner {
    fn drop(&mut self) {
        let retired = self.retired.get_mut().unwrap_or_else(|e| e.into_inner());
        for buffer in retired.drain(..) {
            // SAFETY: each came from `Box::into_raw`, once, and nothing can read it now: the last
            // owner or thief is being dropped.
            drop(unsafe { Box::from_raw(buffer) });
        }
        // SAFETY: as above, for the current array, which was never retired.
        drop(unsafe { Box::from_raw(self.array.load(Relaxed)) });
    }
}

/// What a thief came away with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Steal {
    /// The deque looked empty.
    Empty,
    /// It lost a race for the item, so there may be more.
    Abort,
    Success(*mut ()),
}

/// A deque's owner. It's `Send` but not `Sync`, since only one thread may push and pop at a time.
pub struct Worker {
    inner: Arc<Inner>,
    not_sync: PhantomData<Cell<()>>,
}

impl std::fmt::Debug for Worker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Worker").finish_non_exhaustive()
    }
}

/// A handle any thread can steal through.
pub struct Stealer {
    inner: Arc<Inner>,
}

impl std::fmt::Debug for Stealer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Stealer").finish_non_exhaustive()
    }
}

impl Clone for Stealer {
    fn clone(&self) -> Stealer {
        Stealer {
            inner: self.inner.clone(),
        }
    }
}

impl Default for Worker {
    fn default() -> Worker {
        Worker::new()
    }
}

impl Worker {
    pub fn new() -> Worker {
        Worker::with_capacity(START_CAPACITY)
    }

    /// A deque with this much room to start. It must be a power of two.
    pub fn with_capacity(capacity: usize) -> Worker {
        Worker {
            inner: Arc::new(Inner {
                top: CacheLine(AtomicIsize::new(0)),
                bottom: CacheLine(AtomicIsize::new(0)),
                array: AtomicPtr::new(Buffer::new(capacity)),
                retired: StdMutex::new(Vec::new()),
            }),
            not_sync: PhantomData,
        }
    }

    pub fn stealer(&self) -> Stealer {
        Stealer {
            inner: self.inner.clone(),
        }
    }

    /// Adds an item at the bottom. The paper's `push`.
    #[inline]
    pub fn push(&self, item: *mut ()) {
        let inner = &*self.inner;
        let b = inner.bottom.0.load(Relaxed);
        let t = inner.top.0.load(Acquire);
        let mut a = inner.array.load(Relaxed);
        // SAFETY: an array lives until the deque is dropped, and `self` keeps the deque alive.
        if b - t > unsafe { (*a).mask } as isize {
            a = self.resize(a, t, b);
        }
        // SAFETY: as above.
        unsafe { (*a).slot(b) }.store(item, Relaxed);
        fence(Release);
        inner.bottom.0.store(b + 1, Relaxed);
    }

    /// Moves the live items to an array twice the size. The figure doesn't list `resize`; the store
    /// releases, since the paper's proof relies on a barrier after one, and a thief's acquire pairs with
    /// it.
    #[cold]
    fn resize(&self, old: *mut Buffer, t: isize, b: isize) -> *mut Buffer {
        // SAFETY: the owner's array is live, as in `push`.
        let old_ref = unsafe { &*old };
        let new = Buffer::new((old_ref.mask + 1) * 2);
        for index in t..b {
            let item = old_ref.slot(index).load(Relaxed);
            // SAFETY: `new` was just made, and only this thread has it so far.
            unsafe { (*new).slot(index) }.store(item, Relaxed);
        }
        let inner = &*self.inner;
        inner.array.store(new, Release);
        inner
            .retired
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(old);
        new
    }

    /// Takes the newest item from the bottom. The paper's `take`.
    #[inline]
    pub fn pop(&self) -> Option<*mut ()> {
        let inner = &*self.inner;
        let b = inner.bottom.0.load(Relaxed) - 1;
        let a = inner.array.load(Relaxed);
        inner.bottom.0.store(b, Relaxed);
        fence(SeqCst);
        let t = inner.top.0.load(Relaxed);
        if t <= b {
            // SAFETY: an array lives until the deque is dropped, and `self` keeps the deque alive.
            let item = unsafe { (*a).slot(b) }.load(Relaxed);
            if t == b {
                // The last item: race any thief for it.
                let won = inner
                    .top
                    .0
                    .compare_exchange(t, t + 1, SeqCst, Relaxed)
                    .is_ok();
                inner.bottom.0.store(b + 1, Relaxed);
                return won.then_some(item);
            }
            Some(item)
        } else {
            inner.bottom.0.store(b + 1, Relaxed);
            None
        }
    }
}

impl Stealer {
    /// Whether the deque looks empty. It's only a hint, since it can change at once.
    #[inline]
    pub fn looks_empty(&self) -> bool {
        let inner = &*self.inner;
        inner.top.0.load(Relaxed) >= inner.bottom.0.load(Relaxed)
    }

    /// Takes the oldest item from the top. The paper's `steal`.
    #[inline]
    pub fn steal(&self) -> Steal {
        let inner = &*self.inner;
        let t = inner.top.0.load(Acquire);
        fence(SeqCst);
        let b = inner.bottom.0.load(Acquire);
        if t >= b {
            return Steal::Empty;
        }
        let a = inner.array.load(Acquire);
        // SAFETY: an array lives until the deque is dropped, and `self` keeps the deque alive.
        let item = unsafe { (*a).slot(t) }.load(Relaxed);
        if inner
            .top
            .0
            .compare_exchange(t, t + 1, SeqCst, Relaxed)
            .is_err()
        {
            return Steal::Abort;
        }
        Steal::Success(item)
    }
}
