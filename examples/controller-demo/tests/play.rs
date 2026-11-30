//! controller-demo's course on the play tool (`DECISIONS.md`, 2026-11-30, "Track D+Q, `cargo xtask
//! play`'s first example"): the real controller runs a floor, a ledge 160 high and a far wall,
//! driven by a play script, reporting its events and conditions by name.

use controller_demo::play::Course;
use engine_play::{Playable, Script, run};

fn script() -> Script {
    Script::read(include_str!("../data/play/course.play.toml")).expect("the script reads")
}

#[test]
fn the_course_names_what_a_script_may_use() {
    let course = Course::new(&[]);
    assert_eq!(course.actions(), ["left", "right", "jump", "dash"]);
    assert_eq!(course.conditions(), ["blocked", "on-ground"]);
    assert_eq!(
        course.events(),
        [
            "jumped",
            "double-jumped",
            "wall-jumped",
            "dashed",
            "landed",
            "clung"
        ]
    );
    assert!(course.condition("on-ground"), "it starts standing");
    assert!(!course.condition("blocked"));
}

#[test]
fn the_script_climbs_the_ledge_and_dashes() {
    let script = script();
    let mut course = Course::new(&script.powers);
    let mut shots = Vec::new();
    let log = run(&script, &mut course, |_, step, why| {
        shots.push((step, why.to_string()));
        Ok(())
    })
    .expect("the run");
    let said: Vec<String> = log.iter().map(|l| l.what.clone()).collect();
    let first = |what: &str| log.iter().find(|l| l.what.contains(what)).map(|l| l.step);
    let (blocked, jumped, dashed) = (first("blocked"), first("jumped"), first("dashed"));
    assert!(blocked.is_some() && jumped >= blocked, "{said:?}");
    assert!(dashed.is_some_and(|d| d >= 120), "{said:?}");
    assert!(
        course.feet().0 > 1300.0,
        "past the ledge's start: {:?}",
        course.feet()
    );
    assert_eq!(course.feet().1, 840.0, "standing on the ledge");
    assert!(
        shots.iter().any(|(_, why)| why.contains("dashed")),
        "{shots:?}"
    );
    assert_eq!(shots.last().map(|s| s.0), Some(199));
}

#[test]
fn a_power_not_given_is_not_used() {
    let mut script = script();
    script.powers.retain(|p| p != "dash");
    let mut course = Course::new(&script.powers);
    let log = run(&script, &mut course, |_, _, _| Ok(())).expect("the run");
    assert!(!log.iter().any(|l| l.what.contains("dashed")), "{log:?}");
}

#[test]
fn an_unknown_power_is_refused() {
    assert!(Course::try_new(&["fly".into()]).is_err_and(|e| e.contains("fly")));
}
