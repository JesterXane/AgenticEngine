//! The wanderer: the bar test's hero as a cut-out bone rig (`docs/design/bar-test.md`, step 3;
//! `DECISIONS.md`, 2026-11-13 and 14, "The wanderer's rig parts", "The part cutter fits M15 as
//! derived masters", "The wanderer's hood in the rig", "The wanderer's other fills in the rig",
//! "Sheets skip takes painted from a superseded input; the near hand gets its fill").
//!
//! Its nine parts were cut from the owner's chosen take (`art/rigs/wanderer.rig.toml`, cut by
//! `cargo xtask asset-parts`) and their hidden regions painted and kept on sheets. Each part's
//! picture is built at load: the kept master (a fill, or the cut part where none was needed or
//! kept) scaled back down by the factor the cut recorded, its alpha the cutter's silhouette mask,
//! its soft edges unmixed from the grey ground it was cut onto.
//!
//! Units are the master's pixels (the wanderer stands about 930 tall); the rig's root is on the
//! ground under it, and a game scales the root. Rotations are clockwise on screen (y down).

use engine_core::animation::{Clip, ClipFrame, ClipId, Mode};
use engine_core::bone_clip::{BoneClip, BoneTrack};
use engine_core::ease::Ease;
use engine_core::skeleton::{Bone, Pose, Skeleton};
use engine_core::slots::Slot;
use engine_core::timeline::{Key, Track};
use engine_render::atlas::AtlasBuilder;
use engine_render::color::Color;
use engine_render::gpu::Gpu;
use engine_render::image::Image;
use engine_render::renderer::Renderer;
use engine_render::rig::{Skin, SkinEntry};
use engine_render::scene::{Rect, Sprite, TextureId, Visual};
use engine_render::transform::Transform;

/// The ground point under the wanderer in the master's pixels: the rig's root.
pub const ROOT: (f64, f64) = (530.0, 990.0);
/// The grey the parts were cut onto (the cutter's `GROUND`).
const GROUND: [f64; 3] = [128.0, 128.0, 128.0];
/// The first texture id the wanderer's parts use.
pub const TEXTURES: u32 = 7_000;

/// One part as cut: its id, its parent's, its pivot (master pixels), its crop (x, y, width,
/// height) and scale from its `cut` event, and the kept picture and silhouette mask it is built
/// from.
pub struct Part {
    pub id: &'static str,
    pub parent: Option<&'static str>,
    pub pivot: (f64, f64),
    pub crop: (u32, u32, u32, u32),
    pub scale: u32,
    pub picture: &'static [u8],
    pub mask: &'static [u8],
}

macro_rules! art {
    ($path:literal) => {
        include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/art/", $path))
    };
}

