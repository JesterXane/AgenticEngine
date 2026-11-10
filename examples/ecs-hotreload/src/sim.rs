//! Change the game while it runs (`DECISIONS.md`, "ECS Phase 5 showcase, Change the game while it
//! runs"): Phase 3's market, its systems loaded from a library. On a fixed timeline the library's v1
//! systems are swapped for v2 while the walkers keep walking (tier 1), the world is saved, dropped and
//! restored as a warm restart restores it (tier 3), and the save is loaded where `Stride` gained a
//! field, which takes its `Default` (tier 2).
//!
//! Tier 1 is desktop-only: on the web, or without the built libraries, the market's own systems run and
//! the panel says so. The warm restart goes through a file natively, as a relaunched process's does,
//! and through bytes in memory on the web.

use ecs_rewind::Market;
use ecs_rewind::sim::{
    Clock, DrawCache, Festival, Goods, Ledger, Pos, Purse, Role, Vel, WalkerId, fresh_world,
};
use engine_ecs::world::World;
use engine_ecs::{Component, Reflect};
use engine_platform::timing::Clock as _;
use std::path::PathBuf;

/// The four stills: a name, and the tick each is taken at.
pub const STAGES: [(&str, u64); 4] = [
    ("1-v1-running", 120),
    ("2-v2-reloaded", 240),
    ("3-warm-restart", 360),
    ("4-field-added", 480),
];
/// The timeline: when v2 replaces v1, when the world restarts, and when the field is added.
pub const RELOAD_TICK: u64 = 180;
pub const RESTART_TICK: u64 = 300;
pub const FIELD_TICK: u64 = 420;
pub const END_TICK: u64 = 540;
/// Which walkers the field panel shows: the first guard, whose saved speed (2.0) differs from the
/// edited type's default (1.2), so the panel shows the speed came from the save.
pub const SHOWN_ROLE: Role = Role::Guard;

/// `Stride` after an edit that added a field: same id, so a save of `Stride` loads as it, and
/// `boost` comes from `Default`.
#[derive(Component, Reflect, Clone, Debug, PartialEq)]
#[component(id = "ecs_rewind::sim::Stride")]
#[reflect(default)]
pub struct StrideNext {
    pub speed: f32,
    pub boost: f32,
}

impl Default for StrideNext {
    fn default() -> StrideNext {
        StrideNext {
            speed: 1.2,
            boost: 1.0,
        }
    }
}

/// Where the built libraries are: v1, v2, and the copy the game watches.
#[derive(Clone, Debug)]
pub struct Libraries {
    pub v1: PathBuf,
    pub v2: PathBuf,
    pub current: PathBuf,
}

impl Libraries {
    /// `target/ecs-hotreload` under the workspace, as `cargo xtask hotreload-libs` writes them.
    pub fn in_target(root: &std::path::Path) -> Libraries {
        let name = |stem: &str| {
            let file = if cfg!(windows) {
                format!("{stem}.dll")
            } else if cfg!(target_os = "macos") {
                format!("{stem}.dylib")
            } else {
                format!("{stem}.so")
            };
            root.join("target/ecs-hotreload").join(file)
        };
        Libraries {
            v1: name("v1"),
            v2: name("v2"),
            current: name("current"),
        }
    }

    fn exist(&self) -> bool {
        self.v1.exists() && self.v2.exists()
    }
}

/// What the tier 1 swap did.
#[derive(Clone, Debug, PartialEq)]
pub struct Reloaded {
    pub variant: &'static str,
    pub systems: Vec<String>,
    pub ms: f64,
}

/// Trades and the merchants' coins, to show what the systems do: under v1 a trade pays a merchant one
/// coin, under v2 two.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Money {
    pub trades: u32,
    pub merchant_coins: u64,
}

/// What the warm restart did.
#[derive(Clone, Debug, PartialEq)]
pub struct Restarted {
    pub bytes: usize,
    pub save_ms: f64,
    pub restore_ms: f64,
    pub hash_before: u64,
    pub hash_after: u64,
    /// Whether the restored world saves to the same bytes as the world before, apart from the header's
    /// change counter, which a load only raises: everything a save holds survived. (`Stride.bumps` isn't
    /// saved, on purpose, so it starts again at zero.)
    pub save_same: bool,
    /// The library's systems going back into the fresh phases, timed apart from the restore.
    pub systems_ms: Option<f64>,
    pub through_file: bool,
}

