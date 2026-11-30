//! The runner (track D+Q step 5b): a script run over a game.
//!
//! Before each step, the inputs whose step it is fire, and so do those whose condition has just
//! become true (it was false, or unread, before). Each input holds its action for its steps, or to
//! the end; an action is *pressed* on the step its hold begins. Then the game steps, with every
//! held action and the pressed ones, and says what happened. A shot is captured after its step, or
//! after its event (the first time, or every time). The log records each input fired, each event
//! and each shot, in order.
//!
//! Before anything runs, every action, condition and event the script names is checked against the
//! names the game knows; any it doesn't are all reported, each at its line.

use std::fmt;

use crate::script::{Script, Trigger};

/// A game the play tool can run: its names, its conditions, and a step.
pub trait Playable {
    /// The actions it can be given, by name.
    fn actions(&self) -> Vec<String>;
    /// The conditions a script may wait for.
    fn conditions(&self) -> Vec<String>;
    /// The events it can report.
    fn events(&self) -> Vec<String>;
    /// Whether condition `name` holds now.
    fn condition(&self, name: &str) -> bool;
    /// One step with `held` actions held, `pressed` among them pressed on this step; the events
    /// that happened.
    fn step(&mut self, held: &[String], pressed: &[String]) -> Vec<String>;
}

/// One line of a run's log.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogLine {
    pub step: u32,
    pub what: String,
}

impl fmt::Display for LogLine {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "step {}: {}", self.step, self.what)
    }
}

fn check(script: &Script, game: &dyn Playable) -> Result<(), String> {
    let (actions, conditions, events) = (game.actions(), game.conditions(), game.events());
    let mut problems = Vec::new();
    let mut need = |line: usize, kind: &str, name: &str, known: &[String]| {
        if !known.iter().any(|k| k == name) {
            problems.push(format!(
                "line {line}: the game has no {kind} `{name}` (it has {})",
                known.join(", ")
            ));
        }
    };
    for i in &script.inputs {
        need(i.line, "action", &i.action, &actions);
        if let Trigger::When(c) = &i.trigger {
            need(i.line, "condition", c, &conditions);
        }
    }
    for s in &script.shots {
        if let Trigger::When(e) = &s.trigger {
            need(s.line, "event", e, &events);
        }
    }
    if problems.is_empty() {
        Ok(())
    } else {
        Err(problems.join("\n"))
    }
}

/// Runs `script` over `game`, calling `capture(game, step, why)` for each shot after its step;
/// gives the log. Refuses a script naming what the game doesn't know, before stepping it.
pub fn run<G: Playable>(
    script: &Script,
    game: &mut G,
    mut capture: impl FnMut(&G, u32, &str) -> Result<(), String>,
) -> Result<Vec<LogLine>, String> {
    check(script, game)?;
    let mut log = Vec::new();
    // Each active hold: its action and the step it ends before (none: the end).
    let mut holds: Vec<(String, Option<u32>)> = Vec::new();
    let mut was: Vec<bool> = vec![false; script.inputs.len()];
    let mut seen: Vec<bool> = vec![false; script.shots.len()];
    for step in 0..script.steps {
        let mut pressed = Vec::new();
        for (k, input) in script.inputs.iter().enumerate() {
            let (fire, why) = match &input.trigger {
                Trigger::At(s) => (*s == step, format!("line {}", input.line)),
                Trigger::When(c) => {
                    let now = game.condition(c);
                    let rose = now && !was[k];
                    was[k] = now;
                    (rose, format!("when {c}, line {}", input.line))
                }
            };
            if !fire {
                continue;
            }
            // Logged by what it does: held to the end, or pressed for a time.
            let verb = if input.hold.is_some() {
                "press"
            } else {
                "hold"
            };
            let length = match input.hold {
                Some(n) => format!(" for {n}"),
                None => String::new(),
            };
            log.push(LogLine {
                step,
                what: format!("{verb} {}{length} ({why})", input.action),
            });
            holds.push((input.action.clone(), input.hold.map(|n| step + n)));
            pressed.push(input.action.clone());
        }
        holds.retain(|(_, until)| until.is_none_or(|u| step < u));
        let mut held: Vec<String> = holds.iter().map(|(a, _)| a.clone()).collect();
        held.sort();
        held.dedup();
        let events = game.step(&held, &pressed);
        for e in &events {
            log.push(LogLine {
                step,
                what: e.clone(),
            });
        }
        for (k, shot) in script.shots.iter().enumerate() {
            let why = match &shot.trigger {
                Trigger::At(s) if *s == step => format!("at {s}"),
                Trigger::When(e) if events.contains(e) && (shot.every || !seen[k]) => {
                    seen[k] = true;
                    format!("event {e}")
                }
                _ => continue,
            };
            log.push(LogLine {
                step,
                what: format!("shot ({why}, line {})", shot.line),
            });
            capture(game, step, &why)?;
        }
    }
    Ok(log)
}
