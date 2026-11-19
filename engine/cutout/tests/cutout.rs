//! The cut-out rig (`engine-cutout`): reading a rig from its files, and building a part's picture.

use engine_cutout::{Part, PartArt, Rig, RigFile, picture};
use engine_render::image::Image;

/// A PNG of `w` by `h` pixels, each `rgba`.
fn png(w: u32, h: u32, rgba: [u8; 4]) -> Vec<u8> {
    Image::new((w, h), rgba.repeat((w * h) as usize))
        .unwrap()
        .encode_png()
        .unwrap()
}

/// A provenance log whose cuts recorded `crops` (x, y, w, h, scale), the last the latest.
fn log(crops: &[(u32, u32, u32, u32, u32)]) -> String {
    let mut text = String::from("format = 1\nasset = \"a\"\n");
    // An event that isn't a cut, after them, doesn't count.
    for (x, y, w, h, s) in crops {
        text += &format!(
            "\n[[event]]\nkind = \"cut\"\nactor = \"tool\"\ncrop = [{x}, {y}, {w}, {h}]\nscale = {s}\n"
        );
    }
    text += "\n[[event]]\nkind = \"selected\"\nactor = \"owner\"\n";
    text
}

/// Art for part `id` cut at `crop`.
fn art(id: &str, crop: (u32, u32, u32, u32, u32)) -> PartArt {
    PartArt::new(
        id,
        png(32, 32, [90, 120, 60, 255]),
        png(64, 64, [255; 4]),
        log(&[(0, 0, 1, 1, 1), crop]),
    )
}

const BODY: &str = r#"format = 1
id = "beast"
master = "masters/c/beast-1.png"
master_sha256 = "x"
class = "c"

[[part]]
id = "head"
parent = "neck"
pivot = [12, 3]
outline = [[0, 0], [1, 0], [1, 1]]

[[part]]
id = "neck"
parent = "body"
pivot = [10, 5]
outline = [[0, 0], [1, 0], [1, 1]]

[[part]]
id = "body"
pivot = [6, 8]
outline = [[0, 0], [1, 0], [1, 1]]

[[joint]]
id = "hip"
parent = "body"
pivot = [4, 10]
"#;

const CLOTHES: &str = r#"format = 1
id = "beast-clothes"
master = "masters/c/beast-dressed-1.png"
master_sha256 = "x"
class = "c"

[[part]]
id = "collar"
parent = "neck"
pivot = [9, 6]
outline = [[0, 0], [1, 0], [1, 1]]
"#;

fn beast() -> Result<Rig, String> {
    beast_at(100)
}

/// The beast, its textures from `textures`.
fn beast_at(textures: u32) -> Result<Rig, String> {
    Rig::read(
        "beast",
        (6.0, 15.0),
        textures,
        vec![RigFile::new(
            BODY,
            vec![
                art("body", (2, 3, 8, 7, 2)),
                art("neck", (8, 2, 4, 5, 3)),
                art("head", (10, 0, 5, 5, 1)),
            ],
        )],
    )
}

#[test]
fn a_rig_is_read_from_its_rig_file_and_its_parts_latest_cuts() {
    let rig = beast().unwrap();
    // Parts in the order the game gave their art; pivots and parents the rig file's.
    let ids: Vec<&str> = rig.parts.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(ids, ["body", "neck", "head"]);
    let (i, neck) = rig.part("neck");
    assert_eq!(i, 1);
    assert_eq!(neck.parent.as_deref(), Some("body"));
    assert_eq!(neck.pivot, (10.0, 5.0));
    // Crop and scale the latest cut's.
    assert_eq!(neck.crop, (8, 2, 4, 5));
    assert_eq!(neck.scale, 3);
    assert_eq!(rig.part("body").1.parent, None);
    // The joint, from its own table.
    assert_eq!(rig.joints.len(), 1);
    assert_eq!(rig.joints[0].id, "hip");
    assert_eq!(rig.joints[0].parent.as_deref(), Some("body"));
    assert_eq!(rig.joints[0].pivot, (4.0, 10.0));
}

#[test]
fn the_skeleton_has_a_bone_a_part_and_joint_parents_first() {
    let rig = beast().unwrap();
    let skeleton = rig.skeleton();
    let names: Vec<&str> = skeleton.bones().iter().map(|b| b.name.as_str()).collect();
    assert_eq!(names, ["body", "neck", "head", "hip"]);
    // Each bone sits at its pivot from its parent's; the root bone from the rig's root.
    assert_eq!(rig.setup("body"), (0.0, -7.0));
    assert_eq!(rig.setup("neck"), (4.0, -3.0));
    assert_eq!(rig.setup("hip"), (-2.0, 2.0));
    assert_eq!(rig.index("head"), 2);
}