/// What the side load with the added field showed.
#[derive(Clone, Debug, PartialEq)]
pub struct FieldAdded {
    pub walker: u32,
    pub before: String,
    pub after: String,
}

/// Where a save's header keeps the world's change counter: after `AESV`, the format's version and the
/// step (`engine/ecs/src/save.rs`, the format's item 1).
const CHANGE_TICK_BYTES: std::ops::Range<usize> = 16..24;

/// Whether two saves are the same apart from the change counter.
pub fn same_but_change_tick(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len()
        && a.len() >= CHANGE_TICK_BYTES.end
        && a[..CHANGE_TICK_BYTES.start] == b[..CHANGE_TICK_BYTES.start]
        && a[CHANGE_TICK_BYTES.end..] == b[CHANGE_TICK_BYTES.end..]
}

/// The market with its systems from a library.
pub struct HotScene {
    market: Market,
    #[cfg(not(target_arch = "wasm32"))]
    library: Option<(engine_reload::dylib::GameLibrary, Libraries)>,
    variant: &'static str,
    tick: u64,
    log: Vec<String>,
    reloaded: Option<Reloaded>,
    /// The money at the start and at the swap, to measure each variant over its own stretch.
    money_at_start: Money,
    money_at_swap: Option<Money>,
    restarted: Option<Restarted>,
    field: Option<FieldAdded>,
    clock: engine_host::HostClock,
}

impl std::fmt::Debug for HotScene {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HotScene")
            .field("tick", &self.tick)
            .finish()
    }
}

fn ms(clock: &engine_host::HostClock, from: u64) -> f64 {
    clock.now_ns().saturating_sub(from) as f64 / 1e6
}

impl HotScene {
    /// The scene, its systems from the built libraries if `libraries` names ones that exist.
    pub fn new(libraries: Option<Libraries>) -> HotScene {
        let mut market = Market::new();
        market.take_control();
        market.spawn_goods();
        market.refresh_view();
        let mut scene = HotScene {
            market,
            #[cfg(not(target_arch = "wasm32"))]
            library: None,
            variant: "built in",
            tick: 0,
            log: Vec::new(),
            reloaded: None,
            money_at_start: Money::default(),
            money_at_swap: None,
            restarted: None,
            field: None,
            clock: engine_host::HostClock::new(),
        };
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(libraries) = libraries.filter(Libraries::exist) {
            scene.use_library(libraries);
        } else {
            scene
                .log
                .push("t0 no built libraries: the market's own systems run (tier 1 needs `cargo xtask hotreload-libs`)".to_owned());
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = libraries;
            scene
                .log
                .push("t0 the market's own systems run (tier 1 is desktop-only)".to_owned());
        }
        scene.money_at_start = scene.money();
        scene
    }

    /// Loads v1 in place of the market's own systems.
    #[cfg(not(target_arch = "wasm32"))]
    fn use_library(&mut self, libraries: Libraries) {
        if let Err(error) = std::fs::copy(&libraries.v1, &libraries.current) {
            self.log.push(format!("v1 couldn't be copied: {error}"));
            return;
        }
        let mut library = engine_reload::dylib::GameLibrary::new(&libraries.current);
        let (world, phases) = self.market.world_and_phases_mut();
        // The library's systems take the names the market's own have, so those come out first.
        phases.remove(world, "wander");
        phases.remove(world, "trade");
        match library.load(world, phases) {
            Ok(systems) => {
                self.log
                    .push(format!("t0 v1 loaded: {}", systems.join(", ")));
                self.variant = "v1";
                self.library = Some((library, libraries));
            }
            Err(error) => {
                eprintln!("ecs-hotreload: v1 didn't load: {error}");
                self.log.push(format!("v1 didn't load: {error}"));
            }
        }
    }

    pub fn tick(&self) -> u64 {
        self.tick
    }

    pub fn market(&self) -> &Market {
        &self.market
    }