/// The parts, parent before child (the skeleton's order). Pivots and parents are the rig file's;
/// crops and scales the cut events' (`tests/wanderer.rs` checks both).
pub const PARTS: [Part; 9] = [
    Part {
        id: "body",
        parent: None,
        pivot: (520.0, 560.0),
        crop: (314, 274, 376, 572),
        scale: 1,
        picture: art!("masters/character/bt-wanderer-body-fill-5.png"),
        mask: art!("rigs/wanderer-body.mask.png"),
    },
    Part {
        id: "cape",
        parent: Some("body"),
        pivot: (430.0, 320.0),
        crop: (189, 284, 257, 431),
        scale: 2,
        picture: art!("masters/character/bt-wanderer-cape-fill-1.png"),
        mask: art!("rigs/wanderer-cape.mask.png"),
    },
    Part {
        id: "far-boot",
        parent: Some("body"),
        pivot: (560.0, 815.0),
        crop: (503, 754, 170, 204),
        scale: 5,
        picture: art!("masters/character/bt-wanderer-far-boot-fill-1.png"),
        mask: art!("rigs/wanderer-far-boot.mask.png"),
    },
    Part {
        id: "near-boot",
        parent: Some("body"),
        pivot: (485.0, 815.0),
        crop: (414, 754, 159, 249),
        scale: 4,
        picture: art!("masters/character/bt-wanderer-near-boot-fill-7.png"),
        mask: art!("rigs/wanderer-near-boot.mask.png"),
    },
    Part {
        id: "hood",
        parent: Some("body"),
        pivot: (548.0, 300.0),
        crop: (379, 57, 262, 259),
        scale: 3,
        picture: art!("masters/character/bt-wanderer-hood-fill-1.png"),
        mask: art!("rigs/wanderer-hood.mask.png"),
    },
    Part {
        id: "face",
        parent: Some("hood"),
        pivot: (572.0, 270.0),
        crop: (530, 122, 107, 167),
        scale: 6,
        picture: art!("masters/character/wanderer-face-1.png"),
        mask: art!("rigs/wanderer-face.mask.png"),
    },
    Part {
        id: "far-hand",
        parent: Some("body"),
        pivot: (628.0, 545.0),
        crop: (606, 515, 96, 107),
        scale: 8,
        picture: art!("masters/character/wanderer-far-hand-1.png"),
        mask: art!("rigs/wanderer-far-hand.mask.png"),
    },
    Part {
        id: "near-hand",
        parent: Some("body"),
        pivot: (455.0, 545.0),
        crop: (394, 516, 91, 91),
        scale: 8,
        picture: art!("masters/character/bt-wanderer-near-hand-fill-2.png"),
        mask: art!("rigs/wanderer-near-hand.mask.png"),
    },
    Part {
        id: "lantern",
        parent: Some("near-hand"),
        pivot: (443.0, 586.0),
        crop: (394, 569, 106, 199),
        scale: 5,
        picture: art!("masters/character/wanderer-lantern-1.png"),
        mask: art!("rigs/wanderer-lantern.mask.png"),
    },
];

/// Draw order, back to front: the boots behind the body (the cloak's hem covers their painted
/// tops), the near hand in front of the lantern (its fingers over the handle).
pub const DRAW: [&str; 9] = [
    "cape",
    "far-boot",
    "near-boot",
    "body",
    "hood",
    "face",
    "far-hand",
    "lantern",
    "near-hand",
];

fn index(id: &str) -> usize {
    PARTS
        .iter()
        .position(|p| p.id == id)
        .unwrap_or_else(|| panic!("no part `{id}`"))
}

/// Each bone's setup offset from its parent's pivot (the root's for the body).
fn setup(part: &Part) -> (f64, f64) {
    let from = part.parent.map_or(ROOT, |p| PARTS[index(p)].pivot);
    (part.pivot.0 - from.0, part.pivot.1 - from.1)
}

/// The wanderer's skeleton: a bone a part at its pivot, unrotated.
pub fn skeleton() -> Skeleton {
    let bones = PARTS
        .iter()
        .map(|p| {
            let (x, y) = setup(p);
            Bone::new(p.id, p.parent.map(index), Transform::at(x, y), 0.0)
        })
        .collect();
    Skeleton::new(bones).expect("the wanderer's skeleton")
}

/// A slot a part, in draw order, each on its part's bone.
pub fn slots() -> Vec<Slot> {
    DRAW.iter()
        .map(|id| Slot::new(id, index(id), Some(id)))
        .collect()
}

/// Each part's sprite, placed so its pivot is its bone's origin.
pub fn skin() -> Skin {
    let entries = DRAW
        .iter()
        .enumerate()
        .map(|(slot, id)| {
            let i = index(id);
            let p = &PARTS[i];
            let (x, y, w, h) = p.crop;
            let (w, h) = (f64::from(w), f64::from(h));
            SkinEntry {
                slot,
                name: (*id).to_string(),
                visual: Visual::Sprite(Sprite {
                    texture: TextureId(TEXTURES + i as u32),
                    source: Rect {
                        x: 0.0,
                        y: 0.0,
                        width: w,
                        height: h,
                    },
                    size: (w, h),
                    anchor: (
                        (p.pivot.0 - f64::from(x)) / w,
                        (p.pivot.1 - f64::from(y)) / h,
                    ),
                    tint: Color::WHITE,
                }),
                local: Transform::IDENTITY,
            }
        })
        .collect();
    Skin {
        name: "wanderer".into(),
        entries,
    }
}