#[test]
fn the_draw_order_is_back_to_front_unless_the_game_gives_one() {
    let rig = beast().unwrap();
    // A rig file lists its parts front to back.
    assert_eq!(rig.draw, ["body", "neck", "head"]);
    let slots = rig.slots();
    assert_eq!(slots[0].name, "body");
    assert_eq!(slots[0].bone, rig.index("body"));
    let rig = rig.with_draw(&["neck", "body", "head"]).unwrap();
    assert_eq!(rig.draw, ["neck", "body", "head"]);
    assert_eq!(rig.slots()[1].name, "body");
    // Each part once, and only parts.
    for bad in [
        &["neck", "body"][..],
        &["neck", "body", "head", "head"],
        &["neck", "body", "hip"],
        &["neck", "body", "tail"],
    ] {
        assert!(beast().unwrap().with_draw(bad).is_err(), "{bad:?}");
    }
}

#[test]
fn each_drawn_part_is_a_sprite_anchored_at_its_pivot() {
    let rig = beast().unwrap();
    let skin = rig.skin();
    assert_eq!(skin.entries.len(), 3);
    let neck = &skin.entries[1];
    assert_eq!((neck.slot, neck.name.as_str()), (1, "neck"));
    let engine_render::scene::Visual::Sprite(s) = neck.visual else {
        panic!("a sprite");
    };
    // The neck is the second part given: the first texture id plus one.
    assert_eq!(s.texture.0, 101);
    assert_eq!(s.size, (4.0, 5.0));
    assert_eq!(s.anchor, (0.5, 0.6));
}

#[test]
fn a_part_may_hang_from_a_part_in_another_rig_file() {
    let rig = Rig::read(
        "dressed",
        (6.0, 15.0),
        100,
        vec![
            RigFile::new(
                BODY,
                vec![
                    art("body", (2, 3, 8, 7, 2)),
                    art("neck", (8, 2, 4, 5, 3)),
                    art("head", (10, 0, 5, 5, 1)),
                ],
            ),
            RigFile::new(CLOTHES, vec![art("collar", (7, 4, 4, 4, 2))]),
        ],
    )
    .unwrap();
    assert_eq!(rig.setup("collar"), (-1.0, 1.0));
    // Each file's parts back to front, the first file's behind.
    assert_eq!(rig.draw, ["body", "neck", "head", "collar"]);
}

#[test]
fn a_rig_is_refused_where_its_files_and_art_disagree() {
    let read =
        |parts: Vec<PartArt>| Rig::read("beast", (0.0, 0.0), 0, vec![RigFile::new(BODY, parts)]);
    let all = || {
        vec![
            art("body", (2, 3, 8, 7, 2)),
            art("neck", (8, 2, 4, 5, 3)),
            art("head", (10, 0, 5, 5, 1)),
        ]
    };
    // A part with no art.
    let mut parts = all();
    parts.pop();
    assert!(read(parts).unwrap_err().contains("head"));
    // Art for a part the file hasn't.
    let mut parts = all();
    parts.push(art("tail", (0, 0, 1, 1, 1)));
    assert!(read(parts).unwrap_err().contains("tail"));
    // The same part's art twice.
    let mut parts = all();
    parts.push(art("neck", (0, 0, 1, 1, 1)));
    assert!(read(parts).unwrap_err().contains("neck"));
    // A log with no cut.
    let mut parts = all();
    parts[1].log = "format = 1\n".into();
    assert!(read(parts).unwrap_err().contains("neck"));
    // A parent no part or joint is.
    let orphan = BODY.replace(
        "parent = \"body\"\npivot = [4, 10]",
        "parent = \"tail\"\npivot = [4, 10]",
    );
    let err = Rig::read("beast", (0.0, 0.0), 0, vec![RigFile::new(orphan, all())]).unwrap_err();
    assert!(err.contains("tail"), "{err}");
}

