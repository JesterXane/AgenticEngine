//! Rigs in the scene (3c-A step 2d; `DECISIONS.md`, track G "M6 rest": rigs are node hierarchies
//! with front and back copies; design `docs/design/g-animation-particles.md`, M6-Q17 C).
//!
//! A [`engine_core::skeleton::Skeleton`] becomes a tree of group nodes: a root (a sort root, so
//! the rig sorts as one item) at the rig's place, then each bone a group node under its parent
//! bone's node (a root bone under the rig's root), each at its setup pose. Attachments (sprites,
//! meshes, anything) are child nodes of a bone ([`attach`]), drawn in tree order. Each step the
//! game syncs its pose ([`sync`]: each bone's local transform), and the scene blends each local
//! transform between steps, so joints stay joined at any alpha. Front and back copies of a part
//! (an arm behind or before the body) are two attachments shown one at a time (sprite swap,
//! step 3).

use crate::scene::{NodeId, Pass, Scene, Visual};
use crate::transform::Transform;
use engine_core::skeleton::{Pose, Skeleton};

/// A rig's nodes: its root, then each bone's node in the skeleton's order.
#[derive(Clone, Debug, PartialEq)]
pub struct RigNodes {
    pub root: NodeId,
    pub bones: Vec<NodeId>,
    pub pass: Pass,
    pub layer: i32,
}

/// Adds `skeleton` to `scene` as a rig on `layer` under `parent` at `at`: a sort-root group, and a
/// group node a bone at its setup pose.
pub fn add_rig(
    scene: &mut Scene,
    pass: Pass,
    parent: Option<NodeId>,
    layer: i32,
    at: Transform,
    skeleton: &Skeleton,
) -> RigNodes {
    let root = scene.add(pass, parent, layer, Visual::Group, at);
    scene.set_sort_root(root, true);
    let mut bones: Vec<NodeId> = Vec::with_capacity(skeleton.bones().len());
    for bone in skeleton.bones() {
        let under = bone.parent.map_or(root, |p| bones[p]);
        bones.push(scene.add(pass, Some(under), layer, Visual::Group, bone.setup));
    }
    RigNodes {
        root,
        bones,
        pass,
        layer,
    }
}

/// Adds `visual` to bone `bone` of `rig` at `local` (in the bone's space), on the rig's layer,
/// drawn after what the bone already holds. Gives its node.
pub fn attach(
    scene: &mut Scene,
    rig: &RigNodes,
    bone: usize,
    visual: Visual,
    local: Transform,
) -> NodeId {
    scene.add(rig.pass, Some(rig.bones[bone]), rig.layer, visual, local)
}

/// Sets each bone's node to `pose`'s local transform for this step (blended from the last step's
/// by the scene). `pose` has one transform a bone of the rig.
pub fn sync(scene: &mut Scene, rig: &RigNodes, pose: &Pose) {
    for (node, local) in rig.bones.iter().zip(&pose.local) {
        scene.set_transform(*node, *local);
    }
}

/// What a skin draws for one of a slot's attachment names: a visual at a place in the slot's
/// bone's space.
#[derive(Clone, Debug, PartialEq)]
pub struct SkinEntry {
    pub slot: usize,
    pub name: String,
    pub visual: Visual,
    pub local: Transform,
}

/// A named set of attachments (`DECISIONS.md`, track G "M6 rest", M6-Q20 B): which art each
/// slot's names draw. Skins combine, a later one's entry for a slot and name replacing an earlier
/// one's, so a villager can be a body skin plus a hat skin.
#[derive(Clone, Debug, PartialEq)]
pub struct Skin {
    pub name: String,
    pub entries: Vec<SkinEntry>,
}

/// The entries of `skins` combined in order: one entry a slot and name, the last one given.
pub fn combine(skins: &[&Skin]) -> Vec<SkinEntry> {
    let mut out: Vec<SkinEntry> = Vec::new();
    for skin in skins {
        for e in &skin.entries {
            match out
                .iter_mut()
                .find(|o| o.slot == e.slot && o.name == e.name)
            {
                Some(o) => *o = e.clone(),
                None => out.push(e.clone()),
            }
        }
    }
    out
}

/// A rig's attachment nodes: each slot's (in slot order), with each attachment's name and its
/// visual as the skin gave it (before the slot's colour).
#[derive(Clone, Debug, PartialEq)]
pub struct RigSlots {
    pub slots: Vec<Vec<(String, NodeId, Visual)>>,
}

impl RigSlots {
    /// Whether every attachment `clip` keys exists in its slot (an unknown name is refused).
    pub fn check_clip(&self, clip: &engine_core::slots::SlotClip) -> Result<(), String> {
        for t in &clip.tracks {
            let have = self
                .slots
                .get(t.slot)
                .ok_or_else(|| format!("no slot {}", t.slot))?;
            for (_, name) in &t.attachment {
                if let Some(name) = name
                    && !have.iter().any(|(n, _, _)| n == name)
                {
                    return Err(format!("slot {} has no attachment {name:?}", t.slot));
                }
            }
        }
        Ok(())
    }
}

/// Adds every attachment `skins` (combined) give `slots` to `rig`: a node for each on its slot's
/// bone, drawn in slot order (its draw order the slot's index, `DECISIONS.md`, "3c-A step 3, slot
/// draw order"), shown only while its slot shows it (the setup's at first). `slots` are checked
/// against the rig's skeleton ([`engine_core::slots::check_slots`]).
pub fn add_slots(
    scene: &mut Scene,
    rig: &RigNodes,
    slots: &[engine_core::slots::Slot],
    skins: &[&Skin],
) -> RigSlots {
    let entries = combine(skins);
    let mut out = RigSlots {
        slots: vec![Vec::new(); slots.len()],
    };
    for (i, slot) in slots.iter().enumerate() {
        for e in entries.iter().filter(|e| e.slot == i) {
            let node = attach(scene, rig, slot.bone, e.visual, e.local);
            scene.set_draw_order(node, Some(i as i32));
            scene.set_visible(node, slot.setup.as_deref() == Some(e.name.as_str()));
            out.slots[i].push((e.name.clone(), node, e.visual));
        }
    }
    out
}

/// `visual` tinted by a slot's colour (red, green, blue and alpha multipliers; premultiplied, so
/// alpha scales every channel): sprites and meshes; other visuals as they are.
pub fn tinted(visual: Visual, color: [f64; 4]) -> Visual {
    let tint = |c: crate::color::Color| crate::color::Color {
        r: c.r * (color[0] * color[3]) as f32,
        g: c.g * (color[1] * color[3]) as f32,
        b: c.b * (color[2] * color[3]) as f32,
        a: c.a * color[3] as f32,
    };
    match visual {
        Visual::Sprite(mut s) => {
            s.tint = tint(s.tint);
            Visual::Sprite(s)
        }
        Visual::Mesh { mesh, tint: t } => Visual::Mesh {
            mesh,
            tint: tint(t),
        },
        other => other,
    }
}

/// Shows each slot's attachment as `pose` says (hiding the others) and tints it by the slot's
/// colour. An attachment name the slot doesn't have shows nothing.
pub fn sync_slots(scene: &mut Scene, rig_slots: &RigSlots, pose: &engine_core::slots::SlotPose) {
    for (nodes, state) in rig_slots.slots.iter().zip(&pose.slots) {
        for (name, node, visual) in nodes {
            let shown = state.attachment.as_deref() == Some(name.as_str());
            scene.set_visible(*node, shown);
            if shown {
                scene.set_visual(*node, tinted(*visual, state.color));
            }
        }
    }
}
