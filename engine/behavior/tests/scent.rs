//! M13 step 8, second half: scent (`DECISIONS.md`, "Track G, M13 wind and scent, and M13 as
//! built", Nov 11). An animal smells a source inside a cone pointing downwind from it, longer
//! and narrower in stronger wind; in still air the cone is a short circle all round. A smell
//! tells the animal the source's position, as hearing does, and the game sets a scent factor
//! per source.
//!
//! Written before the code; not run yet.

use core::f64::consts::PI;

use engine_behavior::sense::{Awareness, AwarenessSettings, Memory, ScentSettings, Smell};
use engine_core::math::{cos, sin};
use engine_core::vec::Vec2;
use engine_physics::WindSettings;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

/// A deer's nose: 50 units all round in still air; 2 more units of reach for each unit of wind
/// speed; the cone narrows to 30 degrees either side by a wind of 100.
fn nose() -> ScentSettings {
    ScentSettings {
        still_radius: 50.0,
        carry: 2.0,
        narrow_half_angle: PI / 6.0,
        narrow_speed: 100.0,
        rate: 1.0,
    }
}

fn v(x: f64, y: f64) -> Vec2 {
    Vec2::new(x, y)
}

/// A point `distance` from the origin, `degrees` round from +x.
fn at(distance: f64, degrees: f64) -> Vec2 {
    let a = degrees * PI / 180.0;
    v(distance * cos(a), distance * sin(a))
}

/// Whether an animal at `animal` smells a hunter at the origin in `wind`.
fn smelt(animal: Vec2, wind: Vec2) -> bool {
    nose().smell(animal, Vec2::ZERO, 1.0, wind).is_some()
}

#[track_caller]
fn assert_near(got: f64, want: f64) {
    assert!((got - want).abs() <= 1e-12, "got {got}, want {want}");
}

#[test]
fn in_still_air_the_scent_is_a_short_circle_all_round() {
    for degrees in [0.0, 45.0, 90.0, 135.0, 180.0, 225.0, 270.0, 315.0] {
        assert!(smelt(at(49.0, degrees), Vec2::ZERO), "{degrees} degrees");
        assert!(!smelt(at(51.0, degrees), Vec2::ZERO), "{degrees} degrees");
    }
    assert_eq!(nose().reach(0.0), 50.0);
    assert_eq!(nose().half_angle(0.0), PI);
}

#[test]
fn the_cone_points_downwind_from_the_source() {
    // The wind blows toward +x at 100. An animal east of the hunter is downwind of it.
    let wind = v(100.0, 0.0);
    assert!(smelt(v(100.0, 0.0), wind));
    // West of the hunter is upwind: nothing, however close.
    assert!(!smelt(v(-100.0, 0.0), wind));
    assert!(!smelt(v(-5.0, 0.0), wind));
    // Level with it across the wind: nothing either, in a wind this strong.
    assert!(!smelt(v(0.0, 20.0), wind));
    // Turn the wind and the cone turns with it.
    let north = v(0.0, 100.0);
    assert!(smelt(v(0.0, 100.0), north));
    assert!(!smelt(v(100.0, 0.0), north));
}

#[test]
fn stronger_wind_carries_the_scent_farther() {
    let s = nose();
    assert_eq!(s.reach(50.0), 150.0);
    assert_eq!(s.reach(100.0), 250.0);
    assert_eq!(s.reach(200.0), 450.0);
    // 200 units downwind: out of reach in a wind of 50, well inside in a wind of 100.
    assert!(!smelt(v(200.0, 0.0), v(50.0, 0.0)));
    assert!(smelt(v(200.0, 0.0), v(100.0, 0.0)));
    // The far end itself is out of reach.
    assert!(smelt(v(249.0, 0.0), v(100.0, 0.0)));
    assert!(!smelt(v(250.0, 0.0), v(100.0, 0.0)));
    assert!(!smelt(v(251.0, 0.0), v(100.0, 0.0)));
}

