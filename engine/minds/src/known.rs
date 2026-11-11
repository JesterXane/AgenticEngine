//! The known entities part: which places, people and things an NPC has heard of.
//!
//! Decided Nov 10 (`DECISIONS.md`, "Living Minds known entities, step 7"):
//! - **A knowable entity is one the game's data names.** Its number is fixed for the whole game,
//!   so a save, a trained dialogue model and the lexicon all mean the same entity by it.
//! - **Regions come first,** numbered by region id. Then each kind in the world document has a
//!   block as long as its `max`, and an entity's number is its block's start plus its place in the
//!   start document's list for its kind.
//! - **One bit per number** in each NPC's [`KnownEntities`]. Bits are set and never cleared.
//! - Something spawned with no number can't be known or named. It can still be seen and feared.
//!
//! The part's set is [`Part::KnownEntities`](crate::Part::KnownEntities). It has no system yet:
//! perception and gossip are what set bits. Details: `docs/spec/minds.md`.

use engine_ecs::component::{Component, Storage};

use crate::data::{KindId, WorldSchema};
use crate::geography::{Geography, RegionId};
use crate::start::StartState;

/// The kind every region's number belongs to.
const REGION_KIND: &str = "region";

/// A knowable entity's number: fixed by the game's data, the same in every run.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EntityNumber(pub u32);

/// The number an ECS entity is known by. A component: an entity without one can't be known.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WorldNumber(pub EntityNumber);

impl Component for WorldNumber {}

/// One kind's block of numbers.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Block {
    kind: String,
    start: u32,
    len: u32,
    /// The named entities, by their place in the block.
    names: Vec<String>,
    /// Where each named entity is usually found, if the start document says.
    homes: Vec<Option<RegionId>>,
    /// The kind's id in the world document. Regions have none.
    kind_id: Option<KindId>,
}

/// Every knowable entity's number, built from a game's geography, world and start documents.
///
/// A resource. Regions take the first numbers; each kind's block follows, in the world
/// document's order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EntityNumbers {
    blocks: Vec<Block>,
    count: u32,
}

impl EntityNumbers {
    /// Numbers a game's entities. The three documents are the ones that parsed together.
    pub fn new(geography: &Geography, world: &WorldSchema, start: &StartState) -> EntityNumbers {
        let regions: Vec<String> = geography
            .regions()
            .iter()
            .map(|region| region.name.clone())
            .collect();
        let mut blocks = vec![Block {
            kind: REGION_KIND.to_string(),
            start: 0,
            len: regions.len() as u32,
            homes: vec![None; regions.len()],
            names: regions,
            kind_id: None,
        }];
        let mut next = blocks[0].len;
        for (place, kind) in world.kinds().iter().enumerate() {
            let names = start.entities(&kind.name).to_vec();
            blocks.push(Block {
                kind: kind.name.clone(),
                start: next,
                len: kind.max,
                homes: names.iter().map(|name| start.home(name)).collect(),
                names,
                kind_id: Some(KindId(place as u16)),
            });
            next += kind.max;
        }
        EntityNumbers {
            blocks,
            count: next,
        }
    }

    /// How many numbers there are: one per region, plus every kind's `max`.
    pub fn count(&self) -> u32 {
        self.count
    }

    /// The size of one NPC's known-entity set: a bit per number, rounded up to whole bytes.
    pub fn bytes(&self) -> usize {
        (self.count as usize).div_ceil(8)
    }

    /// A region's number, which is its id. Nothing for an id past the geography's regions.
    pub fn of_region(&self, region: RegionId) -> Option<EntityNumber> {
        let number = u32::from(region.0);
        (number < self.blocks[0].len).then_some(EntityNumber(number))
    }

    /// The number of the entity or region with this name.
    pub fn named(&self, name: &str) -> Option<EntityNumber> {
        self.blocks.iter().find_map(|block| {
            block
                .names
                .iter()
                .position(|known| known == name)
                .map(|place| EntityNumber(block.start + place as u32))
        })
    }

    fn block_of(&self, number: EntityNumber) -> Option<&Block> {
        self.blocks
            .iter()
            .find(|block| number.0 >= block.start && number.0 - block.start < block.len)
    }

    /// A number's name. Nothing for a spare number in a kind's block, or one past the end.
    pub fn name(&self, number: EntityNumber) -> Option<&str> {
        let block = self.block_of(number)?;
        block
            .names
            .get((number.0 - block.start) as usize)
            .map(String::as_str)
    }

    /// The kind a number belongs to: `region`, or a kind from the world document.
    pub fn kind_of(&self, number: EntityNumber) -> Option<&str> {
        self.block_of(number).map(|block| block.kind.as_str())
    }

    /// The id of the kind a number belongs to. Nothing for a region, or a number past the end.
    pub fn kind_id(&self, number: EntityNumber) -> Option<KindId> {
        self.block_of(number).and_then(|block| block.kind_id)
    }

    /// The region a named entity is usually found in, if the start document gives it a home.
    pub fn home(&self, number: EntityNumber) -> Option<RegionId> {
        let block = self.block_of(number)?;
        block
            .homes
            .get((number.0 - block.start) as usize)
            .copied()
            .flatten()
    }
}

/// Which entities an NPC has heard of: one bit per [`EntityNumber`].
///
/// A component, in a sparse set. Its size is fixed per game: [`EntityNumbers::bytes`]. Perception
/// and gossip set bits, and nothing clears one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KnownEntities {
    bits: Box<[u8]>,
    /// How many numbers the game has. Bits past it, in the last byte, are never set.
    numbers: u32,
}

impl Component for KnownEntities {
    const STORAGE: Storage = Storage::Sparse;
}

impl KnownEntities {
    /// An NPC that has heard of nothing, sized for the game's numbers.
    pub fn new(numbers: &EntityNumbers) -> KnownEntities {
        KnownEntities {
            bits: vec![0; numbers.bytes()].into_boxed_slice(),
            numbers: numbers.count(),
        }
    }

    /// The set's size in bytes.
    pub fn size_in_bytes(&self) -> usize {
        self.bits.len()
    }

    /// Whether the NPC has heard of the entity. A number past the game's is never known.
    pub fn knows(&self, number: EntityNumber) -> bool {
        number.0 < self.numbers && self.bits[(number.0 / 8) as usize] & (1 << (number.0 % 8)) != 0
    }

    /// The NPC hears of the entity. Returns whether that was news. A number past the game's can't
    /// be learned.
    pub fn learn(&mut self, number: EntityNumber) -> bool {
        if number.0 >= self.numbers || self.knows(number) {
            return false;
        }
        self.bits[(number.0 / 8) as usize] |= 1 << (number.0 % 8);
        true
    }

    /// How many entities the NPC has heard of.
    pub fn count(&self) -> u32 {
        self.bits.iter().map(|byte| byte.count_ones()).sum()
    }

    /// The share of the game's entities the NPC has heard of, from 0 to 1.
    pub fn share(&self) -> f32 {
        if self.numbers == 0 {
            0.0
        } else {
            self.count() as f32 / self.numbers as f32
        }
    }

    /// Every entity the NPC has heard of, in number order.
    pub fn iter(&self) -> impl Iterator<Item = EntityNumber> + '_ {
        (0..self.numbers)
            .map(EntityNumber)
            .filter(|&number| self.knows(number))
    }
}
