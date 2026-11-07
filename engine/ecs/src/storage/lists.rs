//! Lists by owner in one arena (`DECISIONS.md`, "ECS relation gate miss, step 11"): the relation index's
//! forward lists. An owner's list is found by its entity index in an array, as a sparse set finds its
//! values, with no hashing, and every list lies in one arena in the order made, so lists made in owner
//! order are read straight through. A list that outgrows its space moves to the arena's end, or grows in
//! place if it's already last; once the space left behind passes half the arena, the arena is compacted,
//! keeping the lists' order.

use crate::entity::Entity;
use std::mem::MaybeUninit;

/// No list at this entity index.
const NONE: u32 = u32::MAX;

/// A new list's room.
const FIRST_CAP: u32 = 4;

/// One owner's list: where it is in the arena, how long it is, and how much room it has.
#[derive(Clone, Copy, Debug)]
struct Head {
    owner: Entity,
    start: u32,
    len: u32,
    cap: u32,
}

/// Each owner's list of values, in one arena.
pub struct Lists<T> {
    /// By entity index, the owner's place in `heads`, or `NONE`.
    slot: Vec<u32>,
    heads: Vec<Head>,
    /// Every list's room; a value is live only below its list's `len`.
    arena: Vec<MaybeUninit<T>>,
    /// Arena room no list holds, from lists that moved or went.
    holes: usize,
}

impl<T> Default for Lists<T> {
    fn default() -> Self {
        Lists::new()
    }
}

impl<T: std::fmt::Debug> std::fmt::Debug for Lists<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut map = f.debug_map();
        for head in &self.heads {
            map.entry(&head.owner, &self.get(head.owner));
        }
        map.finish()
    }
}

impl<T> Lists<T> {
    pub fn new() -> Lists<T> {
        Lists {
            slot: Vec::new(),
            heads: Vec::new(),
            arena: Vec::new(),
            holes: 0,
        }
    }

    /// The owner's place in `heads`, if it has a list.
    #[inline]
    fn head_of(&self, owner: Entity) -> Option<usize> {
        let at = *self.slot.get(owner.index() as usize)?;
        (at != NONE && self.heads[at as usize].owner == owner).then_some(at as usize)
    }

    /// An owner's values, in the order pushed; empty if it has none.
    #[inline]
    pub fn get(&self, owner: Entity) -> &[T] {
        let Some(at) = self.head_of(owner) else {
            return &[];
        };
        let head = self.heads[at];
        let live = &self.arena[head.start as usize..(head.start + head.len) as usize];
        // SAFETY: a list's first `len` cells hold live values, and `MaybeUninit<T>` has `T`'s layout.
        unsafe { &*(std::ptr::from_ref(live) as *const [T]) }
    }

    /// An owner's values to change, in the order pushed; empty if it has none.
    #[inline]
    pub fn get_mut(&mut self, owner: Entity) -> &mut [T] {
        let Some(at) = self.head_of(owner) else {
            return &mut [];
        };
        let head = self.heads[at];
        let live = &mut self.arena[head.start as usize..(head.start + head.len) as usize];
        // SAFETY: as `get`, and the borrow of `self` is unique.
        unsafe { &mut *(std::ptr::from_mut(live) as *mut [T]) }
    }

    /// Adds a value to the end of an owner's list, making the list if it has none. Panics if another
    /// generation of the owner's entity index still has a list, since the world forgets an entity's
    /// pairs when it goes.
    pub fn push(&mut self, owner: Entity, value: T) {
        let at = match self.head_of(owner) {
            Some(at) => at,
            None => self.make(owner),
        };
        if self.heads[at].len == self.heads[at].cap {
            self.grow(at);
        }
        let head = &mut self.heads[at];
        self.arena[(head.start + head.len) as usize].write(value);
        head.len += 1;
    }

    /// Makes an empty list for an owner at the arena's end.
    fn make(&mut self, owner: Entity) -> usize {
        let index = owner.index() as usize;
        if self.slot.len() <= index {
            self.slot.resize(index + 1, NONE);
        }
        assert!(
            self.slot[index] == NONE,
            "entity index {} still has a list, of {}, so {owner} can't have one",
            owner.index(),
            self.heads[self.slot[index] as usize].owner
        );
        let start = self.arena_end();
        self.arena
            .resize_with(self.arena.len() + FIRST_CAP as usize, MaybeUninit::uninit);
        self.slot[index] = u32::try_from(self.heads.len()).expect("under 2^32 lists");
        self.heads.push(Head {
            owner,
            start,
            len: 0,
            cap: FIRST_CAP,
        });
        self.heads.len() - 1
    }

    fn arena_end(&self) -> u32 {
        u32::try_from(self.arena.len()).expect("an arena under 2^32 values")
    }

