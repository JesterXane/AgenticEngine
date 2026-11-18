//! Track H step 2, the combat core (`DECISIONS.md`, 2026-11-18, "Track H step 2, the combat core"
//! and "Track H step 2: knock-back, hit-stop and the file keys"): a target's health in quarter
//! lanterns, its safe time after damage, stun, the push away, the impulse and the hit-stop a hit
//! hands back, and a death reported once.

use engine_combat::{HitEffect, Responses, TargetSpec, Vitals};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const DT: f64 = 1.0 / 60.0;

fn wanderer() -> Vitals {
    Vitals::new(TargetSpec {
        health: 12,
        safe: 1.0,
    })
}

fn bite() -> HitEffect {
    HitEffect {
        damage: 4,
        impulse: (0.0, 630.0),
        hitstop: (0.25, 0.1),
        ..HitEffect::default()
    }
}

#[test]
fn a_hit_takes_quarter_lanterns_and_hands_back_its_impulse_and_hit_stop() {
    let mut w = wanderer();
    let out = w.take(&bite(), 0.0, 10.0).expect("it lands");
    assert_eq!((out.damage, w.health()), (4, 8));
    assert_eq!(out.impulse, (0.0, -630.0), "up is -y");
    assert_eq!(out.hitstop, (0.25, 0.1));
    assert!(!out.died);
}

#[test]
fn the_impulse_and_push_go_away_from_the_hitter() {
    let shove = HitEffect {
        impulse: (300.0, 100.0),
        ..HitEffect::default()
    };
    let mut right = wanderer();
    assert_eq!(
        right.take(&shove, 0.0, 10.0).unwrap().impulse,
        (300.0, -100.0)
    );
    let mut left = wanderer();
    assert_eq!(
        left.take(&shove, 20.0, 10.0).unwrap().impulse,
        (-300.0, -100.0)
    );
}

#[test]
fn after_damage_every_hit_is_ignored_for_the_safe_time() {
    let mut w = wanderer();
    w.take(&bite(), 0.0, 0.0).unwrap();
    assert!(w.safe());
    assert!(w.take(&bite(), 0.0, 0.0).is_none(), "ignored while safe");
    for _ in 0..59 {
        w.step(DT);
    }
    assert!(w.safe(), "just under a second");
    for _ in 0..2 {
        w.step(DT);
    }
    assert!(!w.safe());
    assert_eq!(w.take(&bite(), 0.0, 0.0).unwrap().damage, 4);
}

#[test]
fn a_hit_without_damage_starts_no_safe_time() {
    let mut beetle = Vitals::new(TargetSpec {
        health: 4,
        safe: 0.5,
    });
    let flare = HitEffect {
        stun: 1.5,
        push: (720.0, 6.0),
        ..HitEffect::default()
    };
    let out = beetle.take(&flare, 0.0, 10.0).unwrap();
    assert_eq!(out.damage, 0);
    assert!(beetle.stunned() && !beetle.safe());
    assert!(
        beetle.take(&flare, 0.0, 10.0).is_some(),
        "a second flare lands"
    );
}

#[test]
fn a_stun_pushes_away_slowing_by_its_drag_and_wears_off_as_lanternfold_s_did() {
    // lanternfold's Stun::step, the beetle's flare: 1.5 s, 720 a second away, drag 6.
    let mut beetle = Vitals::new(TargetSpec {
        health: 4,
        safe: 0.0,
    });
    let flare = HitEffect {
        stun: 1.5,
        push: (720.0, 6.0),
        ..HitEffect::default()
    };
    beetle.take(&flare, 0.0, 10.0).unwrap();
    let (mut left, mut push, mut moved) = (1.5_f64, 720.0_f64, 0.0);
    let mut total = 0.0;
    for _ in 0..100 {
        // The reference, step by step.
        let want = if left > 0.0 {
            left = (left - DT).max(0.0);
            let m = push * DT;
            push *= engine_core::math::exp(-6.0 * DT);
            m
        } else {
            push = 0.0;
            0.0
        };
        let got = beetle.step(DT);
        assert_eq!(got, want);
        moved += want;
        total += got;
    }
    assert_eq!(total, moved);
    assert!(total > 0.0 && !beetle.stunned());
    let mut back = Vitals::new(TargetSpec {
        health: 4,
        safe: 0.0,
    });
    back.take(&flare, 20.0, 10.0).unwrap();
    assert!(back.step(DT) < 0.0, "pushed the other way");
}