/// A part's picture at the master's scale: each pixel the mean of its `scale`-square block in
/// the kept picture; its alpha the silhouette mask's where the kept picture has the pixel (a hole
/// left unpainted stays clear); a soft edge's colour unmixed from the grey it was cut onto.
pub fn picture(part: &Part) -> Result<Image, String> {
    let kept = Image::decode_png(part.picture).map_err(|e| format!("{}: {e}", part.id))?;
    let mask = Image::decode_png(part.mask).map_err(|e| format!("{} mask: {e}", part.id))?;
    let (x0, y0, w, h) = part.crop;
    let k = part.scale;
    let (kw, kh) = kept.size();
    if kw < w * k || kh < h * k {
        return Err(format!(
            "{}: the kept picture is {kw}x{kh}, smaller than its crop scaled",
            part.id
        ));
    }
    let (mw, _) = mask.size();
    let (src, m) = (kept.rgba(), mask.rgba());
    let mut out = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let mut sum = [0u32; 4];
            for dy in 0..k {
                for dx in 0..k {
                    let i = (((y * k + dy) * kw + x * k + dx) * 4) as usize;
                    for c in 0..4 {
                        sum[c] += u32::from(src[i + c]);
                    }
                }
            }
            let n = k * k;
            let a = m[(((y0 + y) * mw + x0 + x) * 4 + 3) as usize];
            if sum[3] == 0 || a == 0 {
                out.extend([0, 0, 0, 0]);
                continue;
            }
            let af = f64::from(a) / 255.0;
            for c in 0..3 {
                let v = f64::from(sum[c]) / f64::from(n);
                // Composited as v = s·a + g·(1 − a) when cut; solve for s.
                let s = (v - GROUND[c] * (1.0 - af)) / af;
                out.push(s.round().clamp(0.0, 255.0) as u8);
            }
            out.push(a);
        }
    }
    Image::new((w, h), out)
}

/// Loads the parts' pictures into `renderer`.
pub fn load(gpu: &Gpu, renderer: &mut Renderer) -> Result<(), String> {
    let mut atlas = AtlasBuilder::default();
    for (i, part) in PARTS.iter().enumerate() {
        atlas.add(TextureId(TEXTURES + i as u32), picture(part)?);
    }
    renderer.load_atlas(gpu, &atlas)?;
    Ok(())
}

// ---- Clips ----

/// The clips, by id.
pub const IDLE: ClipId = ClipId(0);
pub const WALK: ClipId = ClipId(1);
pub const JUMP: ClipId = ClipId(2);
pub const LAND: ClipId = ClipId(3);
/// Each clip's name, length (s) and mode, in id order.
pub const CLIPS: [(&str, f64, Mode); 4] = [
    ("idle", 2.4, Mode::Loop),
    ("walk", 0.8, Mode::Loop),
    ("jump", 0.45, Mode::Once),
    ("land", 0.4, Mode::Once),
];

fn track<T: Clone + engine_core::timeline::Lerp>(keys: Vec<(f64, T)>) -> Option<Track<T>> {
    Some(Track::new(
        keys.into_iter()
            .map(|(time, value)| Key {
                time,
                value,
                ease: Ease::InOutSine,
            })
            .collect(),
    ))
}

/// A bone's track from offsets to its setup: (time, (dx, dy), rotation).
fn moves(id: &str, keys: &[(f64, (f64, f64), f64)]) -> BoneTrack {
    let bone = index(id);
    let (sx, sy) = setup(&PARTS[bone]);
    BoneTrack {
        bone,
        rotation: track(keys.iter().map(|&(t, _, r)| (t, r)).collect()),
        translation: track(
            keys.iter()
                .map(|&(t, (dx, dy), _)| (t, (sx + dx, sy + dy)))
                .collect(),
        ),
        scale: None,
    }
}

