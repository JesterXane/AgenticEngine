//! The wanderer's rig (`src/wanderer.rs`), read from its rig file and its parts' logs by
//! `engine-cutout`: every part's picture building at its crop's size, the clips fitting its
//! skeleton, and its thighs the rig file's joints.

use bar_test::wanderer::{self, RIG};

#[test]
fn every_part_picture_builds_at_its_crop() {
    for part in &RIG.parts {
        let image = wanderer::picture(part).unwrap();
        assert_eq!(image.size(), (part.crop.2, part.crop.3), "{}", part.id);
        assert!(
            image.rgba().chunks(4).any(|p| p[3] == 255),
            "{} shows",
            part.id
        );
    }
}

#[test]
fn the_clips_fit_the_skeleton() {
    let skeleton = wanderer::skeleton();
    engine_core::slots::check_slots(&skeleton, &wanderer::slots()).unwrap();
    for clip in wanderer::bone_clips() {
        clip.check(&skeleton).unwrap();
    }
}

#[test]
fn the_thighs_are_the_rig_files_joints() {
    let joints: Vec<(&str, Option<&str>)> = RIG
        .joints
        .iter()
        .map(|j| (j.id.as_str(), j.parent.as_deref()))
        .collect();
    assert_eq!(
        joints,
        [("near-thigh", Some("body")), ("far-thigh", Some("body"))]
    );
    // Each boot hangs from its thigh.
    assert_eq!(
        RIG.part("near-boot").1.parent.as_deref(),
        Some("near-thigh")
    );
    assert_eq!(RIG.part("far-boot").1.parent.as_deref(), Some("far-thigh"));
}
