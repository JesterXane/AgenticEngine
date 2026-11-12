//! Slots (3c-A step 3b; `DECISIONS.md`, track G "M6 rest": clips key attachments, tint and alpha;
//! attachments plus skins; design `docs/design/g-animation-particles.md`, M6-Q18 B and M6-Q20 B).
//!
//! A [`Slot`] sits on a bone and shows one named attachment at a time (or none), tinted by its
//! colour (red, green, blue and alpha multipliers). The names are placeholders: a skin (in
//! `engine-render`, where the art is) says what each name draws. The list's order is the draw
//! order, back to front (`DECISIONS.md`, "3c-A step 3, slot draw order"). A [`SlotPose`] holds
//! each slot's state for a step; a [`SlotClip`], sharing its id with the flipbook `Clip` that
//! times it, keys a slot's attachment (held from key to key) and its colour (eased tracks).
//! Blends ([`blend_slots`]) mix colour by the player's weight and show the destination's
//! attachment from the switch, as flipbooks do (my detail).

use crate::animation::{Clip, Player};
use crate::skeleton::Skeleton;
use crate::state_hash::{StateHash, StateHasher};
use crate::timeline::Track;

/// One slot: its name (unique), its bone, the attachment it shows at setup and its setup colour.
#[derive(Clone, Debug, PartialEq)]
pub struct Slot {
    pub name: String,
    pub bone: usize,
    pub setup: Option<String>,
    pub color: [f64; 4],
}

impl Slot {
    /// A slot on `bone` showing `setup`, untinted.
    pub fn new(name: &str, bone: usize, setup: Option<&str>) -> Slot {
        Slot {
            name: name.to_string(),
            bone,
            setup: setup.map(str::to_string),
            color: [1.0; 4],
        }
    }
}

/// Bones in range, names unique, colours finite and at least 0.
pub fn check_slots(skeleton: &Skeleton, slots: &[Slot]) -> Result<(), String> {
    let bones = skeleton.bones().len();
    for (i, s) in slots.iter().enumerate() {
        if s.bone >= bones {
            return Err(format!(
                "slot {:?} is on bone {} of {bones}",
                s.name, s.bone
            ));
        }
        if slots[..i].iter().any(|o| o.name == s.name) {
            return Err(format!("two slots are named {:?}", s.name));
        }
        if !s.color.iter().all(|c| c.is_finite() && *c >= 0.0) {
            return Err(format!(
                "slot {:?}'s colour must be finite and at least 0",
                s.name
            ));
        }
    }
    Ok(())
}

/// One slot's state: the attachment it shows (none: nothing) and its colour.
#[derive(Clone, Debug, PartialEq)]
pub struct SlotState {
    pub attachment: Option<String>,
    pub color: [f64; 4],
}

/// Each slot's state, in the slots' order.
#[derive(Clone, Debug, PartialEq)]
pub struct SlotPose {
    pub slots: Vec<SlotState>,
}

impl StateHash for SlotPose {
    fn hash_state(&self, hasher: &mut StateHasher) {
        (self.slots.len() as u64).hash_state(hasher);
        for s in &self.slots {
            match &s.attachment {
                None => 0u8.hash_state(hasher),
                Some(name) => {
                    1u8.hash_state(hasher);
                    (name.len() as u64).hash_state(hasher);
                    for b in name.bytes() {
                        b.hash_state(hasher);
                    }
                }
            }
            s.color.hash_state(hasher);
        }
    }
}

/// Every slot at its setup.
pub fn setup_slots(slots: &[Slot]) -> SlotPose {
    SlotPose {
        slots: slots
            .iter()
            .map(|s| SlotState {
                attachment: s.setup.clone(),
                color: s.color,
            })
            .collect(),
    }
}

/// One slot's keys: its attachment, held from each key to the next (times in order), its colour
/// (red, green and blue tracks) and its alpha; unkeyed channels keep the setup's.
#[derive(Clone, Debug, PartialEq)]
pub struct SlotTrack {
    pub slot: usize,
    pub attachment: Vec<(f64, Option<String>)>,
    pub color: Option<[Track<f64>; 3]>,
    pub alpha: Option<Track<f64>>,
}

/// A clip's slot keys.
#[derive(Clone, Debug, PartialEq)]
pub struct SlotClip {
    pub tracks: Vec<SlotTrack>,
}

impl SlotClip {
    /// Each track names a slot, at most one track a slot, attachment keys in time order.
    pub fn check(&self, slots: &[Slot]) -> Result<(), String> {
        for (i, t) in self.tracks.iter().enumerate() {
            if t.slot >= slots.len() {
                return Err(format!(
                    "a slot clip keys slot {} of {}",
                    t.slot,
                    slots.len()
                ));
            }
            if self.tracks[..i].iter().any(|o| o.slot == t.slot) {
                return Err(format!("a slot clip keys slot {} twice", t.slot));
            }
            let out_of_order = |w: &[(f64, Option<String>)]| w[1].0 < w[0].0 || w[0].0.is_nan();
            if t.attachment.windows(2).any(out_of_order) {
                return Err("a slot's attachment keys must be in time order".into());
            }
        }
        Ok(())
    }

    /// Each slot's state at `time` seconds into a pass.
    pub fn pose_at(&self, slots: &[Slot], time: f64) -> SlotPose {
        let mut pose = setup_slots(slots);
        for t in &self.tracks {
            let state = &mut pose.slots[t.slot];
            // The last key at or before the time; before the first, the first's.
            let at = t.attachment.partition_point(|(k, _)| *k <= time);
            if let Some((_, name)) = t.attachment.get(at.max(1) - 1) {
                state.attachment = name.clone();
            }
            if let Some([r, g, b]) = &t.color {
                state.color[0] = r.sample(time);
                state.color[1] = g.sample(time);
                state.color[2] = b.sample(time);
            }
            if let Some(a) = &t.alpha {
                state.color[3] = a.sample(time);
            }
        }
        pose
    }
}

/// `from` toward `to` by `weight`: colours mixed linearly; each slot shows `to`'s attachment once
/// the weight is above 0 (so exactly `from` at 0 and `to` at 1).
pub fn blend_slots(from: &SlotPose, to: &SlotPose, weight: f64) -> SlotPose {
    if weight <= 0.0 {
        return from.clone();
    }
    if weight >= 1.0 {
        return to.clone();
    }
    SlotPose {
        slots: from
            .slots
            .iter()
            .zip(&to.slots)
            .map(|(a, b)| SlotState {
                attachment: b.attachment.clone(),
                color: std::array::from_fn(|i| a.color[i] + (b.color[i] - a.color[i]) * weight),
            })
            .collect(),
    }
}

/// The slots `player` gives now: its clip's slot keys (`slot_clips` indexed by its clip id) at its
/// time within the pass, blended from `left` by its weight.
pub fn animate_slots<F, E>(
    slots: &[Slot],
    clips: &[Clip<F, E>],
    slot_clips: &[SlotClip],
    player: &Player,
    left: &SlotPose,
) -> SlotPose {
    let to = slot_clips[player.clip().0 as usize].pose_at(slots, player.pass_time(clips));
    blend_slots(left, &to, player.weight())
}
