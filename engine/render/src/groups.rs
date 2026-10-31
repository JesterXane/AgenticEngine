//! Layer groups (`DECISIONS.md`, "Layer groups and HDR"): ranges of world layers that render
//! into their own offscreen targets at their own render scale, then composite back to front.
//! Each group sees the camera's view through its parallax and zoom factors, so a far group can
//! scroll slower than the playfield and a near one faster. World layers outside every group
//! draw in implicit groups (scale 1, no parallax or zoom) between them, keeping layer order.

use crate::scene::{Frame, PassFrame, View};
use crate::transform::Affine;
use std::ops::RangeInclusive;

/// The smallest render scale a group takes.
pub const MIN_SCALE: f64 = 0.25;
/// Group scales are rounded to sixteenths.
pub const SCALE_STEPS: f64 = 16.0;

/// A range of world layers drawn together into one offscreen target.
#[derive(Clone, Debug, PartialEq)]
pub struct LayerGroup {
    pub layers: RangeInclusive<i32>,
    /// The target's size against the output's, [`MIN_SCALE`] to 1.
    pub scale: f64,
    /// How far the group moves with the camera in x and y: 0 stays put (a sky), 1 moves with
    /// the playfield, above 1 rushes past (a foreground).
    pub parallax: (f64, f64),
    /// Multiplies the camera's zoom.
    pub zoom: f64,
}

impl LayerGroup {
    /// `layers` at full scale, moving and zooming with the camera.
    pub fn new(layers: RangeInclusive<i32>) -> Self {
        LayerGroup {
            layers,
            scale: 1.0,
            parallax: (1.0, 1.0),
            zoom: 1.0,
        }
    }

    /// What the group sees of the camera's `view`.
    pub fn view(&self, view: View) -> View {
        View {
            center: (
                view.center.0 * self.parallax.0,
                view.center.1 * self.parallax.1,
            ),
            zoom: view.zoom * self.zoom,
        }
    }
}

/// Checks `groups` and returns them sorted back to front, with their scales rounded to
/// sixteenths. Ranges must not be empty or overlap; scales must be [`MIN_SCALE`] to 1; zooms
/// above zero; parallax finite.
pub fn validate(groups: &[LayerGroup]) -> Result<Vec<LayerGroup>, String> {
    let mut checked = Vec::with_capacity(groups.len());
    for group in groups {
        let (start, end) = (*group.layers.start(), *group.layers.end());
        if start > end {
            return Err(format!(
                "a group's layers must not be empty: {start}..={end}"
            ));
        }
        if !(MIN_SCALE..=1.0).contains(&group.scale) {
            return Err(format!(
                "a group's scale must be {MIN_SCALE} to 1, not {}",
                group.scale
            ));
        }
        if !(group.zoom.is_finite() && group.zoom > 0.0) {
            return Err(format!(
                "a group's zoom must be above 0, not {}",
                group.zoom
            ));
        }
        if !(group.parallax.0.is_finite() && group.parallax.1.is_finite()) {
            return Err(format!(
                "a group's parallax must be finite, not {:?}",
                group.parallax
            ));
        }
        let mut group = group.clone();
        group.scale = (group.scale * SCALE_STEPS).round() / SCALE_STEPS;
        checked.push(group);
    }
    checked.sort_by_key(|g| *g.layers.start());
    for pair in checked.windows(2) {
        if pair[0].layers.end() >= pair[1].layers.start() {
            return Err(format!(
                "layer groups {:?} and {:?} overlap",
                pair[0].layers, pair[1].layers
            ));
        }
    }
    Ok(checked)
}

/// One group's part of a frame: its world items, seen through its view, and no screen items.
#[derive(Clone, Debug, PartialEq)]
pub struct GroupFrame {
    pub group: LayerGroup,
    /// Made for layers outside every group.
    pub implicit: bool,
    pub frame: Frame,
}

/// Splits `frame`'s world pass by `groups` (checked by [`validate`]), back to front. Groups
/// with nothing to draw are left out. The screen pass is drawn apart, after the groups.
pub fn split(frame: &Frame, groups: &[LayerGroup], viewport: (f64, f64)) -> Vec<GroupFrame> {
    let mut out: Vec<(Option<usize>, GroupFrame)> = Vec::new();
    for item in &frame.world.items {
        let index = groups.iter().position(|g| g.layers.contains(&item.layer));
        match out.last_mut() {
            Some((last, group)) if *last == index => {
                group.frame.world.items.push(item.clone());
                if group.implicit {
                    // An implicit group spans the layers it was made for.
                    group.group.layers = *group.group.layers.start()..=item.layer;
                }
            }
            _ => {
                let (group, view, matrix) = match index {
                    Some(i) => {
                        let view = groups[i].view(frame.view);
                        (groups[i].clone(), view, view.matrix(viewport))
                    }
                    None => (
                        LayerGroup::new(item.layer..=item.layer),
                        frame.view,
                        frame.world.view,
                    ),
                };
                out.push((
                    index,
                    GroupFrame {
                        group,
                        implicit: index.is_none(),
                        frame: Frame {
                            world: PassFrame {
                                view: matrix,
                                items: vec![item.clone()],
                            },
                            screen: PassFrame {
                                view: Affine::IDENTITY,
                                items: Vec::new(),
                            },
                            view,
                        },
                    },
                ));
            }
        }
    }
    out.into_iter().map(|(_, group)| group).collect()
}
