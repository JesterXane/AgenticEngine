//! Living Minds' mind inspector on screen (`DECISIONS.md`, "Living Minds mind inspector, step
//! 15"; `docs/spec/minds.md`, "Mind inspector, the overlay").
//!
//! `engine-minds` opens a mind as plain data (`inspect`). This crate draws it:
//!
//! - [`panel::MindPanel`]: the open NPC's view as lines of text, in the game's own UI.
//! - [`heat::Heatmap`]: each region's rectangle tinted by a feeling, in the scene's world pass.
//! - [`MindOverlay`]: the two together, with which NPC is open and whose feelings the heatmap
//!   shows.
//!
//! A dev tool: nothing here changes a mind, and a game that doesn't add it pays nothing for it.

pub mod heat;
pub mod panel;

use engine_ecs::entity::Entity;
use engine_ecs::world::World;
use engine_minds::geography::{Geography, RegionId};
use engine_minds::inspect::{MindView, VillageFeelings, inspect};
use engine_render::scene::Scene;
use engine_ui::Ui;

use crate::heat::{Heatmap, RegionRects};
use crate::panel::{MindPanel, bars};

/// Whose feelings the heatmap shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HeatOf {
    /// The open NPC's own feelings about the regions it knows. With no NPC open, the village's.
    #[default]
    Open,
    /// The village's: each region's mean over every NPC that has a feeling about it. It comes
    /// from `engine_minds::inspect::survey_place_feelings`, which the game schedules.
    Village,
}

/// The inspector on screen: a panel for the open NPC and a heatmap of place feelings.
#[derive(Clone, Debug)]
pub struct MindOverlay {
    panel: MindPanel,
    heatmap: Heatmap,
    open: Option<Entity>,
    heat: HeatOf,
    /// Whether the panel shows the short form of a view.
    brief: bool,
    /// Whether the panel lists a bar for each feeling when the game gives no map to tint.
    bars: bool,
}

impl MindOverlay {
    /// An overlay with no NPC open.
    pub fn new(panel: MindPanel, heatmap: Heatmap) -> MindOverlay {
        MindOverlay {
            panel,
            heatmap,
            open: None,
            heat: HeatOf::default(),
            brief: false,
            bars: true,
        }
    }

    /// Opens an NPC's mind. Which NPC a click or a key picks is the game's to say.
    pub fn open(&mut self, npc: Entity) {
        self.open = Some(npc);
    }

    pub fn close(&mut self) {
        self.open = None;
    }

    /// The NPC whose mind is open.
    pub fn opened(&self) -> Option<Entity> {
        self.open
    }

    pub fn heat(&self) -> HeatOf {
        self.heat
    }

    /// Switches whose feelings the heatmap shows.
    pub fn set_heat(&mut self, heat: HeatOf) {
        self.heat = heat;
    }

    /// Whether the panel shows the short form of a view.
    pub fn is_brief(&self) -> bool {
        self.brief
    }

    /// Has the panel show the short form of a view ([`MindView::brief`]), which fits a screen
    /// for a mind that holds everything it can, or the long form again.
    pub fn set_brief(&mut self, brief: bool) {
        self.brief = brief;
    }

    /// Whether the panel lists a bar for each feeling when the game gives no [`RegionRects`].
    pub fn lists_bars(&self) -> bool {
        self.bars
    }

    /// Has the panel leave out the bars it lists when there is no map to tint, for a game that
    /// shows the feelings some other way (the walkable village's map washes its places), or list
    /// them again. They are listed unless a game says.
    pub fn set_bars(&mut self, bars: bool) {
        self.bars = bars;
    }

    /// The open NPC's view, if one is open and still there.
    fn view(&self, world: &World) -> Option<MindView> {
        self.open.and_then(|npc| inspect(world, npc))
    }

    /// Whether the heatmap is showing the open NPC's own feelings.
    fn showing_open(&self, view: Option<&MindView>) -> bool {
        self.heat == HeatOf::Open && view.is_some()
    }

    /// The feelings the heatmap shows, a region each, with the region's name: the open NPC's, or
    /// the village's mean. A region with none isn't listed.
    pub fn feelings(&self, world: &World) -> Vec<(RegionId, String, f32)> {
        let view = self.view(world);
        if self.showing_open(view.as_ref()) {
            return view
                .into_iter()
                .flat_map(|view| view.places)
                .map(|place| (place.region, place.name, place.feeling))
                .collect();
        }
        let (Some(village), Some(geography)) = (
            world.resource::<VillageFeelings>(),
            world.resource::<Geography>(),
        ) else {
            return Vec::new();
        };
        geography
            .regions()
            .iter()
            .enumerate()
            .filter_map(|(index, region)| {
                let id = RegionId(index as u8);
                village
                    .mean(id)
                    .map(|feeling| (id, region.name.clone(), feeling))
            })
            .collect()
    }

    /// The panel's lines: the open NPC's view, and, when the game has given no [`RegionRects`]
    /// for a map and hasn't left them out ([`set_bars`](MindOverlay::set_bars)), a bar for each
    /// feeling the heatmap would have shown. Nothing with no NPC open
    /// and a map to tint.
    pub fn lines(&self, world: &World) -> Vec<String> {
        let view = self.view(world);
        let mut lines = match (&view, self.brief) {
            (Some(view), true) => view.brief(),
            (Some(view), false) => view.lines(),
            (None, _) => Vec::new(),
        };
        if self.bars && world.resource::<RegionRects>().is_none() {
            let title = match &view {
                Some(view) if self.showing_open(Some(view)) => {
                    format!("feelings of {}", view.name)
                }
                _ => "village feelings".to_owned(),
            };
            let feelings: Vec<(String, f32)> = self
                .feelings(world)
                .into_iter()
                .map(|(_, name, feeling)| (name, feeling))
                .collect();
            lines.extend(bars(&title, &feelings));
        }
        lines
    }

    /// Brings the panel and the heatmap up to the world as it is now. The game calls it before
    /// it steps and syncs its UI. An open NPC that is gone is closed.
    pub fn update(&mut self, world: &World, ui: &mut Ui, scene: &mut Scene) {
        if self.open.is_some_and(|npc| !world.contains(npc)) {
            self.open = None;
        }
        self.panel.show(ui, &self.lines(world));
        match world.resource::<RegionRects>() {
            Some(rects) => {
                let feelings = self.feelings(world);
                self.heatmap.show(scene, rects, |region| {
                    feelings
                        .iter()
                        .find(|(listed, _, _)| *listed == region)
                        .map(|(_, _, feeling)| *feeling)
                });
            }
            None => self.heatmap.clear(scene),
        }
    }
}
