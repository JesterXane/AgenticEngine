//! The music director: game events, game state and the listener's position become section
//! changes, stingers and stem gains, once per fixed step (3d step 2; `DECISIONS.md`, "3d's
//! remaining parts, the design questions", Q2 and Q3; design `docs/design/3d-audio-rest.md`).
//!
//! It runs on the game thread inside the simulation's step, from data the step already has
//! (its outbox events, named values such as a threat level, the listener's position), so the
//! same inputs always give the same commands: it is replayable, and the CPU owns gameplay.
//! It owns a [`Conductor`] and hands back a [`Cue`] for the game thread to carry out.
//!
//! - **Event rules** ask for a section when an event is in the step's events; the last match
//!   wins.
//! - **State rules** ask for a section when a named value crosses a threshold: on the edge,
//!   the step the condition becomes true, so a state that holds doesn't undo what an event
//!   asked for. Event rules win over state rules in the same step.
//! - **Stingers** are sounds an event plays on the sounding section's next beat, bar or end,
//!   timed by prediction ([`Conductor::next`]) since the graph quantizes only music actions.
//! - **Stem curves** set a stem's gain from the listener's position (its distance to a point,
//!   or one coordinate), piecewise-linear between points; the gain is sent to both players
//!   as a linear ramp over one step whenever it changes, so it moves at step rate with no
//!   steps in between.

use crate::command::Command;
use crate::gain::Gain;
use crate::music::{FadeCurve, MusicAction, MusicId, MusicWhen};
use crate::sections::{Clock, Conductor, Plan, Quantize, SectionId};

/// When a state rule's value counts as true.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Condition {
    /// Strictly above.
    Above(f32),
    /// Strictly below.
    Below(f32),
}

impl Condition {
    fn holds(self, value: f32) -> bool {
        match self {
            Condition::Above(t) => value > t,
            Condition::Below(t) => value < t,
        }
    }
}

#[derive(Clone, Debug)]
struct StateRule {
    value: String,
    condition: Condition,
    to: SectionId,
    /// Whether the condition held last step.
    held: bool,
}

/// What a stem curve reads from the listener's position.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Input {
    /// The distance to a point.
    Distance([f32; 2]),
    /// The x coordinate.
    X,
    /// The y coordinate.
    Y,
}

impl Input {
    fn read(self, listener: [f32; 2]) -> f32 {
        match self {
            Input::Distance([x, y]) => {
                let (dx, dy) = (listener[0] - x, listener[1] - y);
                libm::sqrtf(dx * dx + dy * dy)
            }
            Input::X => listener[0],
            Input::Y => listener[1],
        }
    }
}

/// A stem's gain as a piecewise-linear curve of the listener's position: `points` are
/// (input, linear gain) pairs in increasing input; before the first and after the last the
/// gain holds.
#[derive(Clone, Debug, PartialEq)]
pub struct StemCurve {
    pub stem: u8,
    pub input: Input,
    pub points: Vec<(f32, f32)>,
}

impl StemCurve {
    pub fn new(stem: u8, input: Input, points: Vec<(f32, f32)>) -> StemCurve {
        StemCurve {
            stem,
            input,
            points,
        }
    }

    /// The linear gain at a listener's position (1 for a curve with no points).
    pub fn gain(&self, listener: [f32; 2]) -> f32 {
        let x = self.input.read(listener);
        let Some(&(first_x, first_g)) = self.points.first() else {
            return 1.0;
        };
        if x <= first_x {
            return first_g;
        }
        for pair in self.points.windows(2) {
            let ((x0, g0), (x1, g1)) = (pair[0], pair[1]);
            if x <= x1 {
                if x1 <= x0 {
                    return g1;
                }
                return g0 + (g1 - g0) * (x - x0) / (x1 - x0);
            }
        }
        self.points[self.points.len() - 1].1
    }

    fn valid(&self) -> bool {
        self.points
            .iter()
            .all(|&(x, g)| x.is_finite() && g.is_finite() && g >= 0.0)
            && self.points.windows(2).all(|p| p[0].0 <= p[1].0)
    }
}

/// A stinger that came due this step: play `sound` (the game's id) at device frame `at`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hit {
    pub sound: u32,
    pub at: u64,
}

/// What a step asks of the game thread: the conductor's plan if a change starts (apply it
/// first), then the commands (stem gains), then the hits.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cue {
    pub plan: Option<Plan>,
    pub commands: Vec<(Command, Option<u64>)>,
    pub hits: Vec<Hit>,
}

/// Why a director rule was refused.
#[derive(Clone, Debug, PartialEq)]
pub enum DirectorError {
    /// A section name the score doesn't have.
    UnknownSection(String),
    /// A curve whose points aren't finite, increasing, with gains at least 0, or a stem past
    /// [`MOST_STEMS`](crate::MOST_STEMS).
    BadCurve,
    /// A step length that isn't finite and above 0.
    BadStep,
}

