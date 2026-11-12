//! Sections of a piece and the transitions between them (3d part B; `DECISIONS.md`, "3d's
//! remaining parts, the design questions", Q1: a full transition matrix; design
//! `docs/design/3d-audio-rest.md`, step 1).
//!
//! A [`Score`] names the sections of one piece of music (each a looped run of frames on one
//! beat grid) and holds a rule for every ordered pair of different sections: when the change
//! lands (now, next beat, next bar, the section's end), how it fades (a cut, in, out or
//! cross) and where the new section is entered (its start, the same place in the bar, or
//! where it was last left).
//!
//! A [`Conductor`] plays a score on two music players in turn. A player is fed seconds ahead
//! of its playhead, so one player can't jump to another section on a beat; instead the
//! section coming in is fed to the idle player, which starts on the beat the old one is
//! stopped on, with the graph's own quantized commands. Positions are predicted from the
//! players' taken frames and the beat grid (Q4), with the graph's arithmetic
//! ([`crate::music::frames_until`]), so "the same place" is exact unless the music underruns
//! between the change being asked for and its landing.
//!
//! Nothing here touches the audio thread: a [`Plan`] is a feed and commands for the game
//! thread to apply.

use crate::command::Command;
use crate::gain::Gain;
use crate::music::{
    FadeCurve, MusicAction, MusicId, MusicTrack, MusicWhen, beat_frames, frames_until,
};

/// A section, by its index in [`Score::sections`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SectionId(pub u16);

/// One section: frames `start..end` of the piece, played as a loop.
#[derive(Clone, Debug, PartialEq)]
pub struct Section {
    pub name: String,
    pub start: u32,
    pub end: u32,
}

impl Section {
    pub fn new(name: &str, start: u32, end: u32) -> Section {
        Section {
            name: name.to_string(),
            start,
            end,
        }
    }

    fn len(&self) -> u32 {
        self.end - self.start
    }
}

/// When a change of section lands, on the playing section's grid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quantize {
    Now,
    Beat,
    Bar,
    /// The playing section's end (its loop seam).
    End,
}

/// How a change of section sounds. Seconds are at least the graph's ramp.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Fade {
    /// The old section stops and the new one starts at full level, together.
    Cut,
    /// The old section stops; the new one fades in over the seconds.
    In(f32),
    /// The new section starts at full level; the old one fades out over the seconds.
    Out(f32),
    /// Both, over the same seconds.
    Cross(f32),
}

impl Fade {
    fn seconds(self) -> f32 {
        match self {
            Fade::Cut => 0.0,
            Fade::In(s) | Fade::Out(s) | Fade::Cross(s) => s,
        }
    }
}

/// Where the new section is entered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Enter {
    /// Its start.
    Start,
    /// As far into it as the old section had played at the landing (wrapped to its length).
    Same,
    /// Where it was last left; its start if it never played.
    Previous,
}

/// The rule for one change of section.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transition {
    pub when: Quantize,
    pub fade: Fade,
    pub curve: FadeCurve,
    pub enter: Enter,
}

impl Transition {
    /// Lands on `when`, fades by `fade` along an equal-power curve and enters at the start.
    pub fn new(when: Quantize, fade: Fade) -> Transition {
        Transition {
            when,
            fade,
            curve: FadeCurve::EqualPower,
            enter: Enter::Start,
        }
    }

    pub fn curve(mut self, curve: FadeCurve) -> Transition {
        self.curve = curve;
        self
    }

    pub fn enter(mut self, enter: Enter) -> Transition {
        self.enter = enter;
        self
    }
}

/// Why a score can't be played.
#[derive(Clone, Debug, PartialEq)]
pub enum ScoreError {
    NoSections,
    /// More sections than a [`SectionId`] holds.
    TooManySections,
    /// A section that is empty or runs backwards.
    EmptySection(SectionId),
    DuplicateName(SectionId),
    /// A tempo that isn't finite and above 0, or no beats in a bar.
    BadGrid,
    /// A pair of different sections with no rule: the matrix is full (Q1).
    MissingRule {
        from: SectionId,
        to: SectionId,
    },
    /// A fade whose seconds aren't finite and at least 0.
    BadFade {
        from: SectionId,
        to: SectionId,
    },
}

