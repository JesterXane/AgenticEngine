//! Entity handles and where each entity lives (`docs/design/ecs.md`, "Entities and storage").
//!
//! - **[`Entity`]** is a `Copy` 64-bit handle: a 32-bit slot index plus a 32-bit generation.
//!   Freeing a slot bumps its generation, so a stale handle reads as gone instead of aliasing
//!   the slot's next entity.
//! - **[`Location`]** is the 8-byte record of an entity's archetype, chunk and row, giving O(1)
//!   lookup from a handle to its data.
//! - **Reuse:** the most recently freed slot first (a stack), as engine-core's fat-struct world did (deleted in Phase 6). A
//!   slot whose generation reaches `u32::MAX` is retired rather than wrapped, so a new handle
//!   never equals an old one (my judgment, kept from that old world).

/// Refers to one entity; stale once that entity is despawned.
///
/// Sorts by index, then generation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Entity {
    index: u32,
    generation: u32,
}

/// `12v0`: index, then generation, as the query language reads it back.
impl std::fmt::Display for Entity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}v{}", self.index, self.generation)
    }
}

impl Entity {
    /// A handle that's never live: its generation is the retired one, which no live slot has. A loaded
    /// save points references to entities it didn't hold here (`DECISIONS.md`, "ECS saves, step 6").
    pub const DANGLING: Entity = Entity {
        index: 0,
        generation: RETIRED,
    };

    /// The slot this handle names.
    #[inline]
    pub fn index(self) -> u32 {
        self.index
    }

    /// How many times that slot had been freed when this handle was made.
    #[inline]
    pub fn generation(self) -> u32 {
        self.generation
    }

    /// The handle as one number: the index in the low half, the generation in the high half.
    #[inline]
    pub fn to_bits(self) -> u64 {
        u64::from(self.index) | (u64::from(self.generation) << 32)
    }

    /// The handle [`Entity::to_bits`] made.
    #[inline]
    pub fn from_bits(bits: u64) -> Entity {
        Entity {
            index: bits as u32,
            generation: (bits >> 32) as u32,
        }
    }
}

const ROW_BITS: u32 = 16;
const CHUNK_BITS: u32 = 28;
const ARCHETYPE_BITS: u32 = 20;
const _: () = assert!(ROW_BITS + CHUNK_BITS + ARCHETYPE_BITS == 64);

/// Which archetype, chunk and row hold an entity, packed into 8 bytes.
///
/// The split is my judgment: 20 bits of archetype, 28 of chunk within it and 16 of row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Location(u64);

impl Location {
    pub const MAX_ARCHETYPE: u32 = (1 << ARCHETYPE_BITS) - 2;
    pub const MAX_CHUNK: u32 = (1 << CHUNK_BITS) - 1;
    pub const MAX_ROW: u32 = (1 << ROW_BITS) - 1;

    /// An entity that has a handle but no row yet. Its archetype field is one past
    /// [`Location::MAX_ARCHETYPE`], so no real location can equal it.
    pub const UNPLACED: Location = Location(u64::MAX);

    /// Panics if a part is past its `MAX_` constant.
    #[inline]
    pub fn new(archetype: u32, chunk: u32, row: u32) -> Location {
        assert!(
            archetype <= Location::MAX_ARCHETYPE,
            "archetype {archetype} is past the location record's range"
        );
        assert!(
            chunk <= Location::MAX_CHUNK,
            "chunk {chunk} is past the location record's range"
        );
        assert!(
            row <= Location::MAX_ROW,
            "row {row} is past the location record's range"
        );
        Location(
            u64::from(row)
                | (u64::from(chunk) << ROW_BITS)
                | (u64::from(archetype) << (ROW_BITS + CHUNK_BITS)),
        )
    }

    #[inline]
    pub fn archetype(self) -> u32 {
        (self.0 >> (ROW_BITS + CHUNK_BITS)) as u32
    }

    #[inline]
    pub fn chunk(self) -> u32 {
        ((self.0 >> ROW_BITS) & u64::from(Location::MAX_CHUNK)) as u32
    }

    #[inline]
    pub fn row(self) -> u32 {
        (self.0 & u64::from(Location::MAX_ROW)) as u32
    }
}

/// The generation of a slot that has run out: no handle carries it, so nothing can name the slot.
const RETIRED: u32 = u32::MAX;

/// Every entity handle ever made: the slots' generations, their locations and the free list.
#[derive(Clone, Debug, Default)]
pub struct Entities {
    generations: Vec<u32>,
    locations: Vec<Location>,
    /// Freed slot indices; the last is reused first.
    free: Vec<u32>,
    live: u32,
}

impl Entities {
    pub fn new() -> Entities {
        Entities::default()
    }

    /// How many handles are live.
    pub fn len(&self) -> u32 {
        self.live
    }

    pub fn is_empty(&self) -> bool {
        self.live == 0
    }

    /// Makes room for this many more handles, for a bulk spawn.
    pub fn reserve(&mut self, additional: usize) {
        self.generations.reserve(additional);
        self.locations.reserve(additional);
    }

    /// A new handle, [`Location::UNPLACED`] until [`Entities::set_location`].
    pub fn alloc(&mut self) -> Entity {
        self.live += 1;
        if let Some(index) = self.free.pop() {
            self.locations[index as usize] = Location::UNPLACED;
            return Entity {
                index,
                generation: self.generations[index as usize],
            };
        }
        let index = u32::try_from(self.generations.len()).expect("fewer than 2^32 entity slots");
        self.generations.push(0);
        self.locations.push(Location::UNPLACED);
        Entity {
            index,
            generation: 0,
        }
    }

    /// A new handle already at `location`, for a caller that knows where its row will be.
    #[inline]
    pub fn alloc_at(&mut self, location: Location) -> Entity {
        self.live += 1;
        if let Some(index) = self.free.pop() {
            self.locations[index as usize] = location;
            return Entity {
                index,
                generation: self.generations[index as usize],
            };
        }
        let index = u32::try_from(self.generations.len()).expect("fewer than 2^32 entity slots");
        self.generations.push(0);
        self.locations.push(location);
        Entity {
            index,
            generation: 0,
        }
    }

    /// Whether the handle is still live.
    #[inline]
    pub fn contains(&self, entity: Entity) -> bool {
        entity.generation != RETIRED
            && self.generations.get(entity.index as usize) == Some(&entity.generation)
    }

    /// Frees the handle's slot. Returns false, doing nothing, if the handle is stale.
    pub fn free(&mut self, entity: Entity) -> bool {
        if !self.contains(entity) {
            return false;
        }
        self.live -= 1;
        let generation = &mut self.generations[entity.index as usize];
        *generation += 1;
        if *generation != RETIRED {
            self.free.push(entity.index);
        }
        true
    }

    /// Where a live handle's entity is; `None` if the handle is stale.
    #[inline]
    pub fn location(&self, entity: Entity) -> Option<Location> {
        self.contains(entity)
            .then(|| self.locations[entity.index as usize])
    }

    /// Records where a live handle's entity now is. Panics if the handle is stale.
    #[inline]
    pub fn set_location(&mut self, entity: Entity, location: Location) {
        assert!(
            self.contains(entity),
            "set_location on a stale handle: {entity:?}"
        );
        self.locations[entity.index as usize] = location;
    }

    /// For tests of slot retirement, which would otherwise take 2^32 frees.
    #[doc(hidden)]
    pub fn set_generation_for_test(&mut self, index: u32, generation: u32) {
        self.generations[index as usize] = generation;
    }
}
