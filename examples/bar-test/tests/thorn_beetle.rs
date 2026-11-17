//! The thorn-beetle's rig (`src/thorn_beetle.rs`), read from its rig file and its parts' logs by `engine-cutout`:
//! every part's picture building at its crop's size, and the clips fitting its skeleton.

use bar_test::cutout;
use bar_test::thorn_beetle::{self, RIG};

#[test]
fn every_part_picture_builds_at_its_crop() {
    for part in &RIG.parts {
        let image = cutout::picture(part).unwrap();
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
    let skeleton = RIG.skeleton();
    engine_core::slots::check_slots(&skeleton, &RIG.slots()).unwrap();
    for clip in thorn_beetle::bone_clips() {
        clip.check(&skeleton).unwrap();
    }
}