/// A part over a 2 by 1 crop at scale 1, its kept picture `picture` and its mask `mask`.
fn part(picture: [[u8; 4]; 2], mask: [[u8; 4]; 2]) -> Part {
    let png = |pixels: [[u8; 4]; 2]| {
        Image::new((2, 1), pixels.concat())
            .unwrap()
            .encode_png()
            .unwrap()
    };
    Part {
        id: "p".into(),
        parent: None,
        pivot: (0.0, 0.0),
        crop: (0, 0, 2, 1),
        scale: 1,
        picture: png(picture).into(),
        mask: png(mask).into(),
        key_ground: false,
    }
}

#[test]
fn a_white_mask_cuts_the_part_as_before() {
    let cut = picture(&part(
        [[100, 150, 200, 255]; 2],
        [[255, 255, 255, 255], [255, 255, 255, 0]],
    ))
    .unwrap();
    assert_eq!(cut.rgba(), [100, 150, 200, 255, 0, 0, 0, 0]);
}

#[test]
fn the_masks_grey_is_a_feather_drawn_after_the_colour_is_unmixed() {
    // `DECISIONS.md`, 2026-11-16, "Track G, M15's feather: the details": the mask's alpha
    // stays the silhouette, which the colour is un-mixed by; its grey scales the alpha drawn.
    let cut = picture(&part(
        [[100, 150, 200, 255]; 2],
        [[128, 128, 128, 255], [0, 0, 0, 255]],
    ))
    .unwrap();
    // The colour is the picture's, not un-mixed as though half of it were the grey ground.
    assert_eq!(&cut.rgba()[..3], [100, 150, 200]);
    assert_eq!(cut.rgba()[3], 128);
    // A feather of 0 draws nothing.
    assert_eq!(cut.rgba()[7], 0);
    // On a soft edge of the master, the alpha drawn is the edge's times the feather.
    let soft = picture(&part(
        [[100, 150, 200, 255]; 2],
        [[128, 128, 128, 128], [255, 255, 255, 255]],
    ))
    .unwrap();
    assert_eq!(soft.rgba()[3], 64);
}

#[test]
fn a_rig_builds_its_pictures_at_the_scale_the_game_gives() {
    // `DECISIONS.md`, 2026-11-16, "Track G, the engine's cut-out rig: the details", 6.
    let rig = beast().unwrap();
    assert_eq!(rig.scale, 1.0);
    let rig = rig.with_scale(0.5).unwrap();
    let (_, body) = rig.part("body");
    // The body's crop is 8 by 7 master pixels: its picture is half that, rounded.
    assert_eq!(engine_cutout::picture_at(body, 0.5).unwrap().size(), (4, 4));
    // The sprite keeps its size in master pixels and reads the whole smaller picture.
    let engine_render::scene::Visual::Sprite(s) = rig.skin().entries[0].visual else {
        panic!("a sprite");
    };
    assert_eq!(s.size, (8.0, 7.0));
    assert_eq!((s.source.width, s.source.height), (4.0, 4.0));
    // At 1 the picture is the master-scale one, exactly.
    assert_eq!(
        engine_cutout::picture_at(body, 1.0).unwrap().rgba(),
        picture(body).unwrap().rgba()
    );
    for bad in [0.0, -0.5, 1.5, f64::NAN] {
        assert!(beast().unwrap().with_scale(bad).is_err(), "{bad}");
    }
}

#[test]
fn a_smaller_picture_averages_colour_by_alpha() {
    // One opaque red pixel beside a clear one: half as opaque, still red (not darkened by the
    // clear pixel's colour).
    let half = engine_cutout::picture_at(
        &part(
            [[200, 0, 0, 255], [0, 0, 0, 255]],
            [[255, 255, 255, 255], [255, 255, 255, 0]],
        ),
        0.5,
    )
    .unwrap();
    assert_eq!(half.size(), (1, 1));
    assert_eq!(half.rgba(), [200, 0, 0, 128]);
}

const RAISED: &str = r#"format = 1
id = "beast-head-raised"
master = "masters/c/beast-head-raised-1.png"
master_sha256 = "x"
class = "c"

[[part]]
id = "head-raised"
pivot = [20, 30]
outline = [[0, 0], [1, 0], [1, 1]]
"#;

/// The beast with its raised head as another attachment of the head's slot.
fn raised() -> Result<Rig, String> {
    beast()?.with_alternate(
        "head",
        "raised",
        RigFile::new(RAISED, vec![art("head-raised", (16, 20, 8, 12, 1))]),
    )
}

