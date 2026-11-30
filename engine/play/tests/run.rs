//! Track D+Q step 5b, the runner (`DECISIONS.md`, 2026-11-30, "Track D+Q step 5, the play tool"):
//! a script run over a game, its inputs fired at steps or on conditions, its events and shots
//! logged, a frame captured for each shot; the script's names checked first.

use engine_play::{Playable, Script, run};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

/// A stand-in game: a body on a line. Holding "right" moves it 1 a step; at x 5 it meets a wall
/// ("blocked") until it jumps, and a "jump" press lifts it over (event "jumped"), landing two steps
/// later (event "landed").
#[derive(Default)]
struct Line {
    x: i32,
    air: u32,
    jumps: u32,
}

impl Playable for Line {
    fn actions(&self) -> Vec<String> {
        vec!["right".into(), "jump".into()]
    }
    fn conditions(&self) -> Vec<String> {
        vec!["blocked".into()]
    }
    fn events(&self) -> Vec<String> {
        vec!["jumped".into(), "landed".into()]
    }
    fn condition(&self, name: &str) -> bool {
        name == "blocked" && self.x == 5 && self.air == 0 && self.jumps == 0
    }
    fn step(&mut self, held: &[String], pressed: &[String]) -> Vec<String> {
        let mut events = Vec::new();
        if pressed.iter().any(|p| p == "jump") && self.air == 0 {
            self.air = 3;
            self.jumps += 1;
            events.push("jumped".to_string());
        }
        if held.iter().any(|h| h == "right") && (self.x < 5 || self.air > 0 || self.jumps > 0) {
            self.x += 1;
        }
        if self.air > 0 {
            self.air -= 1;
            if self.air == 0 {
                events.push("landed".into());
            }
        }
        events
    }
}

const SCRIPT: &str = r#"
[play]
steps = 12

[[input]]
at = 0
hold = "right"

[[input]]
when = "blocked"
press = "jump"
for = 2

[[shot]]
event = "landed"

[[shot]]
at = 11
"#;

#[test]
fn a_script_runs_its_inputs_and_takes_its_shots() {
    let script = Script::read(SCRIPT).unwrap();
    let mut game = Line::default();
    let mut shots = Vec::new();
    let log = run(&script, &mut game, |_, step, why| {
        shots.push((step, why.to_string()));
        Ok(())
    })
    .unwrap();
    // Right from step 0; blocked at x 5 after step 4, so the jump is pressed at step 5.
    assert_eq!(game.x, 12, "it got past the wall");
    assert_eq!(
        shots,
        [(7, "event landed".to_string()), (11, "at 11".to_string())]
    );
    let lines: Vec<String> = log.iter().map(|l| l.to_string()).collect();
    assert_eq!(
        lines,
        [
            "step 0: hold right (line 5)",
            "step 5: press jump for 2 (when blocked, line 9)",
            "step 5: jumped",
            "step 7: landed",
            "step 7: shot (event landed, line 14)",
            "step 11: shot (at 11, line 17)",
        ]
    );
}

#[test]
fn names_the_game_doesnt_know_are_refused_before_running() {
    let bad = SCRIPT
        .replace("hold = \"right\"", "hold = \"rigth\"")
        .replace("when = \"blocked\"", "when = \"stuck\"")
        .replace("event = \"landed\"", "event = \"land\"");
    let script = Script::read(&bad).unwrap();
    let mut game = Line::default();
    let e = run(&script, &mut game, |_, _, _| Ok(())).unwrap_err();
    for want in [
        "line 5",
        "rigth",
        "line 9",
        "stuck",
        "line 14",
        "land",
        "right, jump",
    ] {
        assert!(e.contains(want), "{want} in {e}");
    }
    assert_eq!(game.x, 0, "nothing ran");
}