/// Gains closer than this to the last one sent aren't sent again.
const GAIN_EPSILON: f32 = 1e-4;

/// The music director (see the module's notes). `E` is the game's outbox event type.
#[derive(Clone, Debug)]
pub struct Director<E> {
    conductor: Conductor,
    players: [MusicId; 2],
    step_seconds: f32,
    events: Vec<(E, SectionId)>,
    states: Vec<StateRule>,
    stingers: Vec<(E, Quantize, u32)>,
    curves: Vec<StemCurve>,
    /// The gain last sent for each curve.
    sent: Vec<Option<f32>>,
}

impl<E: PartialEq> Director<E> {
    /// A director of `conductor`'s score, on `players` (the conductor's), stepping every
    /// `step_seconds` (the simulation's fixed step).
    pub fn new(
        conductor: Conductor,
        players: [MusicId; 2],
        step_seconds: f32,
    ) -> Result<Director<E>, DirectorError> {
        if !(step_seconds.is_finite() && step_seconds > 0.0) {
            return Err(DirectorError::BadStep);
        }
        Ok(Director {
            conductor,
            players,
            step_seconds,
            events: Vec::new(),
            states: Vec::new(),
            stingers: Vec::new(),
            curves: Vec::new(),
            sent: Vec::new(),
        })
    }

    pub fn conductor(&self) -> &Conductor {
        &self.conductor
    }

    fn section(&self, name: &str) -> Result<SectionId, DirectorError> {
        self.conductor
            .score()
            .find(name)
            .ok_or_else(|| DirectorError::UnknownSection(name.to_string()))
    }

    /// When `event` is in a step's events, ask for section `to`.
    pub fn on(&mut self, event: E, to: &str) -> Result<(), DirectorError> {
        let to = self.section(to)?;
        self.events.push((event, to));
        Ok(())
    }

    /// When the value named `value` comes to meet `condition`, ask for section `to`. A value
    /// missing from a step counts as not meeting it.
    pub fn when(
        &mut self,
        value: &str,
        condition: Condition,
        to: &str,
    ) -> Result<(), DirectorError> {
        let to = self.section(to)?;
        self.states.push(StateRule {
            value: value.to_string(),
            condition,
            to,
            held: false,
        });
        Ok(())
    }

    /// When `event` is in a step's events, play the game's sound `sound` on the sounding
    /// section's next `when`.
    pub fn stinger(&mut self, event: E, when: Quantize, sound: u32) {
        self.stingers.push((event, when, sound));
    }

    /// Adds a stem curve.
    pub fn curve(&mut self, curve: StemCurve) -> Result<(), DirectorError> {
        if !curve.valid() || u32::from(curve.stem) >= crate::music::MOST_STEMS {
            return Err(DirectorError::BadCurve);
        }
        self.curves.push(curve);
        self.sent.push(None);
        Ok(())
    }

    /// One fixed step: `events` from the step's outbox in order, `values` the named state,
    /// `listener` the listener's position, `clock` the audio clock read this step.
    pub fn step(
        &mut self,
        events: &[E],
        values: &[(&str, f32)],
        listener: [f32; 2],
        clock: Clock,
    ) -> Cue {
        let mut cue = Cue::default();

        // State rules fire on their edge; the last to fire wins among them.
        let mut asked = None;
        for rule in &mut self.states {
            let value = values
                .iter()
                .find(|(name, _)| *name == rule.value)
                .map(|&(_, v)| v);
            let holds = value.is_some_and(|v| rule.condition.holds(v));
            if holds && !rule.held {
                asked = Some(rule.to);
            }
            rule.held = holds;
        }
        // Events win over state; the last matching event wins among them.
        for event in events {
            for (on, to) in &self.events {
                if on == event {
                    asked = Some(*to);
                }
            }
        }
        cue.plan = match asked {
            Some(to) => self.conductor.go(to, clock),
            None => self.conductor.update(clock),
        };

        // Stem gains, to both players: the idle one takes them at once and keeps them.
        for (i, curve) in self.curves.iter().enumerate() {
            let gain = curve.gain(listener);
            if self.sent[i].is_some_and(|last| (last - gain).abs() <= GAIN_EPSILON) {
                continue;
            }
            self.sent[i] = Some(gain);
            for player in self.players {
                cue.commands.push((
                    Command::Music {
                        when: MusicWhen::Now,
                        action: MusicAction::StemGain {
                            player,
                            stem: curve.stem,
                            gain: Gain::linear(gain),
                            seconds: self.step_seconds,
                            curve: FadeCurve::Linear,
                        },
                    },
                    None,
                ));
            }
        }

        // Stingers, after any change was asked for, so they land on the music sounding then.
        for event in events {
            for (on, when, sound) in &self.stingers {
                if on == event
                    && let Some(at) = self.conductor.next(*when, clock)
                {
                    cue.hits.push(Hit { sound: *sound, at });
                }
            }
        }
        cue
    }
}