/// A bone that only turns.
fn turns(id: &str, keys: &[(f64, f64)]) -> BoneTrack {
    let keys: Vec<_> = keys.iter().map(|&(t, r)| (t, (0.0, 0.0), r)).collect();
    moves(id, &keys)
}

/// The four clips' tracks, in id order.
///
/// - **Idle** (2.4 s, looping): breathing; the body and hood rise 2 and settle, the cape and the
///   lantern sway a little out of step.
/// - **Walk** (0.8 s, looping, a stride a half): the boots pass each other under the cloak, the
///   lifted one raised 14; the body dips 5 as each boot plants and leans 0.04 forward; the hands
///   swing against the boots; the cape trails and the lantern swings, each a quarter behind.
/// - **Jump** (0.45 s, once, holding its end): a crouch (body down 14), then the stretch into the
///   air (body up 6, boots tucked 30 up and back), the cape lifting behind and the lantern lagging.
/// - **Land** (0.4 s, once): a squash (body down 16, boots apart), the cape and lantern
///   overshooting forward, then the rest pose.
pub fn bone_clips() -> [BoneClip; 4] {
    let still = (0.0, 0.0);
    let idle = BoneClip {
        tracks: vec![
            moves(
                "body",
                &[
                    (0.0, still, 0.0),
                    (1.2, (0.0, -2.0), 0.0),
                    (2.4, still, 0.0),
                ],
            ),
            moves(
                "hood",
                &[
                    (0.0, still, 0.0),
                    (1.3, (0.0, -1.5), -0.015),
                    (2.4, still, 0.0),
                ],
            ),
            turns("cape", &[(0.0, 0.0), (1.4, 0.03), (2.4, 0.0)]),
            turns("lantern", &[(0.0, -0.03), (1.2, 0.03), (2.4, -0.03)]),
        ],
    };
    let stride = 26.0;
    let lift = 14.0;
    let walk = BoneClip {
        tracks: vec![
            moves(
                "body",
                &[
                    (0.0, (0.0, 5.0), 0.04),
                    (0.2, (0.0, 0.0), 0.04),
                    (0.4, (0.0, 5.0), 0.04),
                    (0.6, (0.0, 0.0), 0.04),
                    (0.8, (0.0, 5.0), 0.04),
                ],
            ),
            moves(
                "near-boot",
                &[
                    (0.0, (stride, 0.0), -0.08),
                    (0.4, (-stride, 0.0), 0.12),
                    (0.6, (0.0, -lift), 0.0),
                    (0.8, (stride, 0.0), -0.08),
                ],
            ),
            moves(
                "far-boot",
                &[
                    (0.0, (-stride, 0.0), 0.12),
                    (0.2, (0.0, -lift), 0.0),
                    (0.4, (stride, 0.0), -0.08),
                    (0.8, (-stride, 0.0), 0.12),
                ],
            ),
            moves(
                "near-hand",
                &[
                    (0.0, (-8.0, 0.0), 0.0),
                    (0.4, (8.0, -2.0), 0.0),
                    (0.8, (-8.0, 0.0), 0.0),
                ],
            ),
            moves(
                "far-hand",
                &[
                    (0.0, (8.0, -2.0), 0.0),
                    (0.4, (-8.0, 0.0), 0.0),
                    (0.8, (8.0, -2.0), 0.0),
                ],
            ),
            turns(
                "cape",
                &[
                    (0.0, 0.08),
                    (0.2, 0.12),
                    (0.4, 0.08),
                    (0.6, 0.12),
                    (0.8, 0.08),
                ],
            ),
            turns(
                "lantern",
                &[(0.0, 0.0), (0.2, 0.1), (0.6, -0.06), (0.8, 0.0)],
            ),
            moves(
                "hood",
                &[
                    (0.0, (0.0, 1.0), 0.0),
                    (0.25, (0.0, 0.0), 0.01),
                    (0.45, (0.0, 1.0), 0.0),
                    (0.65, (0.0, 0.0), 0.01),
                    (0.8, (0.0, 1.0), 0.0),
                ],
            ),
        ],
    };
    let jump = BoneClip {
        tracks: vec![
            moves(
                "body",
                &[
                    (0.0, still, 0.0),
                    (0.1, (0.0, 14.0), 0.06),
                    (0.25, (0.0, -6.0), -0.03),
                    (0.45, (0.0, -4.0), 0.0),
                ],
            ),
            moves(
                "near-boot",
                &[
                    (0.0, still, 0.0),
                    (0.1, (4.0, -10.0), 0.0),
                    (0.3, (-10.0, -30.0), 0.25),
                    (0.45, (-8.0, -26.0), 0.2),
                ],
            ),
            moves(
                "far-boot",
                &[
                    (0.0, still, 0.0),
                    (0.1, (-4.0, -10.0), 0.0),
                    (0.3, (6.0, -24.0), 0.15),
                    (0.45, (6.0, -20.0), 0.12),
                ],
            ),
            turns(
                "cape",
                &[(0.0, 0.0), (0.1, -0.05), (0.3, 0.35), (0.45, 0.3)],
            ),
            turns(
                "lantern",
                &[(0.0, 0.0), (0.1, -0.08), (0.3, 0.22), (0.45, 0.15)],
            ),
            moves(
                "near-hand",
                &[
                    (0.0, still, 0.0),
                    (0.1, (0.0, 6.0), 0.0),
                    (0.3, (-6.0, -10.0), 0.0),
                ],
            ),
            moves(
                "far-hand",
                &[
                    (0.0, still, 0.0),
                    (0.1, (0.0, 6.0), 0.0),
                    (0.3, (6.0, -12.0), 0.0),
                ],
            ),
        ],
    };
    let land = BoneClip {
        tracks: vec![
            moves(
                "body",
                &[
                    (0.0, (0.0, -4.0), 0.0),
                    (0.08, (0.0, 16.0), 0.05),
                    (0.4, still, 0.0),
                ],
            ),
            moves(
                "near-boot",
                &[
                    (0.0, (-8.0, -26.0), 0.2),
                    (0.08, (10.0, 0.0), -0.05),
                    (0.4, still, 0.0),
                ],
            ),
            moves(
                "far-boot",
                &[
                    (0.0, (6.0, -20.0), 0.12),
                    (0.08, (-10.0, 0.0), 0.05),
                    (0.4, still, 0.0),
                ],
            ),
            turns(
                "cape",
                &[(0.0, 0.3), (0.12, -0.08), (0.28, 0.03), (0.4, 0.0)],
            ),
            turns(
                "lantern",
                &[(0.0, 0.15), (0.12, -0.18), (0.28, 0.06), (0.4, 0.0)],
            ),
            moves(
                "near-hand",
                &[
                    (0.0, (-6.0, -10.0), 0.0),
                    (0.08, (0.0, 8.0), 0.0),
                    (0.4, still, 0.0),
                ],
            ),
            moves(
                "far-hand",
                &[
                    (0.0, (6.0, -12.0), 0.0),
                    (0.08, (0.0, 8.0), 0.0),
                    (0.4, still, 0.0),
                ],
            ),
        ],
    };
    [idle, walk, jump, land]
}

/// The clips' timing, in id order: one frame each, as long as the clip.
pub fn timing() -> [Clip<(), ()>; 4] {
    CLIPS.map(|(_, duration, mode)| {
        Clip::new(
            vec![ClipFrame {
                image: (),
                duration,
                events: Vec::new(),
            }],
            mode,
        )
    })
}

/// The pose of clip `clip` at `time` seconds into it.
pub fn pose_at(skeleton: &Skeleton, clips: &[BoneClip; 4], clip: ClipId, time: f64) -> Pose {
    clips[clip.0 as usize].pose_at(skeleton, time)
}
