//! The camera's distance (M4 step 2, `docs/design/g-depth-animation.md`; `DECISIONS.md`,
//! 2026-11-09, "Track G, ... M4 depth" and "Track G wave 1, the builders' questions"): how far the
//! camera is in front of the playfield plane, which perspective layer groups use. A dolly is the
//! game changing it. `tests/camera.rs` and `tests/camera_modes.rs` keep their goldens: a camera
//! without a distance hashes as before.

use engine_core::camera::{Camera, CameraRig, Target};
use engine_core::state_hash::{StateHash, StateHasher, state_hash};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const VIEW: (f64, f64) = (320.0, 180.0);

#[test]
fn a_camera_has_no_distance_by_default() {
    let cam = Camera::new(CameraRig::default(), (0.0, 0.0));
    assert_eq!(cam.distance, None);
}

#[test]
fn the_distance_moves_nothing_else() {
    let mut flat = Camera::new(CameraRig::default(), (0.0, 0.0));
    let mut dolly = Camera::new(CameraRig::default(), (0.0, 0.0));
    for step in 0..120u32 {
        dolly.distance = Some(400.0 - step as f64 * 2.5);
        let lead = [Target::at(step as f64 * 3.0, 10.0)];
        flat.update(1.0 / 60.0, &lead, VIEW);
        dolly.update(1.0 / 60.0, &lead, VIEW);
        assert_eq!(flat.position(), dolly.position());
        assert_eq!(flat.view_center(), dolly.view_center());
    }
}

#[test]
fn the_distance_is_hashed_only_when_set() {
    let a = Camera::new(CameraRig::default(), (5.0, 6.0));
    let mut b = a.clone();
    assert_eq!(state_hash(&a), state_hash(&b));
    b.distance = Some(300.0);
    assert_ne!(state_hash(&a), state_hash(&b));
    let mut c = a.clone();
    c.distance = Some(301.0);
    assert_ne!(state_hash(&b), state_hash(&c));
    // Without one, the bytes are exactly what they were before distances existed: the state,
    // with nothing after it.
    let mut with = StateHasher::new();
    b.hash_state(&mut with);
    let mut without = StateHasher::new();
    a.hash_state(&mut without);
    1u8.hash_state(&mut without);
    300.0f64.hash_state(&mut without);
    assert_eq!(
        with.finish(),
        without.finish(),
        "a marker and the distance, appended"
    );
}

#[test]
// A panic can't be caught on wasm32 (it aborts), as in `tests/camera.rs`.
#[cfg(not(target_arch = "wasm32"))]
fn a_bad_distance_is_refused_on_update() {
    for bad in [0.0, -10.0, f64::NAN, f64::INFINITY] {
        let mut cam = Camera::new(CameraRig::default(), (0.0, 0.0));
        cam.distance = Some(bad);
        let refused = std::panic::catch_unwind(move || {
            cam.update(1.0 / 60.0, &[Target::at(0.0, 0.0)], VIEW);
        });
        assert!(refused.is_err(), "{bad}");
    }
}

/// 600 steps at 60 Hz of a camera following a walker while dollying in from 400 to 100 world
/// units and back out, hashing its position, view center and distance each step.
fn scripted() -> u64 {
    let mut cam = Camera::new(CameraRig::default(), (0.0, 0.0));
    let mut hasher = StateHasher::new();
    for step in 0..600u32 {
        let t = step as f64 / 60.0;
        let d = if step < 300 {
            400.0 - t * 60.0
        } else {
            100.0 + (t - 5.0) * 45.0
        };
        cam.distance = Some(d);
        cam.update(1.0 / 60.0, &[Target::at(t * 90.0, -t * 4.0)], VIEW);
        cam.position().hash_state(&mut hasher);
        cam.view_center().hash_state(&mut hasher);
        cam.distance.unwrap().hash_state(&mut hasher);
    }
    cam.hash_state(&mut hasher);
    hasher.finish()
}

/// Recorded natively on Nov 12, 2026; the WebAssembly build matches (`DECISIONS.md`, Nov 4).
const DOLLY_GOLDEN: u64 = 0x26615006ef384c4c;

#[test]
fn a_dolly_matches_its_golden_hash() {
    let hash = scripted();
    assert_eq!(hash, DOLLY_GOLDEN, "got {hash:#018x}");
}

#[test]
fn a_dolly_is_the_same_every_time() {
    assert_eq!(scripted(), scripted());
}
