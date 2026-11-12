//! Cover for aim assist (track G, M10 step 2; `DECISIONS.md`, 2026-11-12, "Track G, M10 aim
//! assist", Q3: candidates behind cover are left out, by a cast against `Solids` with the
//! shot's mask). The choice itself is `engine_core::aim_assist`.

use engine_core::aim_assist::AimCandidate;
use engine_core::vec::Vec3;

use crate::solids::Solids;

/// Marks hidden each candidate whose aim point a solid on a layer in `mask` blocks, cast as a
/// point going straight from `eye` to it ([`Solids::cast`]). Pass the shot's solid mask, so
/// assist never pulls toward something the shot can't reach. A candidate already hidden stays
/// hidden; nothing else changes.
pub fn mark_hidden<K>(solids: &Solids, eye: Vec3, candidates: &mut [AimCandidate<K>], mask: u32) {
    for c in candidates.iter_mut().filter(|c| c.visible) {
        if solids.cast(eye, c.point, mask).is_some() {
            c.visible = false;
        }
    }
}