#[test]
fn a_swapped_part_from_another_rig_is_another_attachment_of_its_slot() {
    // `DECISIONS.md`, 2026-11-16, "Track G, the engine's cut-out rig: the details", 3.
    let rig = raised().unwrap();
    let head = rig.slots().iter().position(|s| s.name == "head").unwrap();
    assert_eq!(rig.slot("head"), head);
    let skin = rig.skin();
    let entry = skin
        .entries
        .iter()
        .find(|e| e.name == "raised")
        .expect("the raised head is in the skin");
    assert_eq!(entry.slot, head);
    let engine_render::scene::Visual::Sprite(s) = entry.visual else {
        panic!("a sprite");
    };
    // Its texture follows the parts'; its own pivot sits on the head's bone.
    assert_eq!(s.texture.0, 100 + 3);
    assert_eq!(s.size, (8.0, 12.0));
    assert_eq!(s.anchor, (0.5, 10.0 / 12.0));
    assert_eq!(entry.local, engine_render::transform::Transform::IDENTITY);
    // Its picture is built with the parts'.
    let mut atlas = engine_render::atlas::AtlasBuilder::default();
    rig.add_to(&mut atlas).unwrap();
}

#[test]
fn a_swap_is_shown_at_once_by_a_call_or_a_slot_clip() {
    use engine_core::slots::{SlotClip, SlotTrack, setup_slots};
    let rig = raised().unwrap();
    let slots = rig.slots();
    let head = rig.slot("head");
    let mut pose = setup_slots(&slots);
    assert_eq!(pose.slots[head].attachment.as_deref(), Some("head"));
    rig.show(&mut pose, "head", "raised").unwrap();
    assert_eq!(pose.slots[head].attachment.as_deref(), Some("raised"));
    rig.show(&mut pose, "head", "head").unwrap();
    assert_eq!(pose.slots[head].attachment.as_deref(), Some("head"));
    assert!(rig.show(&mut pose, "head", "lowered").is_err());
    assert!(rig.show(&mut pose, "tail", "raised").is_err());
    // A slot clip keys it like any attachment.
    let clip = SlotClip {
        tracks: vec![SlotTrack {
            slot: head,
            attachment: vec![(0.0, Some("head".into())), (0.5, Some("raised".into()))],
            color: None,
            alpha: None,
        }],
    };
    clip.check(&slots).unwrap();
    assert_eq!(
        clip.pose_at(&slots, 0.4).slots[head].attachment.as_deref(),
        Some("head")
    );
    assert_eq!(
        clip.pose_at(&slots, 0.6).slots[head].attachment.as_deref(),
        Some("raised")
    );
}

#[test]
fn a_swap_is_refused_where_it_cannot_be_drawn() {
    let file = || RigFile::new(RAISED, vec![art("head-raised", (16, 20, 8, 12, 1))]);
    // No such slot (a joint draws nothing).
    assert!(
        beast()
            .unwrap()
            .with_alternate("hip", "raised", file())
            .is_err()
    );
    // A name the slot already has.
    assert!(
        beast()
            .unwrap()
            .with_alternate("head", "head", file())
            .is_err()
    );
    assert!(
        raised()
            .unwrap()
            .with_alternate("head", "raised", file())
            .is_err()
    );
    // One part's art, from the file given.
    assert!(
        beast()
            .unwrap()
            .with_alternate("head", "raised", RigFile::new(RAISED, vec![]))
            .is_err()
    );
    let two = RigFile::new(
        RAISED,
        vec![
            art("head-raised", (16, 20, 8, 12, 1)),
            art("head-raised", (16, 20, 8, 12, 1)),
        ],
    );
    assert!(
        beast()
            .unwrap()
            .with_alternate("head", "raised", two)
            .is_err()
    );
}

// ---- The multi-view figure (`DECISIONS.md`, 2026-11-16, "Track G, the engine's cut-out rig: the
// details", 4 and 5) ----

use engine_core::bone_clip::{BoneClip, blend};
use engine_cutout::figure::{Figure, View, ViewClip};
use engine_render::scene::{Pass, Scene, Visual};
use engine_render::transform::Transform;