    /// Doubles a full list's room: in place if it's last in the arena, else by moving it to the end.
    fn grow(&mut self, at: usize) {
        let head = self.heads[at];
        let cap = head.cap * 2;
        if head.start + head.cap == self.arena_end() {
            self.arena
                .resize_with((head.start + cap) as usize, MaybeUninit::uninit);
            self.heads[at].cap = cap;
            return;
        }
        let start = self.arena_end();
        self.arena
            .resize_with((start + cap) as usize, MaybeUninit::uninit);
        let base = self.arena.as_mut_ptr();
        // SAFETY: both ranges lie in the arena, which nothing else borrows, and they don't overlap, since
        // the new room is past the old arena's end. The old cells' values move; they're dead after.
        unsafe {
            std::ptr::copy_nonoverlapping(
                base.add(head.start as usize),
                base.add(start as usize),
                head.len as usize,
            );
        }
        self.heads[at].start = start;
        self.heads[at].cap = cap;
        self.holes += head.cap as usize;
        self.compact_if_sparse();
    }

    /// Removes the value at `index` in an owner's list, keeping the rest in order. Panics if it's out
    /// of range.
    pub fn remove(&mut self, owner: Entity, index: usize) -> T {
        let at = self.head_of(owner).expect("the owner has a list");
        let head = self.heads[at];
        assert!(
            index < head.len as usize,
            "index {index} in a list of {}",
            head.len
        );
        let base = self.arena.as_mut_ptr();
        let place = head.start as usize + index;
        // SAFETY: `place` is a live value in this list; reading it moves it out, and the live values
        // after it shift down one within the list's room, so every cell below the new length is live.
        let value = unsafe {
            let value = base.add(place).read().assume_init();
            std::ptr::copy(
                base.add(place + 1),
                base.add(place),
                head.len as usize - index - 1,
            );
            value
        };
        self.heads[at].len -= 1;
        if self.heads[at].len == 0 {
            self.free(at);
        }
        value
    }

    /// Takes every value of an owner's list, in order, and drops the list.
    pub fn take(&mut self, owner: Entity) -> Vec<T> {
        let Some(at) = self.head_of(owner) else {
            return Vec::new();
        };
        let head = self.heads[at];
        let base = self.arena.as_ptr();
        let taken = (0..head.len as usize)
            .map(|i| {
                // SAFETY: each live value is read once, and the list is freed below without dropping any.
                unsafe { base.add(head.start as usize + i).read().assume_init() }
            })
            .collect();
        self.free(at);
        taken
    }

    /// Drops an emptied list's head, leaving its room as a hole.
    fn free(&mut self, at: usize) {
        let head = self.heads.swap_remove(at);
        self.slot[head.owner.index() as usize] = NONE;
        if let Some(moved) = self.heads.get(at) {
            self.slot[moved.owner.index() as usize] = at as u32;
        }
        self.holes += head.cap as usize;
        self.compact_if_sparse();
    }

    /// Compacts the arena once holes pass half of it, keeping lists in arena order.
    fn compact_if_sparse(&mut self) {
        if self.holes * 2 <= self.arena.len() {
            return;
        }
        let mut order: Vec<usize> = (0..self.heads.len()).collect();
        order.sort_unstable_by_key(|at| self.heads[*at].start);
        let room: usize = self.heads.iter().map(|h| h.cap as usize).sum();
        let mut arena: Vec<MaybeUninit<T>> = Vec::with_capacity(room);
        for at in order {
            let head = self.heads[at];
            let start = arena.len();
            arena.resize_with(start + head.cap as usize, MaybeUninit::uninit);
            // SAFETY: the old and new arenas are separate allocations; each list's live values move once,
            // and the old arena is then dropped as `MaybeUninit`, which drops nothing.
            unsafe {
                std::ptr::copy_nonoverlapping(
                    self.arena.as_ptr().add(head.start as usize),
                    arena.as_mut_ptr().add(start),
                    head.len as usize,
                );
            }
            self.heads[at].start = start as u32;
        }
        self.arena = arena;
        self.holes = 0;
    }

    /// How many owners have lists.
    pub fn owners(&self) -> usize {
        self.heads.len()
    }

    /// The arena's length in values, live, spare and holes, for tests and memory reports.
    pub fn arena_len(&self) -> usize {
        self.arena.len()
    }
}

impl<T> Drop for Lists<T> {
    fn drop(&mut self) {
        for head in &self.heads {
            for cell in &mut self.arena[head.start as usize..(head.start + head.len) as usize] {
                // SAFETY: a list's first `len` cells are live, and each is dropped once, here.
                unsafe { cell.assume_init_drop() };
            }
        }
    }
}