/// One piece's sections on one beat grid, with the full matrix of rules between them.
#[derive(Clone, Debug, PartialEq)]
pub struct Score {
    pub sections: Vec<Section>,
    pub bpm: f32,
    pub beats_per_bar: u8,
    /// The position of the first beat of the first bar, in frames of the piece.
    pub first_beat: u32,
    /// Row `from`, column `to`; the diagonal is unused.
    rules: Vec<Option<Transition>>,
}

impl Score {
    pub fn new(sections: Vec<Section>, bpm: f32, beats_per_bar: u8, first_beat: u32) -> Score {
        let n = sections.len();
        Score {
            sections,
            bpm,
            beats_per_bar,
            first_beat,
            rules: vec![None; n * n],
        }
    }

    /// Sets the rule from one section to another (by name); a name that isn't a section is
    /// ignored here and shows as a missing rule in [`Score::check`].
    pub fn rule(mut self, from: &str, to: &str, transition: Transition) -> Score {
        if let (Some(from), Some(to)) = (self.find(from), self.find(to)) {
            let n = self.sections.len();
            self.rules[from.0 as usize * n + to.0 as usize] = Some(transition);
        }
        self
    }

    /// Sets the same rule for every pair that has none yet.
    pub fn rest(mut self, transition: Transition) -> Score {
        let n = self.sections.len();
        for from in 0..n {
            for to in 0..n {
                if from != to && self.rules[from * n + to].is_none() {
                    self.rules[from * n + to] = Some(transition);
                }
            }
        }
        self
    }

    pub fn find(&self, name: &str) -> Option<SectionId> {
        self.sections
            .iter()
            .position(|s| s.name == name)
            .map(|i| SectionId(i as u16))
    }

    /// The rule from one section to another; `None` for a section to itself.
    pub fn transition(&self, from: SectionId, to: SectionId) -> Option<Transition> {
        let n = self.sections.len();
        let (from, to) = (from.0 as usize, to.0 as usize);
        if from == to || from >= n || to >= n {
            return None;
        }
        self.rules[from * n + to]
    }

    /// Whether the score can be played: sections, a grid, and a valid rule for every pair.
    pub fn check(&self) -> Result<(), ScoreError> {
        let n = self.sections.len();
        if n == 0 {
            return Err(ScoreError::NoSections);
        }
        if n > u16::MAX as usize {
            return Err(ScoreError::TooManySections);
        }
        if !(self.bpm.is_finite() && self.bpm > 0.0) || self.beats_per_bar == 0 {
            return Err(ScoreError::BadGrid);
        }
        for (i, s) in self.sections.iter().enumerate() {
            let id = SectionId(i as u16);
            if s.end <= s.start {
                return Err(ScoreError::EmptySection(id));
            }
            if self.sections[..i].iter().any(|t| t.name == s.name) {
                return Err(ScoreError::DuplicateName(id));
            }
        }
        for from in 0..n {
            for to in 0..n {
                if from == to {
                    continue;
                }
                let (f, t) = (SectionId(from as u16), SectionId(to as u16));
                let Some(rule) = self.rules[from * n + to] else {
                    return Err(ScoreError::MissingRule { from: f, to: t });
                };
                let seconds = rule.fade.seconds();
                if !(seconds.is_finite() && seconds >= 0.0) {
                    return Err(ScoreError::BadFade { from: f, to: t });
                }
            }
        }
        Ok(())
    }

    /// The track a player is given for a section: its loop on the score's grid.
    pub fn track(&self, section: SectionId) -> MusicTrack {
        let s = &self.sections[section.0 as usize];
        MusicTrack::looped(s.start, s.end).grid(self.bpm, self.beats_per_bar, self.first_beat)
    }

