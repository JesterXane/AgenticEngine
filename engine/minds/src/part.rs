//! The parts of Living Minds a game can use separately.

/// One part of Living Minds: its own component (or few) and its own system set.
///
/// The ten parts and their order are the owner's (`DECISIONS.md`, "Living Minds joins track G").
/// Each is built in its own step of the phase plan, so most have no components or systems yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Part {
    /// Drives, moods and traits, with decay.
    Feelings,
    /// One feeling per region, from fear to comfort.
    PlaceFeelings,
    /// Trust, affection and fear toward other NPCs.
    Relationships,
    /// Which places, people and items an NPC has heard of.
    KnownEntities,
    /// Salient memories, and the salience net that admits them.
    Episodes,
    /// Feelings and knowledge passing between NPCs that meet.
    Gossip,
    /// The decision layer: the reference mind, and later the neural policy.
    Decisions,
    /// Inner weather and the impulses it fires.
    InnerWeather,
    /// The planner that turns a goal into steps.
    Planner,
    /// Speech generated from an NPC's state.
    Dialogue,
}

impl Part {
    /// Every part, in the order they were decided.
    pub const ALL: [Part; 10] = [
        Part::Feelings,
        Part::PlaceFeelings,
        Part::Relationships,
        Part::KnownEntities,
        Part::Episodes,
        Part::Gossip,
        Part::Decisions,
        Part::InnerWeather,
        Part::Planner,
        Part::Dialogue,
    ];

    /// The name of the part's system set, for `in_set`, `after` and `before`.
    ///
    /// The `minds.` prefix and the wording are an implementation choice, not the owner's.
    pub const fn set_name(self) -> &'static str {
        match self {
            Part::Feelings => "minds.feelings",
            Part::PlaceFeelings => "minds.place_feelings",
            Part::Relationships => "minds.relationships",
            Part::KnownEntities => "minds.known_entities",
            Part::Episodes => "minds.episodes",
            Part::Gossip => "minds.gossip",
            Part::Decisions => "minds.decisions",
            Part::InnerWeather => "minds.inner_weather",
            Part::Planner => "minds.planner",
            Part::Dialogue => "minds.dialogue",
        }
    }
}
