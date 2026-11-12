//! A fixed-size, single-producer single-consumer queue of encoded commands (`DECISIONS.md`,
//! 2026-11-09, M3-Q5 (a)). Neither end allocates or blocks after the queue is made; a full
//! queue drops the new command and counts it (my design).
//!
//! It is the classic bounded ring buffer of Lamport's single-producer single-consumer queue:
//! the producer owns the write counter, the consumer the read counter, and each publishes its
//! counter with a release store that the other end reads with an acquire load, so a slot's
//! bytes are written before the consumer can see them and read before the producer reuses
//! them. The counters wrap; the capacity is a power of two so indexes stay right across a wrap.

use crate::command::COMMAND_BYTES;
use std::cell::UnsafeCell;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

struct Shared {
    slots: Box<[UnsafeCell<[u8; COMMAND_BYTES]>]>,
    /// Commands taken so far, written only by the consumer.
    read: AtomicUsize,
    /// Commands put so far, written only by the producer.
    write: AtomicUsize,
}

// SAFETY: a slot is written only by the one producer while it is outside the readable range
// [read, write), and read only by the one consumer while inside it; the counters' release and
// acquire orderings hand each slot over (module docs). `Producer` and `Consumer` are not
// `Clone`, so there is never a second writer or reader.
unsafe impl Sync for Shared {}

/// The game's end of the queue.
pub struct Producer {
    shared: Arc<Shared>,
    dropped: u64,
}

/// The audio thread's end of the queue.
pub struct Consumer {
    shared: Arc<Shared>,
}

/// Makes a queue holding at least `capacity` commands (rounded up to a power of two, and at
/// least 1). The only allocation is here.
pub fn command_queue(capacity: usize) -> (Producer, Consumer) {
    let capacity = capacity.max(1).next_power_of_two();
    let slots = (0..capacity)
        .map(|_| UnsafeCell::new([0u8; COMMAND_BYTES]))
        .collect();
    let shared = Arc::new(Shared {
        slots,
        read: AtomicUsize::new(0),
        write: AtomicUsize::new(0),
    });
    (
        Producer {
            shared: shared.clone(),
            dropped: 0,
        },
        Consumer { shared },
    )
}

impl Producer {
    /// Queues one encoded command; false (and counted) if the queue is full.
    pub fn push(&mut self, bytes: &[u8; COMMAND_BYTES]) -> bool {
        let shared = &*self.shared;
        let write = shared.write.load(Ordering::Relaxed);
        let read = shared.read.load(Ordering::Acquire);
        if write.wrapping_sub(read) >= shared.slots.len() {
            self.dropped += 1;
            return false;
        }
        let slot = &shared.slots[write & (shared.slots.len() - 1)];
        // SAFETY: this slot is outside [read, write), so the consumer won't read it until the
        // release store below, and only this producer writes slots.
        unsafe { *slot.get() = *bytes };
        shared.write.store(write.wrapping_add(1), Ordering::Release);
        true
    }

    /// Commands dropped because the queue was full.
    pub fn dropped(&self) -> u64 {
        self.dropped
    }

    pub fn capacity(&self) -> usize {
        self.shared.slots.len()
    }
}

impl Consumer {
    /// Takes the oldest command, if any.
    pub fn pop(&mut self) -> Option<[u8; COMMAND_BYTES]> {
        let shared = &*self.shared;
        let read = shared.read.load(Ordering::Relaxed);
        let write = shared.write.load(Ordering::Acquire);
        if read == write {
            return None;
        }
        let slot = &shared.slots[read & (shared.slots.len() - 1)];
        // SAFETY: this slot is inside [read, write): the producer finished writing it before
        // its release store, which the acquire load above saw, and won't touch it again until
        // the release store below moves `read` past it.
        let bytes = unsafe { *slot.get() };
        shared.read.store(read.wrapping_add(1), Ordering::Release);
        Some(bytes)
    }
}

impl Producer {
    /// Records there is room for now. The consumer only ever makes more room, so this many
    /// pushes will succeed.
    pub fn free(&self) -> usize {
        let shared = &*self.shared;
        let write = shared.write.load(Ordering::Relaxed);
        let read = shared.read.load(Ordering::Acquire);
        shared.slots.len() - write.wrapping_sub(read)
    }

    /// Queues several records so that the consumer sees all of them or none: a command and
    /// the payload records that follow it (`crate::pcm`). False, with nothing queued and
    /// nothing counted as dropped, if they don't all fit.
    pub fn push_all(&mut self, records: &[[u8; COMMAND_BYTES]]) -> bool {
        let shared = &*self.shared;
        let write = shared.write.load(Ordering::Relaxed);
        let read = shared.read.load(Ordering::Acquire);
        if records.len() > shared.slots.len() - write.wrapping_sub(read) {
            return false;
        }
        for (i, bytes) in records.iter().enumerate() {
            let slot = &shared.slots[write.wrapping_add(i) & (shared.slots.len() - 1)];
            // SAFETY: these slots are outside [read, write): the check above left room for
            // all of them, the consumer won't read any until the one release store below,
            // and only this producer writes slots.
            unsafe { *slot.get() = *bytes };
        }
        shared
            .write
            .store(write.wrapping_add(records.len()), Ordering::Release);
        true
    }
}

impl Consumer {
    /// Takes every record waiting in the queue onto the end of `out` as bytes, and returns
    /// how many records that was. This is the game's side of a graph in another memory (the
    /// web worklet): the bytes are posted as one message, and
    /// [`Graph::receive`](crate::Graph::receive) takes them there. A write command and its
    /// records of samples are queued together, so a batch never ends between them.
    pub fn take_batch(&mut self, out: &mut Vec<u8>) -> usize {
        let mut records = 0;
        while let Some(record) = self.pop() {
            out.extend_from_slice(&record);
            records += 1;
        }
        records
    }
}
