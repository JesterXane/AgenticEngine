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