#[test]
fn health_stops_at_zero_and_a_death_is_reported_once() {
    let mut w = Vitals::new(TargetSpec {
        health: 6,
        safe: 0.0,
    });
    let big = HitEffect {
        damage: 8,
        ..HitEffect::default()
    };
    let out = w.take(&big, 0.0, 0.0).unwrap();
    assert_eq!((out.damage, w.health()), (6, 0), "only what was left");
    assert!(out.died && w.dead());
    assert!(
        w.take(&big, 0.0, 0.0).is_none(),
        "the dead take no more hits"
    );
}

// Track H step 4 (`DECISIONS.md`, 2026-11-18, "Track H step 4, creature responses").

fn beetle(responses: Responses) -> Vitals {
    Vitals::with_responses(
        TargetSpec {
            health: 4,
            safe: 0.0,
        },
        responses,
    )
}

fn flare() -> HitEffect {
    HitEffect {
        stun: 1.5,
        push: (720.0, 6.0),
        ..HitEffect::default()
    }
}

fn sword() -> HitEffect {
    HitEffect {
        damage: 2,
        stun: 0.5,
        ..HitEffect::default()
    }
}

#[test]
fn a_creature_immune_to_a_hit_ignores_it() {
    let mut b = beetle(Responses {
        immune_to: vec!["sword".into()],
        ..Responses::default()
    });
    assert!(b.take_hit("sword", &sword(), 0.0, 10.0).is_none());
    assert_eq!(b.health(), 4);
    assert!(b.take_hit("flare", &flare(), 0.0, 10.0).is_some());
}

#[test]
fn only_the_named_hits_stun_a_creature_stunned_by_them() {
    let mut b = beetle(Responses {
        stunned_by: Some(vec!["flare".into()]),
        ..Responses::default()
    });
    let out = b.take_hit("sword", &sword(), 0.0, 10.0).unwrap();
    assert_eq!(out.damage, 2, "the sword still cuts");
    assert!(!b.stunned(), "but doesn't stun");
    b.take_hit("flare", &flare(), 0.0, 10.0).unwrap();
    assert!(b.stunned());
    let mut never = beetle(Responses {
        stunned_by: Some(Vec::new()),
        ..Responses::default()
    });
    never.take_hit("flare", &flare(), 0.0, 10.0).unwrap();
    assert!(!never.stunned(), "an empty list: nothing stuns it");
    assert_eq!(never.step(DT), 0.0, "and nothing pushes it");
}

#[test]
fn a_creature_only_hurt_while_stunned_takes_damage_only_once_stunned() {
    let mut b = beetle(Responses {
        only_hurt_while_stunned: true,
        ..Responses::default()
    });
    let out = b.take_hit("sword", &sword(), 0.0, 10.0).unwrap();
    assert_eq!(
        out.damage, 0,
        "not stunned when it landed; its own stun doesn't count"
    );
    assert!(b.stunned());
    let out = b.take_hit("sword", &sword(), 0.0, 10.0).unwrap();
    assert_eq!((out.damage, b.health()), (2, 2), "stunned now");
}

#[test]
fn a_creature_harmless_while_stunned_says_so_only_while_stunned() {
    let mut b = beetle(Responses {
        harmless_while_stunned: true,
        ..Responses::default()
    });
    assert!(!b.harmless());
    b.take_hit("flare", &flare(), 0.0, 10.0).unwrap();
    assert!(b.harmless());
    assert!(!beetle(Responses::default()).harmless());
}

#[test]
fn an_unnamed_take_is_a_hit_with_no_name() {
    let mut b = beetle(Responses {
        stunned_by: Some(vec!["flare".into()]),
        ..Responses::default()
    });
    b.take(&flare(), 0.0, 10.0).unwrap();
    assert!(!b.stunned(), "no name is not in the list");
}

#[test]
fn a_game_can_read_what_s_left_of_the_safe_time_and_stun_and_the_push() {
    // Track H step 5: lanternfold draws its blink and the stunned beetle's tilt from these.
    let mut w = wanderer();
    assert_eq!((w.safe_left(), w.stun_left(), w.push()), (0.0, 0.0, 0.0));
    w.take(&bite(), 0.0, 10.0).unwrap();
    assert_eq!(w.safe_left(), 1.0);
    w.step(0.25);
    assert_eq!(w.safe_left(), 0.75);
    let mut b = Vitals::new(TargetSpec {
        health: 4,
        safe: 0.0,
    });
    b.take(
        &HitEffect {
            stun: 1.5,
            push: (720.0, 6.0),
            ..HitEffect::default()
        },
        20.0,
        10.0,
    )
    .unwrap();
    assert_eq!((b.stun_left(), b.push()), (1.5, -720.0), "away to the left");
}
