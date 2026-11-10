//! Tier 1: the game's systems from a dylib the host reloads (`DECISIONS.md`, "ECS tier 1, systems from
//! a dylib, Phase 5 step 3").
//!
//! The game's component and resource types live in a crate the host links and never reloads; only
//! system bodies are in the dylib. The dylib exports its build id and a registration function with
//! [`export_systems!`](crate::export_systems), which adds ordinary typed systems to the host's phases,
//! so they keep their access sets and run in parallel. On a rebuild, [`GameLibrary`] copies the new
//! file to a fresh temp name, opens it, refuses it unless its build id matches the host's, removes the
//! old library's systems from the phases, closes the old library, registers the new systems and
//! rebuilds.

use crate::os::Library;
use engine_ecs::schedule::{IntoSystem, Phase, PhaseError, Phases};
use engine_ecs::world::World;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// The exported symbol giving a library's build id.
pub const BUILD_ID_SYMBOL: &str = "agentic_build_id";
/// The exported symbol registering a library's systems.
pub const REGISTER_SYMBOL: &str = "agentic_register";

/// This build's id: a hash of the world type's `TypeId`, which is equal in two binaries only if they
/// agree on the `TypeId`s the world keys components by (by my understanding of how `TypeId` is derived;
/// not confirmed).
pub fn build_id() -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    std::any::TypeId::of::<World>().hash(&mut hasher);
    hasher.finish()
}

/// What a game library's registration function is given: the host's phases, and a note of each system
/// it adds, so a reload can take them out again.
pub struct Registrar<'a> {
    phases: &'a mut Phases,
    names: Vec<String>,
}

impl Registrar<'_> {
    /// Adds a system to a phase under a name, which a reload removes it by.
    pub fn system<Marker>(&mut self, name: &str, phase: Phase, system: impl IntoSystem<Marker>) {
        self.phases.add(phase, system.named(name));
        self.names.push(name.to_owned());
    }
}

/// Exports a game library's entry points: its build id, and `register`, a `fn(&mut Registrar)` that
/// adds its systems. Put it once in the game's systems crate, built as a `cdylib`.
#[macro_export]
macro_rules! export_systems {
    ($register:path) => {
        #[unsafe(no_mangle)]
        pub extern "C" fn agentic_build_id() -> u64 {
            $crate::dylib::build_id()
        }

        #[unsafe(no_mangle)]
        pub fn agentic_register(registrar: &mut $crate::dylib::Registrar<'_>) {
            $register(registrar)
        }
    };
}

/// Why a game library didn't load.
#[derive(Debug)]
pub enum ReloadError {
    /// The built file couldn't be read or copied.
    Copy {
        path: PathBuf,
        error: std::io::Error,
    },
    /// The OS didn't open the library.
    Open {
        path: PathBuf,
        error: std::io::Error,
    },
    /// The library lacks an entry point `export_systems!` makes.
    NoSymbol { name: &'static str },
    /// The library was built apart from the host; a warm restart picks it up instead.
    BuildMismatch { host: u64, library: u64 },
    /// The phases didn't build with the new systems.
    Build { errors: Vec<PhaseError> },
}

impl std::fmt::Display for ReloadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ReloadError::Copy { path, error } => write!(f, "{}: {error}", path.display()),
            ReloadError::Open { path, error } => {
                write!(f, "{} didn't open: {error}", path.display())
            }
            ReloadError::NoSymbol { name } => {
                write!(
                    f,
                    "the library doesn't export `{name}`; is `export_systems!` in it?"
                )
            }
            ReloadError::BuildMismatch { host, library } => write!(
                f,
                "the library was built apart from the game (build {library:016x}, game {host:016x}); a warm restart picks it up"
            ),
            ReloadError::Build { errors } => write!(
                f,
                "the systems didn't build: {}",
                errors
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join("; ")
            ),
        }
    }
}

impl std::error::Error for ReloadError {}

/// The game's systems library: where it's built, the copy open now, and the systems it added.
#[derive(Debug)]
pub struct GameLibrary {
    source: PathBuf,
    open: Option<(Library, PathBuf)>,
    systems: Vec<String>,
    loaded_at: Option<SystemTime>,
    copies: u32,
}

