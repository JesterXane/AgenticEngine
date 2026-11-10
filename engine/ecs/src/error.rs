//! What the ECS can refuse, each with a message saying what to do about it.

use std::fmt;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EcsError {
    /// A world's chunk size must be a power of two from 4 KiB to 256 KiB.
    BadChunkSize { chunk_bytes: u32 },
    /// One component needs more than a chunk for a single row.
    ComponentTooLarge {
        name: &'static str,
        size: u64,
        chunk_bytes: u32,
    },
    /// A zero-sized component is a tag with no storage, so its drop could never run.
    ZeroSizedDrop { name: &'static str },
    /// A chunk component with no bytes would hold nothing.
    ZeroSizedChunkComponent { name: &'static str },
    /// Enable bits live in chunks, and a sparse component isn't in one.
    SparseEnableable { name: &'static str },
    /// A world needs at least the thread that calls it.
    NoThreads,
    /// Tick rates are turned into steps, so a step rate has to be more than zero.
    NoStepRate,
    /// A reflected component above version 1 lacks the step from an earlier version.
    MissingMigration {
        name: &'static str,
        from: u32,
        version: u32,
    },
    /// A migration from a version the component never had, or a second step from one version.
    StrayMigration {
        name: &'static str,
        from: u32,
        version: u32,
    },
    /// Two reflected components hash to one stable type id, usually one path fixed twice.
    DuplicateStableId {
        path: String,
        first: &'static str,
        second: &'static str,
    },
}

impl fmt::Display for EcsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            EcsError::MissingMigration {
                name,
                from,
                version,
            } => write!(
                f,
                "`{name}` is at version {version} but has no migration from version {from}; add \
                 `migrate(from = {from}, with = ...)` to its `#[component(...)]`"
            ),
            EcsError::StrayMigration {
                name,
                from,
                version,
            } => write!(
                f,
                "`{name}` is at version {version} and has a stray migration from version {from}: \
                 steps go from 1 up to {version} minus one, one each"
            ),
            EcsError::DuplicateStableId {
                path,
                first,
                second,
            } => write!(
                f,
                "`{second}` has the stable id of `{first}` (path `{path}`); give one of them a \
                 different `#[component(id = \"...\")]`"
            ),
            EcsError::BadChunkSize { chunk_bytes } => write!(
                f,
                "chunk size {chunk_bytes} must be a power of two from 4096 to 262144 bytes"
            ),
            EcsError::ComponentTooLarge {
                name,
                size,
                chunk_bytes,
            } => write!(
                f,
                "component `{name}` is {size} bytes and does not fit a {chunk_bytes}-byte chunk; \
                 split it into hot and cold parts"
            ),
            EcsError::ZeroSizedDrop { name } => write!(
                f,
                "zero-sized component `{name}` needs dropping, but a tag has no storage to drop"
            ),
            EcsError::ZeroSizedChunkComponent { name } => write!(
                f,
                "chunk component `{name}` is zero-sized, so it would hold nothing; use a tag"
            ),
            EcsError::NoThreads => write!(f, "a world needs at least one thread"),
            EcsError::NoStepRate => write!(f, "a world's step rate must be more than zero"),
            EcsError::SparseEnableable { name } => write!(
                f,
                "component `{name}` is both sparse and ENABLEABLE, but enable bits live in chunks;                  add and remove it instead, which is already cheap for a sparse component"
            ),
        }
    }
}

impl std::error::Error for EcsError {}
