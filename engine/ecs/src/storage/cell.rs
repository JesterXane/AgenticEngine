//! A value reached through a shared reference, for resources and sparse values, whose parameters and
//! query terms the schedule's build checks keep from overlapping.

use std::cell::UnsafeCell;

/// A value that safe code in this crate can reach mutably from `&self`, under the conditions below.
#[repr(transparent)]
#[derive(Debug, Default)]
pub struct SyncCell<T>(UnsafeCell<T>);

// SAFETY: every way in to the value is either `&mut self`, or a method below whose caller keeps
// readers and writers apart, on any thread. A shared reference to it can give out `&T` on another
// thread, and with `exclusive` a `&mut T`, so `T` has to be both `Sync` and `Send`.
unsafe impl<T: Send + Sync> Sync for SyncCell<T> {}

impl<T> SyncCell<T> {
    pub fn new(value: T) -> SyncCell<T> {
        SyncCell(UnsafeCell::new(value))
    }

    pub fn get_mut(&mut self) -> &mut T {
        self.0.get_mut()
    }

    pub fn into_inner(self) -> T {
        self.0.into_inner()
    }

    /// Reads the value.
    ///
    /// Safe to call only from within the crate, whose callers keep this condition: no `&mut T` from
    /// [`SyncCell::exclusive`] lives alongside it. Outside a schedule's run, the caller holds the
    /// world, and within one, a system's declared access is checked when the schedule builds.
    #[inline]
    pub(crate) fn shared(&self) -> &T {
        // SAFETY: the condition above.
        unsafe { &*self.0.get() }
    }

    /// Changes the value.
    ///
    /// Safe to call only from within the crate, whose callers keep this condition: nothing else
    /// reaches the value while the result lives, which a system's declared access, checked when the
    /// schedule builds, makes so.
    #[inline]
    #[allow(clippy::mut_from_ref)]
    pub(crate) fn exclusive(&self) -> &mut T {
        // SAFETY: the condition above.
        unsafe { &mut *self.0.get() }
    }
}