/// The beast seen from view `n`: its textures from 100 + 10n, its "stand" clip turning the neck
/// from 0 to 0.5 over 1 s and its "walk" turning it from 1 to 2 over `walk` seconds, both looping.
fn view(n: u32, walk: f64) -> View {
    let rig = beast_at(100 + 10 * n)
        .unwrap()
        .with_alternate(
            "head",
            "raised",
            RigFile::new(RAISED, vec![art("head-raised", (16, 20, 8, 12, 1))]),
        )
        .unwrap();
    let neck = |keys: &[(f64, f64)]| BoneClip {
        tracks: vec![rig.turns("neck", keys)],
    };
    let clips = vec![
        ViewClip::looping("stand", 1.0, neck(&[(0.0, 0.0), (1.0, 0.5)])),
        ViewClip::looping("walk", walk, neck(&[(0.0, 1.0), (walk, 2.0)])),
    ];
    View { rig, clips }
}

fn figure() -> (Figure, Scene) {
    let mut figure = Figure::new(vec![view(0, 2.0), view(1, 1.0)], "stand").unwrap();
    let mut scene = Scene::new();
    figure.add_to(&mut scene, Pass::World, None, 3, Transform::at(50.0, 60.0));
    (figure, scene)
}

fn step(figure: &mut Figure, scene: &mut Scene, dt: f64) {
    scene.begin_step();
    figure.step(scene, dt);
}

/// The frame's sprites, in draw order: (texture, tint alpha, x scale of its transform).
fn drawn(scene: &Scene) -> Vec<(u32, f32, f64)> {
    scene
        .frame(1.0, (400.0, 400.0))
        .world
        .items
        .iter()
        .filter_map(|item| match item.visual {
            Visual::Sprite(s) => Some((s.texture.0, s.tint.a, item.transform.m[0])),
            _ => None,
        })
        .collect()
}

fn neck_turn(figure: &Figure) -> f64 {
    let rig = &figure.views()[figure.view().0].rig;
    figure.pose().local[rig.index("neck")].rotation
}

#[test]
fn a_figure_draws_its_view_as_one_item_playing_its_clip() {
    let (mut figure, mut scene) = figure();
    step(&mut figure, &mut scene, 0.0);
    // The beast's three parts, back to front, solid.
    let textures: Vec<u32> = drawn(&scene).iter().map(|d| d.0).collect();
    assert_eq!(textures, [100, 101, 102]);
    assert!(drawn(&scene).iter().all(|d| d.1 == 1.0));
    step(&mut figure, &mut scene, 0.5);
    assert!(
        (neck_turn(&figure) - 0.25).abs() < 0.05,
        "{}",
        neck_turn(&figure)
    );
    assert_eq!(figure.clip(), ("stand", 0.5));
    // Looping on.
    step(&mut figure, &mut scene, 0.75);
    assert!((figure.clip().1 - 0.25).abs() < 1e-9);
}

#[test]
fn a_new_clip_blends_in_over_a_fifth_of_a_second() {
    let (mut figure, mut scene) = figure();
    step(&mut figure, &mut scene, 0.5);
    let left = figure.pose();
    figure.play("walk").unwrap();
    step(&mut figure, &mut scene, 0.1);
    let (skeleton, clip, neck) = {
        let v = &figure.views()[0];
        (
            v.rig.skeleton(),
            v.clips[1].bones.clone(),
            v.rig.index("neck"),
        )
    };
    let walk = clip.pose_at(&skeleton, 0.1);
    let expected = blend(&left, &walk, 0.5);
    assert!((figure.pose().local[neck].rotation - expected.local[neck].rotation).abs() < 1e-9);
    step(&mut figure, &mut scene, 0.1);
    let walk = clip.pose_at(&skeleton, 0.2);
    assert!((figure.pose().local[neck].rotation - walk.local[neck].rotation).abs() < 1e-9);
    assert!(figure.play("run").is_err());
}

#[test]
fn a_new_view_fades_in_over_the_old_one_and_carries_the_clip_on() {
    let (mut figure, mut scene) = figure();
    figure.play("walk").unwrap();
    step(&mut figure, &mut scene, 0.5);
    // A quarter through view 0's 2 s walk.
    assert_eq!(figure.clip(), ("walk", 0.25));
    figure.face(&mut scene, 1, false).unwrap();
    step(&mut figure, &mut scene, 0.05);
    let d = drawn(&scene);
    // The old view solid underneath, the new one over it half faded in.
    let textures: Vec<u32> = d.iter().map(|d| d.0).collect();
    assert_eq!(textures, [100, 101, 102, 110, 111, 112]);
    assert!(d[..3].iter().all(|d| d.1 == 1.0));
    assert!(d[3..].iter().all(|d| (d.1 - 0.5).abs() < 1e-6), "{d:?}");
    step(&mut figure, &mut scene, 0.05);
    // Done: the old view gone, the new one solid.
    let d = drawn(&scene);
    assert_eq!(d.iter().map(|d| d.0).collect::<Vec<_>>(), [110, 111, 112]);
    assert!(d.iter().all(|d| d.1 == 1.0));
    // The walk carried on at the same point in its cycle: 0.35 of the way through, which is 0.35 s
    // into view 1's 1 s walk.
    assert_eq!(figure.view(), (1, false));
    assert!((figure.clip().1 - 0.35).abs() < 1e-9);
    let v = &figure.views()[1];
    let walk = v.clips[1].bones.pose_at(&v.rig.skeleton(), 0.35);
    let neck = v.rig.index("neck");
    assert!((figure.pose().local[neck].rotation - walk.local[neck].rotation).abs() < 1e-9);
    assert!(figure.face(&mut scene, 2, false).is_err());
}

