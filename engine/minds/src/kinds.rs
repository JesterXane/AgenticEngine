//! Different kinds of mind in one engine (`DECISIONS.md`, Nov 30, "The class says what it has").
//!
//! A personality class may say what it has: `"has": { "drives": [...], "moods": [...], "parts":
//! [...] }`, the parts among `chats`, `gatherings`, `planning` and `home`. A class that says
//! nothing has everything. A mind of a class that says gets [`Lacks`]:
//!
//! - **a lacked drive stays met and a lacked mood at nothing** ([`hold_lacks`], just before
//!   `decide`), and the panel shows neither;
//! - **without chatting** it gets no chat clock, so it never gossips;
//! - **without gatherings** it knows of none, and is drawn to none;
//! - **without planning** it plans none;
//! - **acts:** an affordance may name the kinds that do it (`"by"`); one naming none is open to a
//!   mind that has every drive it serves ([`Affordance::open_to`](crate::affordances::Affordance::open_to)).
//!
//! Details: `docs/spec/minds.md`.

use engine_ecs::component::Component;
use engine_ecs::query::Query;

use crate::data::{Has, MAX_DRIVES, MAX_MOODS};
use crate::feelings::{Drives, Moods};

/// What a mind's class lacks. A component, on a mind whose class says what it has.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lacks {
    /// The drives it lacks, in the feelings document's order.
    pub drives: [bool; MAX_DRIVES],
    /// The moods it lacks.
    pub moods: [bool; MAX_MOODS],
    /// Whether it lacks chatting, gatherings, planning, a home.
    pub chats: bool,
    pub gatherings: bool,
    pub planning: bool,
    pub home: bool,
}

impl Component for Lacks {}

impl Lacks {
    /// What a class that says what it has lacks.
    pub fn of(has: &Has) -> Lacks {
        let mut drives = [false; MAX_DRIVES];
        for (at, had) in has.drives.iter().enumerate().take(MAX_DRIVES) {
            drives[at] = !had;
        }
        let mut moods = [false; MAX_MOODS];
        for (at, had) in has.moods.iter().enumerate().take(MAX_MOODS) {
            moods[at] = !had;
        }
        Lacks {
            drives,
            moods,
            chats: !has.chats,
            gatherings: !has.gatherings,
            planning: !has.planning,
            home: !has.home,
        }
    }

    /// Holds what it lacks where it stays: each lacked drive met, each lacked mood at nothing.
    pub fn hold(&self, drives: Option<&mut Drives>, moods: Option<&mut Moods>) {
        if let Some(drives) = drives {
            for (at, lacked) in self.drives.iter().enumerate() {
                if *lacked {
                    drives.set(at, 1.0);
                }
            }
        }
        if let Some(moods) = moods {
            for (at, lacked) in self.moods.iter().enumerate() {
                if *lacked {
                    moods.set(at, 0.0);
                }
            }
        }
    }
}

/// Holds every mind's lacked drives met and its lacked moods at nothing, whatever faded or was
/// added since.
///
/// A game adds it to a step phase, in the decisions set, just before `decide`, **without tick
/// rates**.
pub fn hold_lacks(mut minds: Query<(&Lacks, Option<&mut Drives>, Option<&mut Moods>)>) {
    minds.for_each(|(lacks, drives, moods)| lacks.hold(drives, moods));
}