    /// The frame of the piece where beat `beat` (counted from the first beat) falls, at
    /// `sample_rate`: for laying sections out on bars.
    pub fn beat_frame(&self, beat: u32, sample_rate: u32) -> u32 {
        let unit = 60.0 * sample_rate as f64 / self.bpm as f64;
        self.first_beat + libm::round(beat as f64 * unit) as u32
    }
}

/// What the game thread reads before asking the conductor anything: the audio clock and
/// each player's taken frames ([`MusicMeter::taken`](crate::MusicMeter::taken)), read
/// together.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Clock {
    /// The device frame the graph has rendered up to.
    pub now: u64,
    /// Each of the conductor's two players' taken frames, in the order it was given them.
    pub taken: [u64; 2],
}

/// The idle player's new stream: seek its source to `entry`, then
/// [`MusicFeeder::start_at`](crate::MusicFeeder::start_at) with `track` and `entry`, and
/// keep pumping it as usual.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Feed {
    pub player: MusicId,
    pub track: MusicTrack,
    pub entry: u32,
}

/// One change of section for the game thread to carry out: the feed first, then the
/// commands, each at its time.
#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    pub feed: Feed,
    pub commands: Vec<(Command, Option<u64>)>,
    /// The section coming in.
    pub to: SectionId,
    /// Where the change is predicted to land, in the outgoing section's track positions
    /// (`None` for the first section).
    pub lands_at: Option<u64>,
}

/// The playing section.
#[derive(Clone, Copy, Debug)]
struct Playing {
    section: SectionId,
    /// Which of the two players.
    player: usize,
    /// The track position of its first frame.
    entry: u32,
    /// Its player's taken frames when it was fed.
    taken_from: u64,
}

/// Plays a [`Score`] on two music players in turn (see the module's notes).
#[derive(Clone, Debug)]
pub struct Conductor {
    score: Score,
    players: [MusicId; 2],
    sample_rate: u32,
    /// How far ahead of the clock a change is timed, in frames, so its commands and the new
    /// player's first frames reach the graph before it lands.
    lead: u64,
    playing: Option<Playing>,
    /// How far into each section it was last left.
    left: Vec<u32>,
    /// The device frame until which the last change is still sounding (its landing and
    /// fade); a change asked for before then waits.
    busy_until: u64,
    /// A change asked for while busy: the latest one wins.
    waiting: Option<SectionId>,
    /// The device frame until which each player should be fed: the playing one always, an
    /// outgoing one until its fade has played, and then neither, so its ring is empty when it
    /// is next used and its taken frames count only what it played.
    feed_until: [u64; 2],
    /// The section going out while a change is pending, and the device frame the change is
    /// predicted to land on (the first section's start, for the first).
    outgoing: Option<Playing>,
    lands: u64,
}

/// A conductor's default lead: 100 ms.
pub const DEFAULT_LEAD_SECONDS: f32 = 0.1;

impl Conductor {
    /// A conductor of `score` on `players`, which should be two players of the same stems
    /// on the same bus, both fed from the piece. Fails if the score doesn't check.
    pub fn new(
        score: Score,
        players: [MusicId; 2],
        sample_rate: u32,
    ) -> Result<Conductor, ScoreError> {
        score.check()?;
        let n = score.sections.len();
        Ok(Conductor {
            score,
            players,
            sample_rate,
            lead: libm::round(DEFAULT_LEAD_SECONDS as f64 * sample_rate as f64) as u64,
            playing: None,
            left: vec![0; n],
            busy_until: 0,
            waiting: None,
            feed_until: [0, 0],
            outgoing: None,
            lands: 0,
        })
    }

    /// Sets the lead (see [`DEFAULT_LEAD_SECONDS`]).
    pub fn lead_seconds(mut self, seconds: f32) -> Conductor {
        self.lead = libm::round(seconds.max(0.0) as f64 * self.sample_rate as f64) as u64;
        self
    }

    pub fn score(&self) -> &Score {
        &self.score
    }

    /// The section playing, or coming in.
    pub fn section(&self) -> Option<SectionId> {
        self.playing.map(|p| p.section)
    }

    /// The player the section playing (or coming in) is on.
    pub fn player(&self) -> Option<MusicId> {
        self.playing.map(|p| self.players[p.player])
    }