#[test]
fn stronger_wind_narrows_the_cone() {
    let s = nose();
    // Half way to the narrowing speed the half-angle is half way from all round (180 degrees)
    // to 30: 105 degrees. At the narrowing speed and beyond it is 30.
    assert_near(s.half_angle(50.0), 105.0 * PI / 180.0);
    assert_near(s.half_angle(100.0), PI / 6.0);
    assert_near(s.half_angle(300.0), PI / 6.0);
    // In a wind of 50 an animal square across the wind, 20 away, still gets it, and one at
    // 104 degrees does; at 106 degrees it doesn't.
    let breeze = v(50.0, 0.0);
    assert!(smelt(at(20.0, 90.0), breeze));
    assert!(smelt(at(20.0, 104.0), breeze));
    assert!(!smelt(at(20.0, 106.0), breeze));
    assert!(smelt(at(20.0, -104.0), breeze));
    assert!(!smelt(at(20.0, -106.0), breeze));
    // In a wind of 100 the edge is at 30 degrees.
    let wind = v(100.0, 0.0);
    assert!(smelt(at(100.0, 29.0), wind));
    assert!(!smelt(at(100.0, 31.0), wind));
    assert!(smelt(at(100.0, -29.0), wind));
    assert!(!smelt(at(100.0, -31.0), wind));
}

#[test]
fn the_cone_only_ever_grows_longer_and_narrower_as_the_wind_rises() {
    let s = nose();
    let mut last = (s.reach(0.0), s.half_angle(0.0));
    for tenth in 1..=3_000 {
        let speed = tenth as f64 / 10.0;
        let now = (s.reach(speed), s.half_angle(speed));
        assert!(now.0 >= last.0 && now.1 <= last.1, "at a wind of {speed}");
        last = now;
    }
    assert!(last.0 > 600.0 && last.1 < 0.6);
}

#[test]
fn a_smell_is_stronger_nearer_the_source_and_fades_to_nothing_at_the_far_end() {
    let s = nose();
    let rate = |animal: Vec2, wind: Vec2| s.smell(animal, Vec2::ZERO, 1.0, wind).map(|m| m.rate);
    // Still air, reach 50.
    assert_eq!(rate(Vec2::ZERO, Vec2::ZERO), Some(1.0));
    assert_eq!(rate(v(25.0, 0.0), Vec2::ZERO), Some(0.5));
    assert_eq!(rate(v(0.0, -37.5), Vec2::ZERO), Some(0.25));
    assert_eq!(rate(v(50.0, 0.0), Vec2::ZERO), None);
    // A wind of 100, reach 250.
    let wind = v(100.0, 0.0);
    assert_eq!(rate(v(125.0, 0.0), wind), Some(0.5));
    // Inside the cone the angle makes no difference to the strength, only the distance.
    let off_axis = rate(at(125.0, 20.0), wind).unwrap();
    assert_near(off_axis, 0.5);
    // A keener or duller nose scales it.
    let keen = ScentSettings {
        rate: 3.0,
        ..nose()
    };
    assert_eq!(
        keen.smell(v(25.0, 0.0), Vec2::ZERO, 1.0, Vec2::ZERO)
            .map(|m| m.rate),
        Some(1.5)
    );
}

#[test]
fn the_game_sets_a_scent_factor_for_each_source() {
    let s = nose();
    let rate = |factor: f64| {
        s.smell(v(25.0, 0.0), Vec2::ZERO, factor, Vec2::ZERO)
            .map(|m| m.rate)
    };
    assert_eq!(rate(1.0), Some(0.5));
    // A hunter who has masked his scent, and one who reeks of powder smoke.
    assert_eq!(rate(0.5), Some(0.25));
    assert_eq!(rate(3.0), Some(1.5));
    // No scent at all is not smelt; nor is a factor that makes no sense.
    assert_eq!(rate(0.0), None);
    assert_eq!(rate(-1.0), None);
    assert_eq!(rate(f64::NAN), None);
    // The factor changes how strong the smell is, not how far or how wide it carries.
    assert!(
        s.smell(v(49.0, 0.0), Vec2::ZERO, 0.01, Vec2::ZERO)
            .is_some()
    );
    assert!(
        s.smell(v(51.0, 0.0), Vec2::ZERO, 100.0, Vec2::ZERO)
            .is_none()
    );
}

