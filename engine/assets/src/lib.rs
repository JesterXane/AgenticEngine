//! Assets by name (track P step 1; `DECISIONS.md`, 2026-11-18, "Track P, the asset registry by
//! name" and "Track P step 1, the name rules and lookups").
//!
//! - A [`Name`] is `kind/name`: at least two segments joined by `/`, the first a kind folder (any
//!   word: `prop`, `creature`, `ui`...), each of `a`-`z`, `0`-`9` and `-`, non-empty, with no
//!   leading, trailing or doubled `-`.
//! - A [`Registry`] holds one kind of asset ([`Texture`], [`Shape`], [`Sound`], [`Data`]) by name,
//!   each with a [`Handle`] of that kind, so one kind's handle can't stand for another's. Ids
//!   follow sorted name order, so the same names give the same ids however they were added.
//! - A duplicate is an error naming both origins (a manifest's lines, a file); a bad name is an
//!   error naming the rule it breaks; a missing name's error lists up to three near names.
//!
//! Handles are looked up once at load; play uses the handle's id.

use std::collections::BTreeMap;
use std::fmt;
use std::marker::PhantomData;

/// Why a name isn't one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NameError {
    pub name: String,
    pub rule: &'static str,
}

impl fmt::Display for NameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "`{}` isn't an asset name: {}", self.name, self.rule)
    }
}

impl std::error::Error for NameError {}

/// An asset's name, `kind/name`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Name(String);

impl Name {
    /// `text` as a name, or the rule it breaks.
    pub fn new(text: &str) -> Result<Name, NameError> {
        let bad = |rule| {
            Err(NameError {
                name: text.to_string(),
                rule,
            })
        };
        let segments: Vec<&str> = text.split('/').collect();
        if segments.len() < 2 {
            return bad("it needs at least two segments, a kind folder and a name, joined by '/'");
        }
        for s in &segments {
            if s.is_empty() {
                return bad("a segment is empty");
            }
            if !s
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
            {
                return bad("segments hold only a-z, 0-9 and '-'");
            }
            if s.starts_with('-') || s.ends_with('-') || s.contains("--") {
                return bad("a segment can't start or end with '-', or hold '--'");
            }
        }
        Ok(Name(text.to_string()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Its kind folder, the first segment.
    pub fn kind(&self) -> &str {
        self.0.split('/').next().unwrap_or("")
    }
}

impl fmt::Display for Name {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// A kind of asset.
pub trait Kind {
    /// Its name in errors.
    const LABEL: &'static str;
}

/// An atlas image.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Texture {}
/// A vector shape.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Shape {}
/// A decoded sound.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Sound {}
/// A data file (TOML: a tuning, a combat file, a room).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Data {}

impl Kind for Texture {
    const LABEL: &'static str = "texture";
}
impl Kind for Shape {
    const LABEL: &'static str = "shape";
}
impl Kind for Sound {
    const LABEL: &'static str = "sound";
}
impl Kind for Data {
    const LABEL: &'static str = "data file";
}

/// One asset of kind `K`: its id in its registry.
#[derive(Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Handle<K> {
    id: u32,
    kind: PhantomData<fn() -> K>,
}

impl<K> Clone for Handle<K> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<K> Copy for Handle<K> {}

impl<K> Handle<K> {
    /// Its id: its place in its registry's sorted names.
    pub fn id(self) -> u32 {
        self.id
    }
}

/// A problem building a registry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RegistryError {
    BadName {
        error: NameError,
        origin: String,
    },
    Duplicate {
        name: String,
        first: String,
        again: String,
    },
}

impl fmt::Display for RegistryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RegistryError::BadName { error, origin } => write!(f, "{origin}: {error}"),
            RegistryError::Duplicate { name, first, again } => {
                write!(f, "`{name}` is named twice: {first} and {again}")
            }
        }
    }
}

impl std::error::Error for RegistryError {}

/// A name not in a registry, and up to three near names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Missing {
    pub name: String,
    pub kind: &'static str,
    pub near: Vec<String>,
}

impl fmt::Display for Missing {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "no {} named `{}`", self.kind, self.name)?;
        if !self.near.is_empty() {
            write!(f, "; near: {}", self.near.join(", "))?;
        }
        Ok(())
    }
}

impl std::error::Error for Missing {}

/// Adds names one at a time, rejecting a bad or duplicate one as it comes, then gives the
/// registry.
#[derive(Clone, Debug)]
pub struct RegistryBuilder<K> {
    names: BTreeMap<Name, String>,
    kind: PhantomData<fn() -> K>,
}

impl<K: Kind> Default for RegistryBuilder<K> {
    fn default() -> Self {
        RegistryBuilder::new()
    }
}

impl<K: Kind> RegistryBuilder<K> {
    pub fn new() -> Self {
        RegistryBuilder {
            names: BTreeMap::new(),
            kind: PhantomData,
        }
    }

    /// Adds `name`, from `origin` (where it was named: a manifest's line, a file).
    pub fn add(&mut self, name: &str, origin: &str) -> Result<(), RegistryError> {
        let parsed = Name::new(name).map_err(|error| RegistryError::BadName {
            error,
            origin: origin.to_string(),
        })?;
        if let Some(first) = self.names.get(&parsed) {
            return Err(RegistryError::Duplicate {
                name: name.to_string(),
                first: first.clone(),
                again: origin.to_string(),
            });
        }
        self.names.insert(parsed, origin.to_string());
        Ok(())
    }