    /// Asks for `to`. Returns the plan if the change can start now; a change asked for while
    /// the last is still sounding waits for [`Conductor::update`]. Asking for the section
    /// already playing (or coming in) does nothing.
    pub fn go(&mut self, to: SectionId, clock: Clock) -> Option<Plan> {
        if to.0 as usize >= self.score.sections.len() {
            return None;
        }
        if self.section() == Some(to) {
            self.waiting = None;
            return None;
        }
        if clock.now < self.busy_until {
            self.waiting = Some(to);
            return None;
        }
        self.waiting = None;
        Some(self.change(to, clock))
    }

    /// Starts a change asked for while the last was sounding, once it has finished.
    pub fn update(&mut self, clock: Clock) -> Option<Plan> {
        let to = self.waiting?;
        if clock.now < self.busy_until {
            return None;
        }
        self.waiting = None;
        if self.section() == Some(to) {
            return None;
        }
        Some(self.change(to, clock))
    }

    /// Which of the two players the game thread should keep feeding (pumping its
    /// [`MusicFeeder`](crate::MusicFeeder)) at `clock`. A player that isn't fed must not be:
    /// frames left in a stopped player's ring are counted as taken when it starts again, which
    /// would throw off the predicted position.
    pub fn feeding(&self, clock: Clock) -> [bool; 2] {
        [
            clock.now < self.feed_until[0],
            clock.now < self.feed_until[1],
        ]
    }

    /// The playing section's track position at `clock`, predicted from its taken frames.
    pub fn position(&self, clock: Clock) -> Option<u64> {
        Some(self.position_of(self.playing?, clock))
    }

    fn position_of(&self, p: Playing, clock: Clock) -> u64 {
        let s = &self.score.sections[p.section.0 as usize];
        let played = clock.taken[p.player].saturating_sub(p.taken_from);
        wrap(p.entry as u64 + played, s)
    }

    /// The device frame of the sounding section's next beat, bar or end at least the lead
    /// after `clock` (the clock plus the lead for `Now`), predicted as a change's landing is:
    /// for timing a stinger, which the graph can't quantize. Before a change lands, the
    /// outgoing section is the one sounding. `None` before any section was asked for.
    pub fn next(&self, when: Quantize, clock: Clock) -> Option<u64> {
        let pending = clock.now < self.lands;
        let sounding = match self.outgoing {
            Some(old) if pending => old,
            _ => self.playing?,
        };
        // The first section before it has started: its grid counts from its start.
        let start = if pending && self.outgoing.is_none() {
            self.lands
        } else {
            clock.now
        };
        // At least the lead ahead, so a sound timed for it reaches the graph first.
        let start = start + self.lead;
        let position = wrap(
            self.position_of(sounding, clock) + self.lead,
            &self.score.sections[sounding.section.0 as usize],
        );
        let track = self.score.track(sounding.section);
        let player = self.players[sounding.player];
        let when = match when {
            Quantize::Now => return Some(start),
            Quantize::Beat => MusicWhen::Beat(player),
            Quantize::Bar => MusicWhen::Bar(player),
            Quantize::End => MusicWhen::End(player),
        };
        let wait = frames_until(
            &track,
            beat_frames(&track, self.sample_rate),
            position,
            when,
        )
        .unwrap_or(0);
        Some(start + wait)
    }

