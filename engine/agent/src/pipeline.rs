//! The asset pipeline's settings for one game (M15 wave 2): today, the GPU-time budget of each
//! asset class.
//!
//! Decided in `DECISIONS.md`, 2026-11-10, "Track G, M15 recipes": how many variants a recipe
//! gets is set by a GPU-time budget per asset class, which a recipe may override with its own
//! `gpu_seconds`. The file's name (`pipeline.toml`, in the game's art folder) and its layout are
//! the builder's details: `format = 1`, then a `[gpu_seconds]` table of class ids.

use crate::Error;
use crate::bible::Bible;
use crate::doc::{self, Table};
use crate::load::{Fields, check_id, integer, table};
use crate::recipe::{Recipe, positive};
use std::collections::BTreeMap;

/// The settings format this engine reads.
pub const FORMAT_VERSION: u32 = 1;

/// A game's pipeline settings, read with [`Pipeline::parse`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Pipeline {
    gpu_seconds: BTreeMap<String, u32>,
}

impl Pipeline {
    /// Reads pipeline settings. Errors name their line.
    pub fn parse(text: &str) -> Result<Pipeline, Error> {
        Pipeline::from_doc(&doc::parse(text)?)
    }

    /// Reads pipeline settings from an already parsed document.
    pub fn from_doc(doc: &Table) -> Result<Pipeline, Error> {
        let mut f = Fields::new(doc, "the top level".into(), 1);
        let Some(format) = f.take("format") else {
            return Err(Error::at(
                1,
                format!("pipeline settings start with `format = {FORMAT_VERSION}`"),
            ));
        };
        let n = integer(format, "format")?;
        if n != i64::from(FORMAT_VERSION) {
            return Err(Error::at(
                format.line,
                format!("format {n} isn't one this engine reads; it reads format {FORMAT_VERSION}"),
            ));
        }
        let mut gpu_seconds = BTreeMap::new();
        if let Some(e) = f.take("gpu_seconds") {
            for (class, entry) in table(e, "gpu_seconds")?.iter() {
                check_id(class, entry.line, "the class")?;
                gpu_seconds.insert(class.to_string(), positive(entry, class)?);
            }
        }
        f.finish()?;
        Ok(Pipeline { gpu_seconds })
    }

    /// An asset class's GPU-time budget in seconds, if the settings give it one.
    pub fn class_gpu_seconds(&self, class: &str) -> Option<u32> {
        self.gpu_seconds.get(class).copied()
    }

    /// A recipe's GPU-time budget in seconds: its own `gpu_seconds`, or else its class's. A
    /// recipe with neither can't be run, and the error says where to give it one.
    pub fn gpu_seconds(&self, recipe: &Recipe) -> Result<u32, String> {
        recipe
            .gpu_seconds
            .or_else(|| self.class_gpu_seconds(&recipe.class))
            .ok_or_else(|| {
                format!(
                    "the recipe `{}` has no GPU-time budget: give its class `{}` one under `[gpu_seconds]` in the pipeline settings, or the recipe its own `gpu_seconds`",
                    recipe.id, recipe.class
                )
            })
    }

    /// The classes given a budget that `bible` doesn't define, in id order.
    pub fn unknown_classes(&self, bible: &Bible) -> Vec<&str> {
        self.gpu_seconds
            .keys()
            .map(String::as_str)
            .filter(|class| bible.class(class).is_none())
            .collect()
    }
}
