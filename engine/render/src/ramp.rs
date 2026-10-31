//! Values ramped across spans of world layers (fog, ambient light): a value at each end of a
//! span, evenly between, checked, looked up by layer and blended between steps.

use engine_core::timeline::Lerp;
use std::fmt::Debug;
use std::ops::RangeInclusive;

/// A value a [`LayerRamp`] can hold.
pub trait RampValue: Lerp + Copy + Debug + PartialEq {
    /// What the value is called in errors ("fog", "ambient").
    const NAME: &'static str;
    fn check(&self) -> Result<(), String>;
}

/// A value over a span of world layers: `far` at its first (backmost) layer, `near` at its
/// last, evenly between.
#[derive(Clone, Debug, PartialEq)]
pub struct LayerRamp<T> {
    pub layers: RangeInclusive<i32>,
    pub near: T,
    pub far: T,
}

impl<T: RampValue> LayerRamp<T> {
    /// The same `value` on every layer of `layers`.
    pub fn new(layers: RangeInclusive<i32>, value: T) -> Self {
        LayerRamp {
            layers,
            near: value,
            far: value,
        }
    }

    /// The value on `layer`, one of the range's.
    pub fn at(&self, layer: i32) -> T {
        let (start, end) = (*self.layers.start(), *self.layers.end());
        if end <= start {
            return self.near;
        }
        let t = (end as f64 - layer as f64) / (end as f64 - start as f64);
        T::lerp(&self.near, &self.far, t)
    }
}

/// Checks `ranges` and returns them sorted back to front. Ranges must not be empty or overlap,
/// and both ends' values must pass their check.
pub fn validate<T: RampValue>(ranges: &[LayerRamp<T>]) -> Result<Vec<LayerRamp<T>>, String> {
    for range in ranges {
        if range.layers.is_empty() {
            return Err(format!(
                "a {} range's layers must not be empty: {:?}",
                T::NAME,
                range.layers
            ));
        }
        range.near.check()?;
        range.far.check()?;
    }
    let mut checked = ranges.to_vec();
    checked.sort_by_key(|r| *r.layers.start());
    for pair in checked.windows(2) {
        if pair[0].layers.end() >= pair[1].layers.start() {
            return Err(format!(
                "{} ranges {:?} and {:?} overlap",
                T::NAME,
                pair[0].layers,
                pair[1].layers
            ));
        }
    }
    Ok(checked)
}

/// The value on `layer` from `ranges` (checked by [`validate`]), if a range covers it.
pub fn value_at<T: RampValue>(ranges: &[LayerRamp<T>], layer: i32) -> Option<T> {
    ranges
        .iter()
        .find(|r| r.layers.contains(&layer))
        .map(|r| r.at(layer))
}

/// `previous` blended `t` of the way to `current` when both cover the same layers, range by
/// range; otherwise `current`.
pub fn blend<T: RampValue>(
    previous: &[LayerRamp<T>],
    current: &[LayerRamp<T>],
    t: f64,
) -> Vec<LayerRamp<T>> {
    let same = previous.len() == current.len()
        && previous
            .iter()
            .zip(current)
            .all(|(a, b)| a.layers == b.layers);
    if !same {
        return current.to_vec();
    }
    previous
        .iter()
        .zip(current)
        .map(|(a, b)| LayerRamp {
            layers: b.layers.clone(),
            near: T::lerp(&a.near, &b.near, t),
            far: T::lerp(&a.far, &b.far, t),
        })
        .collect()
}