impl GameLibrary {
    /// The library built at `source`, not yet loaded.
    pub fn new(source: impl Into<PathBuf>) -> GameLibrary {
        GameLibrary {
            source: source.into(),
            open: None,
            systems: Vec::new(),
            loaded_at: None,
            copies: 0,
        }
    }

    /// The systems the loaded library added, by name.
    pub fn systems(&self) -> &[String] {
        &self.systems
    }

    /// Whether the built file is newer than the one loaded, or nothing is loaded yet.
    pub fn changed(&self) -> bool {
        let modified = std::fs::metadata(&self.source)
            .and_then(|m| m.modified())
            .ok();
        modified.is_some() && modified != self.loaded_at
    }

    /// Loads the built library, or reloads it in place of the one loaded: its systems replace the old
    /// ones in `phases`, which are rebuilt. On an error before the swap (`Copy`, `Open`, `NoSymbol`,
    /// `BuildMismatch`) the old library and its systems stay. On a `Build` error the swap has happened:
    /// the new systems are registered and the phases unbuilt, until a fixed library is loaded.
    pub fn load(
        &mut self,
        world: &mut World,
        phases: &mut Phases,
    ) -> Result<&[String], ReloadError> {
        let modified = std::fs::metadata(&self.source)
            .and_then(|m| m.modified())
            .map_err(|error| ReloadError::Copy {
                path: self.source.clone(),
                error,
            })?;
        // A copy under a fresh name, so the next build can overwrite the source while this is open.
        self.copies += 1;
        let extension = self
            .source
            .extension()
            .map_or(String::new(), |e| format!(".{}", e.to_string_lossy()));
        let copy = std::env::temp_dir().join(format!(
            "agenticengine-systems-{}-{}{extension}",
            std::process::id(),
            self.copies
        ));
        std::fs::copy(&self.source, &copy).map_err(|error| ReloadError::Copy {
            path: self.source.clone(),
            error,
        })?;
        let library = Library::open(&copy).map_err(|error| ReloadError::Open {
            path: copy.clone(),
            error,
        })?;
        let build = library.build_id_fn().ok_or(ReloadError::NoSymbol {
            name: BUILD_ID_SYMBOL,
        })?;
        let host = build_id();
        let theirs = build();
        if theirs != host {
            return Err(ReloadError::BuildMismatch {
                host,
                library: theirs,
            });
        }
        let register = library.register_fn().ok_or(ReloadError::NoSymbol {
            name: REGISTER_SYMBOL,
        })?;
        // The old systems leave the schedule before their code does.
        for name in std::mem::take(&mut self.systems) {
            phases.remove(world, &name);
        }
        if let Some((old, old_copy)) = self.open.take() {
            drop(old);
            let _ = std::fs::remove_file(old_copy);
        }
        let mut registrar = Registrar {
            phases: &mut *phases,
            names: Vec::new(),
        };
        register(&mut registrar);
        self.systems = registrar.names;
        self.open = Some((library, copy));
        self.loaded_at = Some(modified);
        phases
            .build(world)
            .map_err(|errors| ReloadError::Build { errors })?;
        Ok(&self.systems)
    }

    /// Where the built library is.
    pub fn source(&self) -> &Path {
        &self.source
    }
}

impl GameLibrary {
    /// Takes the library's systems out of `phases` and closes it, so it can be dropped safely.
    pub fn unload(&mut self, world: &mut World, phases: &mut Phases) {
        for name in std::mem::take(&mut self.systems) {
            phases.remove(world, &name);
        }
        if let Some((library, copy)) = self.open.take() {
            drop(library);
            let _ = std::fs::remove_file(copy);
        }
    }
}

impl Drop for GameLibrary {
    /// Closes the library only if its systems were taken out with [`GameLibrary::unload`]: while the
    /// phases may still hold them, closing it would leave them pointing at unloaded code, so it's kept
    /// open until the process ends.
    fn drop(&mut self) {
        if let Some((library, copy)) = self.open.take() {
            if self.systems.is_empty() {
                drop(library);
                let _ = std::fs::remove_file(copy);
            } else {
                std::mem::forget(library);
            }
        }
    }
}