    pub fn variant(&self) -> &'static str {
        self.variant
    }

    pub fn log(&self) -> &[String] {
        &self.log
    }

    pub fn reloaded(&self) -> Option<&Reloaded> {
        self.reloaded.as_ref()
    }

    /// The trades so far and the coins the merchants hold now.
    pub fn money(&self) -> Money {
        let trades = self
            .market
            .world()
            .resource::<Ledger>()
            .map_or(0, |l| l.trades);
        let merchant_coins = self
            .market
            .walkers()
            .iter()
            .filter(|w| w.role == Role::Merchant)
            .map(|w| u64::from(w.coins))
            .sum();
        Money {
            trades,
            merchant_coins,
        }
    }

    /// The money at the start and at the swap, if it happened.
    pub fn money_marks(&self) -> (Money, Option<Money>) {
        (self.money_at_start, self.money_at_swap)
    }

    /// Whether tier 1 can run here: a library is loaded (never on the web).
    pub fn has_library(&self) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        return self.library.is_some();
        #[cfg(target_arch = "wasm32")]
        false
    }

    pub fn restarted(&self) -> Option<&Restarted> {
        self.restarted.as_ref()
    }

    pub fn field(&self) -> Option<&FieldAdded> {
        self.field.as_ref()
    }

    /// The scene's hash: the market's, which reads walkers by id.
    pub fn hash(&self) -> u64 {
        self.market.hash()
    }

    /// Whether the window may reload now: a library is loaded and its file was rebuilt.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn rebuilt(&self) -> bool {
        self.library.as_ref().is_some_and(|(l, _)| l.changed())
    }

    /// Reloads the library from its file, as a rebuild in the window does.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn reload(&mut self) {
        let began = self.clock.now_ns();
        let Some((library, _)) = &mut self.library else {
            return;
        };
        let (world, phases) = self.market.world_and_phases_mut();
        match library.load(world, phases) {
            Ok(systems) => {
                let systems = systems.to_vec();
                let taken = ms(&self.clock, began);
                self.log.push(format!(
                    "t{} reloaded in {taken:.1} ms: {}",
                    self.tick,
                    systems.join(", ")
                ));
                self.reloaded = Some(Reloaded {
                    variant: self.variant,
                    systems,
                    ms: taken,
                });
            }
            Err(error) => {
                eprintln!("ecs-hotreload: t{} reload refused: {error}", self.tick);
                self.log
                    .push(format!("t{} reload refused: {error}", self.tick));
            }
        }
    }

    /// After a relaunch: the save the old process left, restored in place of the fresh market.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn restore_from(&mut self, file: &std::path::Path) {
        let mut fresh = fresh_world();
        match engine_reload::warm::restore(&mut fresh, file) {
            Ok(()) => {
                self.market.restart_into(fresh);
                if let Some((library, _)) = &mut self.library {
                    let (world, phases) = self.market.world_and_phases_mut();
                    let _ = library.load(world, phases);
                }
                self.log
                    .push("restored the world the last run saved".to_owned());
            }
            Err(error) => self.log.push(format!("the restore failed: {error}")),
        }
    }

    /// The window's R: saves the world, starts the newly built game with it, and exits.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn relaunch(&mut self) {
        let file = match engine_reload::warm::prepare(self.market.world()) {
            Ok(file) => file,
            Err(error) => {
                self.log.push(format!("the save failed: {error}"));
                return;
            }
        };
        let args: Vec<String> = {
            let mut kept = Vec::new();
            let mut skip = false;
            for a in std::env::args().skip(1) {
                if skip {
                    skip = false;
                } else if a == engine_reload::warm::RESTORE_FLAG {
                    skip = true;
                } else {
                    kept.push(a);
                }
            }
            kept
        };
        let launched = std::env::current_exe()
            .map_err(|error| engine_reload::warm::RestoreError::Launch { error })
            .and_then(|exe| engine_reload::warm::relaunch(&exe, &args, &file));
        match launched {
            Ok(_) => std::process::exit(0),
            Err(error) => self.log.push(format!("the relaunch failed: {error}")),
        }
    }

    /// The timeline's tier 1 step: v2 over the watched file, then a reload.
    fn swap_to_v2(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let Some((_, libraries)) = &self.library else {
                self.log
                    .push(format!("t{} tier 1 skipped: no library loaded", self.tick));
                return;
            };
            if let Err(error) = std::fs::copy(&libraries.v2, &libraries.current) {
                self.log.push(format!("v2 couldn't be copied: {error}"));
                return;
            }
            self.money_at_swap = Some(self.money());
            self.variant = "v2";
            self.reload();
        }
        #[cfg(target_arch = "wasm32")]
        self.log
            .push(format!("t{} no swap: tier 1 is desktop-only", self.tick));
    }

    /// The timeline's tier 3 step: the world saved, dropped and restored into a fresh one.
    fn warm_restart(&mut self) {
        let hash_before = self.hash();
        let save_before = self.market.world().save().ok();
        let began = self.clock.now_ns();
        #[cfg(not(target_arch = "wasm32"))]
        let (bytes, saved_at, restored) = {
            let file = match engine_reload::warm::prepare(self.market.world()) {
                Ok(file) => file,
                Err(error) => {
                    self.log
                        .push(format!("t{} the save failed: {error}", self.tick));
                    return;
                }
            };
            let bytes = std::fs::metadata(&file).map_or(0, |m| m.len() as usize);
            let saved_at = self.clock.now_ns();
            let mut fresh = fresh_world();
            let restored = engine_reload::warm::restore(&mut fresh, &file)
                .map(|()| fresh)
                .map_err(|e| e.to_string());
            (bytes, saved_at, restored)
        };
        #[cfg(target_arch = "wasm32")]
        let (bytes, saved_at, restored) = {
            let save = self.market.world().save().expect("the market saves");
            let saved_at = self.clock.now_ns();
            let mut fresh = fresh_world();
            let restored = fresh.load(&save).map(|()| fresh).map_err(|e| e.to_string());
            (save.len(), saved_at, restored)
        };
        let fresh = match restored {
            Ok(fresh) => fresh,
            Err(error) => {
                self.log
                    .push(format!("t{} the restore failed: {error}", self.tick));
                return;
            }
        };
        self.market.restart_into(fresh);
        let restore_ms = ms(&self.clock, saved_at);
        let save_same = match (&save_before, self.market.world().save().ok()) {
            (Some(before), Some(after)) => same_but_change_tick(before, &after),
            _ => false,
        };
        // The restarted world's phases are fresh, so the library's systems go back in.
        #[allow(unused_mut)]
        let mut systems_ms = None;
        #[cfg(not(target_arch = "wasm32"))]
        if let Some((library, _)) = &mut self.library {
            let began = self.clock.now_ns();
            let (world, phases) = self.market.world_and_phases_mut();
            match library.load(world, phases) {
                Ok(_) => systems_ms = Some(ms(&self.clock, began)),
                Err(error) => self
                    .log
                    .push(format!("t{} the library didn't reload: {error}", self.tick)),
            }
        }
        let save_ms = (saved_at.saturating_sub(began)) as f64 / 1e6;
        self.restarted = Some(Restarted {
            bytes,
            save_ms,
            restore_ms,
            hash_before,
            hash_after: self.hash(),
            save_same,
            systems_ms,
            through_file: cfg!(not(target_arch = "wasm32")),
        });
        self.log.push(format!(
            "t{} warm restart: {bytes} bytes saved in {save_ms:.1} ms, restored in {restore_ms:.1} ms",
            self.tick
        ));
    }

    /// The timeline's tier 2 step: the save loaded where `Stride` gained `boost`.
    fn add_field(&mut self) {
        let save = self.market.world().save().expect("the market saves");
        let mut side = World::new();
        side.register::<WalkerId>().unwrap();
        side.register::<Pos>().unwrap();
        side.register::<Vel>().unwrap();
        side.register::<StrideNext>().unwrap();
        side.register::<Purse>().unwrap();
        side.register::<Role>().unwrap();
        side.register::<Goods>().unwrap();
        side.register::<DrawCache>().unwrap();
        side.register_reflected_resource::<Clock>();
        side.register_reflected_resource::<Festival>();
        side.register_reflected_resource::<Ledger>();
        if let Err(error) = side.load(&save) {
            self.log
                .push(format!("t{} the field didn't load: {error}", self.tick));
            return;
        }
        let Some(walker) = self
            .market
            .walkers()
            .iter()
            .filter(|w| w.role == SHOWN_ROLE)
            .map(|w| w.id)
            .min()
        else {
            return;
        };
        // Walkers are spawned first and loads keep storage order, so walker n is `nv0` in every world.
        let stride_of = |world: &World, component: &str| {
            let entity = world.parse_entity(&format!("{walker}v0"))?;
            world.rows_json(&[entity], &[component.to_owned()]).ok()
        };
        let before = stride_of(self.market.world(), "Stride").unwrap_or_default();
        let after = stride_of(&side, "StrideNext").unwrap_or_default();
        self.log.push(format!(
            "t{} Stride gained `boost`: the save loads, `boost` from Default",
            self.tick
        ));
        self.field = Some(FieldAdded {
            walker,
            before,
            after,
        });
    }

    /// One tick: the timeline's step if it's due, then a step of the market.
    pub fn advance(&mut self) {
        match self.tick {
            RELOAD_TICK => self.swap_to_v2(),
            RESTART_TICK => self.warm_restart(),
            FIELD_TICK => self.add_field(),
            _ => {}
        }
        self.market.advance();
        self.tick += 1;
    }
}
