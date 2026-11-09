//! Layer resolution (M15-Q7 C): a typed rule is read from the global layer, then the asset's
//! place, then its asset class, then a per-asset override; the last layer that sets the rule
//! wins. An override carries its reason, so wave 2's provenance log can record it.

use crate::bible::{Bible, Field, Rule};

/// The asset a rule is resolved for. Each part is optional.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Target<'a> {
    pub place: Option<&'a str>,
    pub class: Option<&'a str>,
    pub asset: Option<&'a str>,
}

/// Which layer a resolved rule came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layer<'a> {
    Global,
    Place(&'a str),
    Class(&'a str),
    Override { asset: &'a str, reason: &'a str },
}

/// A rule and the layer it came from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Resolved<'a> {
    pub rule: &'a Rule,
    pub layer: Layer<'a>,
}

impl Bible {
    /// The rule for `field` at `target`, or `None` if no layer sets it. A place or class the
    /// bible doesn't define is an error.
    pub fn resolve<'a>(
        &'a self,
        field: Field,
        target: &Target<'_>,
    ) -> Result<Option<Resolved<'a>>, String> {
        let mut found = self.rule(field).map(|rule| Resolved {
            rule,
            layer: Layer::Global,
        });
        if let Some(id) = target.place {
            let place = self
                .place(id)
                .ok_or_else(|| format!("the bible has no place `{id}`"))?;
            if let Some(rule) = place.rules.get(&field) {
                found = Some(Resolved {
                    rule,
                    layer: Layer::Place(&place.id),
                });
            }
        }
        if let Some(id) = target.class {
            let class = self
                .class(id)
                .ok_or_else(|| format!("the bible has no asset class `{id}`"))?;
            if let Some(rule) = class.rules.get(&field) {
                found = Some(Resolved {
                    rule,
                    layer: Layer::Class(&class.id),
                });
            }
        }
        if let Some(asset) = target.asset
            && let Some(o) = self
                .overrides()
                .iter()
                .find(|o| o.asset == asset && o.field == field)
        {
            found = Some(Resolved {
                rule: &o.rule,
                layer: Layer::Override {
                    asset: &o.asset,
                    reason: &o.reason,
                },
            });
        }
        Ok(found)
    }
}
