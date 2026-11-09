//! A tiny game for the behavior tests: actions, conditions and inputs as enums, answered by a
//! plain struct.

#![allow(dead_code)]

use std::cell::Cell;

use engine_behavior::{BrainState, Context, Dice, Node, Status, Tree};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Walk,
    Eat,
    Flee,
    Sleep,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cond {
    Hungry,
    Scared,
    Yes,
    No,
    /// Counts how often it is asked, then succeeds.
    CountA,
    CountB,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum In {
    Hunger,
    Fear,
    Raw,
}

pub type N = Node<Act, Cond, In>;
pub type T = Tree<Act, Cond, In>;

#[derive(Debug, Default)]
pub struct Ctx {
    pub hungry: bool,
    pub scared: bool,
    pub hunger: f64,
    pub fear: f64,
    pub raw: f64,
    pub count_a: Cell<u32>,
    pub count_b: Cell<u32>,
}

impl Context<Cond, In> for Ctx {
    fn condition(&self, c: &Cond) -> bool {
        match c {
            Cond::Hungry => self.hungry,
            Cond::Scared => self.scared,
            Cond::Yes => true,
            Cond::No => false,
            Cond::CountA => {
                self.count_a.set(self.count_a.get() + 1);
                true
            }
            Cond::CountB => {
                self.count_b.set(self.count_b.get() + 1);
                true
            }
        }
    }

    fn input(&self, k: &In) -> f64 {
        match k {
            In::Hunger => self.hunger,
            In::Fear => self.fear,
            In::Raw => self.raw,
        }
    }
}

pub fn build(root: N) -> T {
    match Tree::build(root) {
        Ok(tree) => tree,
        Err(errors) => panic!("{errors:?}"),
    }
}

pub fn dice(step: u32) -> Dice {
    Dice {
        seed: 99,
        entity: 0,
        step,
    }
}

/// One tick: the root's status and the intent afterwards.
pub fn tick(tree: &T, brain: &mut BrainState, ctx: &Ctx) -> (Status, Option<Act>) {
    let step = brain.ticks();
    let status = tree.tick(brain, ctx, dice(step));
    (status, tree.intent(brain).copied())
}

/// Ticks once per entry of `reports`; after each tick, the game reports that entry (if any)
/// for the intent.
pub fn script(tree: &T, ctx: &Ctx, reports: &[Option<Status>]) -> Vec<(Status, Option<Act>)> {
    let mut brain = tree.brain();
    reports
        .iter()
        .map(|report| {
            let out = tick(tree, &mut brain, ctx);
            if let Some(r) = report {
                brain.report(*r);
            }
            out
        })
        .collect()
}
