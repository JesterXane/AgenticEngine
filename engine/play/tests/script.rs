//! Track D+Q step 5a, the play script (`DECISIONS.md`, 2026-11-30, "Track D+Q step 5, the play
//! tool"): a TOML run read with every problem named at its line.

use engine_play::{Input, Script, Shot, Trigger};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const SCRIPT: &str = r#"
[play]
room = "room-1"
steps = 600
powers = ["paper"]
debug = true

[[input]]
at = 0
hold = "right"

[[input]]
when = "blocked"
press = "jump"
for = 4

[[shot]]
event = "landed"

[[shot]]
event = "jumped"
every = true

[[shot]]
at = 300
"#;

#[test]
fn a_script_reads_every_key() {
    let s = Script::read(SCRIPT).unwrap();
    assert_eq!(s.room.as_deref(), Some("room-1"));
    assert_eq!((s.steps, s.debug), (600, true));
    assert_eq!(s.powers, ["paper"]);
    assert_eq!(
        s.inputs,
        [
            Input {
                trigger: Trigger::At(0),
                action: "right".into(),
                hold: None,
                line: 8,
            },
            Input {
                trigger: Trigger::When("blocked".into()),
                action: "jump".into(),
                hold: Some(4),
                line: 12,
            },
        ]
    );
    assert_eq!(
        s.shots,
        [
            Shot {
                trigger: Trigger::When("landed".into()),
                every: false,
                line: 17,
            },
            Shot {
                trigger: Trigger::When("jumped".into()),
                every: true,
                line: 20,
            },
            Shot {
                trigger: Trigger::At(300),
                every: false,
                line: 24,
            },
        ]
    );
}

#[test]
fn defaults_and_problems() {
    // Only `steps` is needed; a press without `for` holds one step.
    let s = Script::read("[play]\nsteps = 10\n\n[[input]]\nat = 2\npress = \"jump\"\n").unwrap();
    assert_eq!((s.room, s.debug, s.powers.len()), (None, false, 0));
    assert_eq!(s.inputs[0].hold, Some(1));
    let err = |text: String, want: &[&str]| {
        let e = Script::read(&text).unwrap_err();
        for w in want {
            assert!(e.contains(w), "{w} in {e}");
        }
    };
    err(SCRIPT.replace("steps = 600\n", ""), &["[play]", "steps"]);
    err(
        SCRIPT.replace("at = 0\n", "at = 0\nwhen = \"x\"\n"),
        &["line 8", "`at` or `when`"],
    );
    err(
        SCRIPT.replace("hold = \"right\"", "hold = \"right\"\npress = \"jump\""),
        &["line 8", "`press` or `hold`"],
    );
    err(SCRIPT.replace("for = 4", "for = 0"), &["line 15", "for"]);
    err(SCRIPT.replace("at = 300", "at = 900"), &["line 25", "600"]);
    err(
        SCRIPT.replace("every = true", "every = true\ncolour = 1"),
        &["line 23", "colour"],
    );
    err(format!("{SCRIPT}\n[sound]\nx = 1\n"), &["[sound]"]);
}
