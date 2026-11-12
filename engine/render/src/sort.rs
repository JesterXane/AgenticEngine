//! The painter's sort (`DECISIONS.md`, 2026-11-09, "Track G, ... M4 depth"): world layers that
//! sort draw their items back to front by a key, not in tree order. M4 step 4 in
//! `docs/design/g-depth-animation.md`.
//!
//! - **Key:** a node's Z where it or an ancestor set one ([`crate::scene::Scene::set_z`]; Z adds
//!   down the tree), else `axis · origin`, the node's origin in its pass's space along the layer's
//!   axis.
//! - **Direction:** keys are depths, as Unity's custom sort axis is: the biggest key is farthest
//!   and draws first. The engine's y points down, so a top-down or three-quarter layer sorts along
//!   `(0, -1)`: lower on screen is nearer.
//! - **Sort roots:** a sort root's whole subtree sorts at the root's key and keeps tree order
//!   inside, like Unity's Sorting Group. Root nodes are sort roots unless the game unmarks them
//!   ([`crate::scene::Scene::set_sort_root`]); the outermost sort root above an item decides, and
//!   an item with none sorts alone at its own key.
//! - **Order:** layers first, as always; within a sorting layer, by key, with equal keys in tree
//!   order. Layers without a sort setting keep tree order. Only the world pass sorts.

use std::ops::RangeInclusive;

/// Sorting for a range of world layers: along `axis` (in the pass's space; need not be unit
/// length, and `(0, 0)` sorts by Z alone).
#[derive(Clone, Debug, PartialEq)]
pub struct LayerSort {
    pub layers: RangeInclusive<i32>,
    pub axis: (f64, f64),
    /// Under a first-person eye, sort by each item's view depth instead (track G, M5-Q9 A;
    /// [`crate::first_person::view_depth_key`]): Z (none is the group's plane) and x turned into
    /// the view direction. Without an eye the layer sorts by `axis` as usual. Off by default.
    pub view_depth: bool,
}

/// Checks `sorts` and returns them in layer order. Ranges must not be empty or overlap, and axes
/// must be finite.
pub fn validate(sorts: &[LayerSort]) -> Result<Vec<LayerSort>, String> {
    let mut checked = Vec::with_capacity(sorts.len());
    for sort in sorts {
        let (start, end) = (*sort.layers.start(), *sort.layers.end());
        if start > end {
            return Err(format!(
                "a sort's layers must not be empty: {start}..={end}"
            ));
        }
        if !(sort.axis.0.is_finite() && sort.axis.1.is_finite()) {
            return Err(format!("a sort's axis must be finite, not {:?}", sort.axis));
        }
        checked.push(sort.clone());
    }
    checked.sort_by_key(|s| *s.layers.start());
    for pair in checked.windows(2) {
        if pair[0].layers.end() >= pair[1].layers.start() {
            return Err(format!(
                "sorts {:?} and {:?} overlap",
                pair[0].layers, pair[1].layers
            ));
        }
    }
    Ok(checked)
}

/// The sort setting `layer` falls under (checked by [`validate`]), if it sorts.
pub fn sort_at(sorts: &[LayerSort], layer: i32) -> Option<&LayerSort> {
    sorts.iter().find(|s| s.layers.contains(&layer))
}

/// The axis `layer` sorts along under `sorts` (checked by [`validate`]), if it sorts.
pub fn axis_at(sorts: &[LayerSort], layer: i32) -> Option<(f64, f64)> {
    sorts
        .iter()
        .find(|s| s.layers.contains(&layer))
        .map(|s| s.axis)
}

/// A sorted item's key: `z` where set, else `axis · origin`.
pub fn key(axis: (f64, f64), z: Option<f64>, origin: (f64, f64)) -> f64 {
    z.unwrap_or(axis.0 * origin.0 + axis.1 * origin.1)
}