    fn change(&mut self, to: SectionId, clock: Clock) -> Plan {
        let at = clock.now + self.lead;
        let to_section = &self.score.sections[to.0 as usize];
        let Some(playing) = self.playing else {
            // The first section: player 0, at its start, now.
            let player = self.players[0];
            let entry = to_section.start;
            self.playing = Some(Playing {
                section: to,
                player: 0,
                entry,
                taken_from: clock.taken[0],
            });
            self.busy_until = at;
            self.lands = at;
            self.outgoing = None;
            self.feed_until = [u64::MAX, 0];
            return Plan {
                feed: Feed {
                    player,
                    track: self.score.track(to),
                    entry,
                },
                commands: vec![(
                    Command::Music {
                        when: MusicWhen::Now,
                        action: MusicAction::Play { player },
                    },
                    Some(at),
                )],
                to,
                lands_at: None,
            };
        };
        let rule = self
            .score
            .transition(playing.section, to)
            .expect("a checked score has every rule");
        let from_section = &self.score.sections[playing.section.0 as usize];
        let old = self.players[playing.player];
        let next_index = 1 - playing.player;
        let new = self.players[next_index];

        // Where the old section's playhead is when the commands are looked at, and how far it
        // plays on to the landing: the graph's own arithmetic.
        let track = self.score.track(playing.section);
        let ahead = at.saturating_sub(clock.now);
        let position = self.position(clock).unwrap_or(0) + ahead;
        let position = wrap(position, from_section);
        let when = match rule.when {
            Quantize::Now => MusicWhen::Now,
            Quantize::Beat => MusicWhen::Beat(old),
            Quantize::Bar => MusicWhen::Bar(old),
            Quantize::End => MusicWhen::End(old),
        };
        let wait = frames_until(
            &track,
            beat_frames(&track, self.sample_rate),
            position,
            when,
        )
        .unwrap_or(0);
        let lands_at = wrap(position + wait, from_section);
        let into_old = (lands_at - from_section.start as u64) as u32;
        self.left[playing.section.0 as usize] = into_old;

        let into_new = match rule.enter {
            Enter::Start => 0,
            Enter::Same => into_old % to_section.len(),
            Enter::Previous => self.left[to.0 as usize] % to_section.len(),
        };
        let entry = to_section.start + into_new;

        let seconds = rule.fade.seconds();
        let (fade_in, fade_out) = match rule.fade {
            Fade::Cut => (false, false),
            Fade::In(_) => (true, false),
            Fade::Out(_) => (false, true),
            Fade::Cross(_) => (true, true),
        };
        let music = |when: MusicWhen, action: MusicAction| Command::Music { when, action };
        let mut commands = vec![(
            // At once, while the new player is stopped: its level before it starts.
            music(
                MusicWhen::Now,
                MusicAction::Gain {
                    player: new,
                    gain: Gain::linear(if fade_in { 0.0 } else { 1.0 }),
                    seconds: 0.0,
                    curve: rule.curve,
                },
            ),
            None,
        )];
        commands.push((music(when, MusicAction::Play { player: new }), Some(at)));
        if fade_in {
            commands.push((
                music(
                    when,
                    MusicAction::Gain {
                        player: new,
                        gain: Gain::linear(1.0),
                        seconds,
                        curve: rule.curve,
                    },
                ),
                Some(at),
            ));
        }
        commands.push((
            music(
                when,
                MusicAction::Stop {
                    player: old,
                    seconds: if fade_out { seconds } else { 0.0 },
                    curve: rule.curve,
                },
            ),
            Some(at),
        ));

        self.outgoing = Some(playing);
        self.lands = at + wait;
        self.playing = Some(Playing {
            section: to,
            player: next_index,
            entry,
            taken_from: clock.taken[next_index],
        });
        let fade_frames = libm::round(seconds as f64 * self.sample_rate as f64) as u64;
        self.feed_until[playing.player] = at + wait + fade_frames;
        self.feed_until[next_index] = u64::MAX;
        // The outgoing player halts a ramp after its fade, and the next change must not reuse it
        // before: the lead, and a settle of 10 ms whatever the lead, cover that.
        let settle = u64::from(self.sample_rate / 100);
        self.busy_until = at + wait + fade_frames + self.lead + settle;
        Plan {
            feed: Feed {
                player: new,
                track: self.score.track(to),
                entry,
            },
            commands,
            to,
            lands_at: Some(lands_at),
        }
    }
}

/// A track position wrapped into a section's loop (positions before its start count as its
/// start).
fn wrap(position: u64, section: &Section) -> u64 {
    let (start, end) = (section.start as u64, section.end as u64);
    if position < end {
        return position.max(start);
    }
    start + (position - end) % (end - start)
}