    /// The registry: ids from 0 in sorted name order.
    pub fn finish(self) -> Registry<K> {
        self.finish_at(0)
    }

    /// The registry: ids from `base` in sorted name order (track P step 3), clear of ids a game
    /// still numbers by hand. Panics if they would pass `u32::MAX`.
    pub fn finish_at(self, base: u32) -> Registry<K> {
        let names: Vec<Name> = self.names.into_keys().collect();
        assert!(
            u32::try_from(names.len()).is_ok_and(|n| base.checked_add(n).is_some()),
            "{} {} names from {base} pass u32::MAX",
            names.len(),
            K::LABEL
        );
        Registry {
            names,
            base,
            kind: PhantomData,
        }
    }
}

/// One kind's assets by name.
#[derive(Clone, Debug)]
pub struct Registry<K> {
    /// Sorted: a name's place, plus the base, is its id.
    names: Vec<Name>,
    base: u32,
    kind: PhantomData<fn() -> K>,
}

/// The edits from `a` to `b` (Levenshtein), for near names.
fn distance(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.iter().enumerate() {
        let mut prev = row[0];
        row[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let here = row[j + 1];
            row[j + 1] = (prev + usize::from(ca != cb)).min(row[j] + 1).min(here + 1);
            prev = here;
        }
    }
    row[b.len()]
}

impl<K: Kind> Registry<K> {
    /// A registry of `names`, each with its origin; every problem listed if any.
    pub fn build<'a>(
        names: impl IntoIterator<Item = (&'a str, &'a str)>,
    ) -> Result<Registry<K>, Vec<RegistryError>> {
        let mut builder = RegistryBuilder::new();
        let errors: Vec<RegistryError> = names
            .into_iter()
            .filter_map(|(name, origin)| builder.add(name, origin).err())
            .collect();
        if errors.is_empty() {
            Ok(builder.finish())
        } else {
            Err(errors)
        }
    }

    /// The handle named `name`, or the near names.
    pub fn get(&self, name: &str) -> Result<Handle<K>, Missing> {
        if let Ok(i) = self.names.binary_search_by(|n| n.as_str().cmp(name)) {
            return Ok(Handle {
                id: self.base + i as u32,
                kind: PhantomData,
            });
        }
        let kind = name.split('/').next().unwrap_or("");
        let reach = (name.chars().count() / 2).max(2);
        let mut near: Vec<(bool, usize, &str)> = self
            .names
            .iter()
            .map(|n| (n.kind() != kind, distance(name, n.as_str()), n.as_str()))
            .filter(|(_, d, _)| *d <= reach)
            .collect();
        near.sort();
        Err(Missing {
            name: name.to_string(),
            kind: K::LABEL,
            near: near
                .into_iter()
                .take(3)
                .map(|(_, _, n)| n.to_string())
                .collect(),
        })
    }

    /// The name of `handle`.
    pub fn name(&self, handle: Handle<K>) -> &Name {
        &self.names[(handle.id - self.base) as usize]
    }

    /// The first id.
    pub fn base(&self) -> u32 {
        self.base
    }

    pub fn len(&self) -> usize {
        self.names.len()
    }

    pub fn is_empty(&self) -> bool {
        self.names.is_empty()
    }

    /// Every asset, in id order.
    pub fn iter(&self) -> impl Iterator<Item = (Handle<K>, &Name)> {
        self.names.iter().enumerate().map(|(i, n)| {
            (
                Handle {
                    id: self.base + i as u32,
                    kind: PhantomData,
                },
                n,
            )
        })
    }
}

/// Data files (TOML: a tuning, a combat file, a room) by name (track P step 3).
#[derive(Clone, Debug)]
pub struct DataFiles {
    registry: Registry<Data>,
    texts: Vec<String>,
}

/// Collects data files by name, rejecting a duplicate as it is added.
#[derive(Clone, Debug, Default)]
pub struct DataFilesBuilder {
    names: RegistryBuilder<Data>,
    texts: BTreeMap<String, String>,
}

impl DataFilesBuilder {
    /// Adds the file `name`, read from `origin`, holding `text`.
    pub fn add(&mut self, name: &str, origin: &str, text: &str) -> Result<(), RegistryError> {
        self.names.add(name, origin)?;
        self.texts.insert(name.to_string(), text.to_string());
        Ok(())
    }

    pub fn finish(self) -> DataFiles {
        let registry = self.names.finish();
        let mut texts = self.texts;
        let texts = registry
            .iter()
            .map(|(_, n)| texts.remove(n.as_str()).expect("added with its name"))
            .collect();
        DataFiles { registry, texts }
    }
}

impl DataFiles {
    pub fn builder() -> DataFilesBuilder {
        DataFilesBuilder::default()
    }

    /// The text of the file named `name`, or the near names.
    pub fn get(&self, name: &str) -> Result<&str, Missing> {
        self.registry.get(name).map(|h| self.text(h))
    }

    /// The text of `handle`'s file.
    pub fn text(&self, handle: Handle<Data>) -> &str {
        &self.texts[handle.id() as usize]
    }

    pub fn registry(&self) -> &Registry<Data> {
        &self.registry
    }
}