#[test]
fn a_smell_tells_the_animal_where_the_source_is() {
    let s = nose();
    let hunter = v(10.0, 20.0);
    let animal = v(40.0, 60.0);
    // The wind blows from the hunter toward the animal.
    let wind = v(60.0, 80.0);
    let smell = s.smell(animal, hunter, 1.0, wind).unwrap();
    assert_eq!(smell.pos, hunter);
    assert_eq!(smell.distance, 50.0);
    // From the animal toward the source: upwind.
    assert_eq!(smell.direction, v(-0.6, -0.8));
    // A wind of 100: reach 250, so a fifth of the way out.
    assert_near(smell.rate, 0.8);
}

#[test]
fn smelling_raises_awareness_over_time_and_leaves_a_memory_of_the_place() {
    let settings = AwarenessSettings {
        wary: 0.25,
        alarmed: 0.75,
        hysteresis: AwarenessSettings::DEFAULT_HYSTERESIS,
        decay: 0.0,
        hold_steps: 0,
        memory_slots: 2,
        forget_steps: 100,
    };
    let s = nose();
    let hunter = v(25.0, 0.0);
    let smell: Smell = s.smell(Vec2::ZERO, hunter, 1.0, Vec2::ZERO).unwrap();
    assert_eq!(smell.rate, 0.5);
    let mut meter: Awareness<u32> = Awareness::new();
    // Half a point a second for a quarter second, twice.
    meter.smell(7, &smell, 0.25, 3, &settings);
    meter.smell(7, &smell, 0.25, 4, &settings);
    assert_eq!(meter.level(), 0.25);
    assert_eq!(
        meter.memory(7),
        Some(&Memory {
            source: 7,
            pos: hunter,
            step: 4
        })
    );
}

#[test]
fn settings_at_their_ends_still_make_sense() {
    // No narrowing speed: any wind at all narrows the cone fully; still air stays all round.
    let sudden = ScentSettings {
        narrow_speed: 0.0,
        ..nose()
    };
    assert_eq!(sudden.half_angle(0.0), PI);
    assert_near(sudden.half_angle(0.001), PI / 6.0);
    // No carry: the wind turns and narrows the scent but takes it no farther.
    let short = ScentSettings {
        carry: 0.0,
        ..nose()
    };
    assert_eq!(short.reach(500.0), 50.0);
    // No reach in still air and no wind: nothing is smelt, even on the spot.
    let none = ScentSettings {
        still_radius: 0.0,
        ..nose()
    };
    assert!(
        none.smell(Vec2::ZERO, Vec2::ZERO, 1.0, Vec2::ZERO)
            .is_none()
    );
    // An animal standing on the source is inside any cone.
    assert!(smelt(Vec2::ZERO, v(300.0, 0.0)));
}

#[test]
fn the_wind_helper_carries_the_scent_round_as_it_swings() {
    // A hunter at the origin with a deer 100 to the east and another 100 to the north, under
    // a wind that may blow any way. Over a long run each smells him at some times and not at
    // others, and whenever a deer smells him the wind is blowing its way.
    let weather = WindSettings {
        prevailing: 0.0,
        spread: PI,
        min_speed: 40.0,
        max_speed: 200.0,
        min_hold: 300,
        max_hold: 900,
        swing: 120,
        drift: 0.05,
        drift_period: 240,
    };
    // This nose's cone is at its narrowest, 30 degrees either side, in any wind this weather
    // makes (40 and up), and reaches at least 130.
    let s = ScentSettings {
        narrow_speed: 40.0,
        ..nose()
    };
    let deer = [v(100.0, 0.0), v(0.0, 100.0)];
    let mut smelt_steps = [0u32; 2];
    for step in 0..100_000 {
        let wind = weather.vector(step, 1621);
        for (i, &animal) in deer.iter().enumerate() {
            if s.smell(animal, Vec2::ZERO, 1.0, wind).is_some() {
                smelt_steps[i] += 1;
                // Downwind: the wind has a part along the way from the hunter to the deer.
                assert!(wind.dot(animal) > 0.0, "step {step}, deer {i}");
            }
        }
    }
    for (i, &count) in smelt_steps.iter().enumerate() {
        assert!(count > 0, "deer {i} never smelt him");
        assert!(count < 100_000, "deer {i} always smelt him");
    }
}
