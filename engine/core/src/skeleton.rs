//! Skeletons and poses (3c-A step 2b; `DECISIONS.md`, track G "M6 rest": the pose lives in the
//! simulation and rigs are Rust values; design `docs/design/g-animation-particles.md`, M6.9).
//!
//! A [`Skeleton`] lists its bones parent before child, each with a setup local pose (its place in
//! its parent's space) and a length along its own x axis. A [`Pose`] holds each bone's local
//! transform; [`Skeleton::world`] composes each bone's chain of parents under a root, as the scene
//! composes a node under its parent ([`Affine::then_local`]), so a rig drawn as scene nodes
//! (step 2d) puts each bone where gameplay computes it.

use crate::state_hash::{StateHash, StateHasher};
use crate::transform::{Affine, Transform};

/// One bone: its name (unique in its skeleton), its parent's index (none for a root; always
/// before it), its setup local pose and its length along its x axis (at least 0).
#[derive(Clone, Debug, PartialEq)]
pub struct Bone {
    pub name: String,
    pub parent: Option<usize>,
    pub setup: Transform,
    pub length: f64,
}

impl Bone {
    pub fn new(name: &str, parent: Option<usize>, setup: Transform, length: f64) -> Bone {
        Bone {
            name: name.to_string(),
            parent,
            setup,
            length,
        }
    }
}

/// A checked list of bones, parent before child.
#[derive(Clone, Debug, PartialEq)]
pub struct Skeleton {
    bones: Vec<Bone>,
}

/// Each bone's local transform, in the skeleton's order.
#[derive(Clone, Debug, PartialEq)]
pub struct Pose {
    pub local: Vec<Transform>,
}

fn finite(t: &Transform) -> bool {
    [
        t.translation.0,
        t.translation.1,
        t.rotation,
        t.scale.0,
        t.scale.1,
    ]
    .iter()
    .all(|v| v.is_finite())
}

impl Skeleton {
    /// Checks the bones: each parent before its child, names unique, setups finite, lengths
    /// finite and at least 0.
    pub fn new(bones: Vec<Bone>) -> Result<Skeleton, String> {
        for (i, b) in bones.iter().enumerate() {
            if let Some(p) = b.parent
                && p >= i
            {
                return Err(format!(
                    "bone {:?}'s parent {p} must come before it (it is {i})",
                    b.name
                ));
            }
            if bones[..i].iter().any(|o| o.name == b.name) {
                return Err(format!("two bones are named {:?}", b.name));
            }
            if !finite(&b.setup) {
                return Err(format!("bone {:?}'s setup pose must be finite", b.name));
            }
            if !(b.length.is_finite() && b.length >= 0.0) {
                return Err(format!("bone {:?}'s length must be at least 0", b.name));
            }
        }
        Ok(Skeleton { bones })
    }

    pub fn bones(&self) -> &[Bone] {
        &self.bones
    }

    /// The index of the bone named `name`.
    pub fn bone(&self, name: &str) -> Option<usize> {
        self.bones.iter().position(|b| b.name == name)
    }

    /// Bone `i` and its ancestors, nearest first, the root last.
    pub fn chain(&self, i: usize) -> Vec<usize> {
        let mut out = vec![i];
        let mut at = self.bones[i].parent;
        while let Some(p) = at {
            out.push(p);
            at = self.bones[p].parent;
        }
        out
    }

    /// Every bone at its setup pose.
    pub fn setup_pose(&self) -> Pose {
        Pose {
            local: self.bones.iter().map(|b| b.setup).collect(),
        }
    }

    /// A pose has one finite transform a bone.
    pub fn check_pose(&self, pose: &Pose) -> Result<(), String> {
        if pose.local.len() != self.bones.len() {
            return Err(format!(
                "a pose of {} transforms for {} bones",
                pose.local.len(),
                self.bones.len()
            ));
        }
        if !pose.local.iter().all(finite) {
            return Err("a pose's transforms must be finite".into());
        }
        Ok(())
    }

    /// Each bone's world transform under `root`: its parent's world transform then its own local
    /// one ([`Affine::then_local`]), computed in order, parents first. `pose` has one transform a
    /// bone ([`Skeleton::check_pose`]).
    pub fn world(&self, pose: &Pose, root: Affine) -> Vec<Affine> {
        let mut world: Vec<Affine> = Vec::with_capacity(self.bones.len());
        for (b, local) in self.bones.iter().zip(&pose.local) {
            let parent = b.parent.map_or(root, |p| world[p]);
            world.push(parent.then_local(local.matrix()));
        }
        world
    }

    /// Where bone `i` ends in the world: its length along its x axis.
    pub fn end(&self, world: &[Affine], i: usize) -> (f64, f64) {
        world[i].apply((self.bones[i].length, 0.0))
    }
}

impl StateHash for Pose {
    fn hash_state(&self, hasher: &mut StateHasher) {
        self.local.hash_state(hasher);
    }
}