#[test]
fn a_mirrored_view_flips_its_root() {
    let (mut figure, mut scene) = figure();
    figure.face(&mut scene, 0, true).unwrap();
    step(&mut figure, &mut scene, 0.1);
    let d = drawn(&scene);
    assert_eq!(d.len(), 3);
    assert!(d.iter().all(|d| d.2 < 0.0), "{d:?}");
}

#[test]
fn a_swap_shows_in_every_view_from_then_on() {
    let (mut figure, mut scene) = figure();
    figure.show("head", "raised").unwrap();
    step(&mut figure, &mut scene, 0.0);
    // The raised head's texture follows the parts'.
    assert_eq!(
        drawn(&scene).iter().map(|d| d.0).collect::<Vec<_>>(),
        [100, 101, 103]
    );
    figure.face(&mut scene, 1, false).unwrap();
    step(&mut figure, &mut scene, 0.1);
    assert_eq!(
        drawn(&scene).iter().map(|d| d.0).collect::<Vec<_>>(),
        [110, 111, 113]
    );
    figure.show("head", "head").unwrap();
    step(&mut figure, &mut scene, 0.0);
    assert_eq!(
        drawn(&scene).iter().map(|d| d.0).collect::<Vec<_>>(),
        [110, 111, 112]
    );
    assert!(figure.show("head", "lowered").is_err());
}

#[test]
fn a_figure_needs_the_same_clips_in_every_view() {
    let mut odd = view(1, 1.0);
    odd.clips.pop();
    assert!(Figure::new(vec![view(0, 2.0), odd], "stand").is_err());
    assert!(Figure::new(vec![view(0, 2.0)], "run").is_err());
    assert!(Figure::new(Vec::new(), "stand").is_err());
}

/// Track P step 4 (`DECISIONS.md`, 2026-11-18, "Track P step 4, rigs and derived textures by
/// name"): a rig's pictures by name, `<rig>/<part>` (an alternate `<rig>/<slot>-<name>`), and its
/// skin's textures from the registry instead of a numeric base.
#[test]
fn a_rigs_textures_go_by_name() {
    use engine_render::named::NamedAtlas;
    let mut rig = raised().unwrap();
    assert_eq!(
        rig.texture_names(),
        [
            "beast/body",
            "beast/neck",
            "beast/head",
            "beast/head-raised"
        ]
    );
    let mut named = NamedAtlas::new(500);
    rig.add_named(&mut named).unwrap();
    let mut atlas = engine_render::atlas::AtlasBuilder::default();
    let registry = named.finish(&mut atlas).unwrap();
    rig.use_names(&registry).unwrap();
    let textures: Vec<u32> = rig
        .skin()
        .entries
        .iter()
        .map(|e| match &e.visual {
            engine_render::scene::Visual::Sprite(s) => s.texture.0,
            _ => panic!("a sprite"),
        })
        .collect();
    // Sorted: beast/body 500, beast/head 501, beast/head-raised 502, beast/neck 503; the skin is in
    // draw order, then the alternate.
    let id = |n: &str| registry.get(n).unwrap().id();
    let mut want: Vec<u32> = rig.draw.iter().map(|p| id(&format!("beast/{p}"))).collect();
    want.push(id("beast/head-raised"));
    assert_eq!(textures, want);
    assert_eq!(id("beast/body"), 500);
    let mut unnamed = raised().unwrap();
    let empty = engine_assets::Registry::<engine_assets::Texture>::build([]).unwrap();
    let missing = unnamed.use_names(&empty).unwrap_err().to_string();
    assert!(missing.contains("beast/body"), "{missing}");
}
