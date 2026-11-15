//! The wanderer's rig constants against their sources (`src/wanderer.rs`): each part's pivot and
//! parent as the rig file has them, its crop and scale as its latest `cut` event recorded, and
//! every part's picture building at its crop's size.

use bar_test::wanderer::{self, PARTS};
use engine_agent::doc::{self, Item, Table};

const RIG: &str = include_str!("../art/rigs/wanderer.rig.toml");

fn text<'a>(t: &'a Table, key: &str) -> Option<&'a str> {
    match &t.get(key)?.item {
        Item::Str(s) => Some(s),
        _ => None,
    }
}

fn numbers(t: &Table, key: &str) -> Vec<f64> {
    let Some(Item::Array(a)) = t.get(key).map(|e| &e.item) else {
        return Vec::new();
    };
    a.items
        .iter()
        .filter_map(|e| match e.item {
            Item::Int(i) => Some(i as f64),
            Item::Float(f) => Some(f),
            _ => None,
        })
        .collect()
}

fn tables<'a>(t: &'a Table, key: &str) -> Vec<&'a Table> {
    let Some(Item::Array(a)) = t.get(key).map(|e| &e.item) else {
        return Vec::new();
    };
    a.items
        .iter()
        .filter_map(|e| match &e.item {
            Item::Table(t) => Some(t),
            _ => None,
        })
        .collect()
}

#[test]
fn pivots_and_parents_are_the_rig_files() {
    let rig = doc::parse(RIG).expect("the rig file parses");
    let parts = tables(&rig, "part");
    assert_eq!(parts.len(), PARTS.len());
    for part in &PARTS {
        let t = parts
            .iter()
            .find(|t| text(t, "id") == Some(part.id))
            .unwrap_or_else(|| panic!("`{}` is in the rig file", part.id));
        assert_eq!(
            numbers(t, "pivot"),
            vec![part.pivot.0, part.pivot.1],
            "{}",
            part.id
        );
        assert_eq!(text(t, "parent"), part.parent, "{}", part.id);
    }
}

#[test]
fn crops_and_scales_are_the_latest_cuts() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/art/masters/character");
    for part in &PARTS {
        let path = format!("{dir}/wanderer-{}.prov.toml", part.id);
        let log = doc::parse(&std::fs::read_to_string(&path).unwrap()).unwrap();
        let cut = tables(&log, "event")
            .into_iter()
            .rev()
            .find(|e| text(e, "kind") == Some("cut"))
            .unwrap_or_else(|| panic!("{path} has a cut"));
        let (x, y, w, h) = part.crop;
        assert_eq!(
            numbers(cut, "crop"),
            vec![f64::from(x), f64::from(y), f64::from(w), f64::from(h)],
            "{}",
            part.id
        );
        assert_eq!(
            numbers(cut, "scale"),
            vec![f64::from(part.scale)],
            "{}",
            part.id
        );
    }
}

#[test]
fn every_part_picture_builds_at_its_crop() {
    for part in &PARTS {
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
    let rig = doc::parse(RIG).expect("the rig file parses");
    let joints = tables(&rig, "joint");
    assert_eq!(joints.len(), wanderer::JOINTS.len());
    for joint in &wanderer::JOINTS {
        let t = joints
            .iter()
            .find(|t| text(t, "id") == Some(joint.id))
            .unwrap_or_else(|| panic!("`{}` is a joint in the rig file", joint.id));
        assert_eq!(
            numbers(t, "pivot"),
            vec![joint.pivot.0, joint.pivot.1],
            "{}",
            joint.id
        );
        assert_eq!(text(t, "parent"), joint.parent, "{}", joint.id);
    }
}
