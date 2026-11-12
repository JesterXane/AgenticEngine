//! Bone clips (3c-A step 2c; `DECISIONS.md`, track G "M6 rest": clips key rotation, translation
//! and scale per bone; one track blended by the player's weight; design
//! `docs/design/g-animation-particles.md`, M6.9 and M6-Q18).
//!
//! A bone clip is the flipbook machinery's [`Clip`] (its timing, mode and events: a frame's
//! events fire as it is entered, from the destination only) beside a [`BoneClip`] of per-bone
//! [`Track`]s sharing its [`crate::animation::ClipId`]. [`animate`] samples the playing clip's
//! tracks at the player's time within the pass, then blends from the pose the player left by its
//! weight ([`blend`]: translation and scale linearly, rotation the short way round). The game keeps
//! the pose it left (the pose at the switch) beside the player. Slot keys (attachments, tint and
//! alpha) come with slots in step 3.
//!
//! Bone clips are for once and loop clips (my detail): a ping-pong or reverse clip's tracks are
//! sampled at its pass time as it runs, not mirrored.

use crate::animation::{Clip, Player};
use crate::skeleton::{Pose, Skeleton};
use crate::timeline::Track;
use crate::transform::Transform;

/// One bone's keyed channels; an unkeyed channel keeps the setup pose's.
#[derive(Clone, Debug, PartialEq)]
pub struct BoneTrack {
    pub bone: usize,
    pub rotation: Option<Track<f64>>,
    pub translation: Option<Track<(f64, f64)>>,
    pub scale: Option<Track<(f64, f64)>>,
}

/// A clip's per-bone tracks.
#[derive(Clone, Debug, PartialEq)]
pub struct BoneClip {
    pub tracks: Vec<BoneTrack>,
}

impl BoneClip {
    /// Each track names a bone of `skeleton`, at most one track a bone.
    pub fn check(&self, skeleton: &Skeleton) -> Result<(), String> {
        let n = skeleton.bones().len();
        for (i, t) in self.tracks.iter().enumerate() {
            if t.bone >= n {
                return Err(format!("a bone clip keys bone {} of {n}", t.bone));
            }
            if self.tracks[..i].iter().any(|o| o.bone == t.bone) {
                return Err(format!("a bone clip keys bone {} twice", t.bone));
            }
        }
        Ok(())
    }

    /// The pose at `time` seconds into a pass: `skeleton`'s setup pose with each keyed channel
    /// sampled.
    pub fn pose_at(&self, skeleton: &Skeleton, time: f64) -> Pose {
        let mut pose = skeleton.setup_pose();
        for t in &self.tracks {
            let local: &mut Transform = &mut pose.local[t.bone];
            if let Some(r) = &t.rotation {
                local.rotation = r.sample(time);
            }
            if let Some(p) = &t.translation {
                local.translation = p.sample(time);
            }
            if let Some(s) = &t.scale {
                local.scale = s.sample(time);
            }
        }
        pose
    }
}

/// `from` blended toward `to` by `weight` (0 to 1), bone by bone ([`Transform::lerp`]:
/// translation and scale linearly, rotation the short way round; exactly `from` at 0 and `to` at
/// 1). Both have the same bones.
pub fn blend(from: &Pose, to: &Pose, weight: f64) -> Pose {
    Pose {
        local: from
            .local
            .iter()
            .zip(&to.local)
            .map(|(a, b)| Transform::lerp(a, b, weight))
            .collect(),
    }
}

/// The pose `player` gives now: its clip's tracks (`bone_clips` indexed by its clip id, beside
/// the `clips` that time them) at its time within the pass, blended from `left` (the pose it
/// switched from) by its weight.
pub fn animate<F, E>(
    skeleton: &Skeleton,
    clips: &[Clip<F, E>],
    bone_clips: &[BoneClip],
    player: &Player,
    left: &Pose,
) -> Pose {
    let to = bone_clips[player.clip().0 as usize].pose_at(skeleton, player.pass_time(clips));
    blend(left, &to, player.weight())
}
