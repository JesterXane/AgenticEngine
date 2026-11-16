//! The map editor's logic (the walkable village, map build 2; `DECISIONS.md`, 2026-11-15, "the
//! map editor's first version and home": the full tool, a native program in the repository).
//!
//! This library is everything the editor does to a map and to its own view of it, with no
//! window: [`Editor`] paints ground with a brush, fills, marks named places, puts things down,
//! copies and pastes a region, undoes and redoes by strokes, hides layers and saves; and
//! [`ViewPort`] is the arithmetic of scrolling, zooming and the minimap. The window program
//! draws what these hold and turns the mouse and keys into their calls.

use engine_map::{Door, Map, Thing};

pub mod app;
pub mod plan;

/// The most strokes kept to undo.
pub const MOST_UNDO: usize = 100;

/// The letters named places are given in a map's file, in the order they are handed out.
const LETTERS: &str = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";

/// A part of what the editor draws that can be hidden.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layer {
    /// The ground.
    Ground,
    /// The tint over the cells of each named place.
    Areas,
    /// The things standing on the map.
    Things,
    /// The lines between cells.
    Grid,
}

/// A rectangle of cells.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Region {
    pub x: u32,
    pub y: u32,
    pub cols: u32,
    pub rows: u32,
}

/// A copied region: its ground, its named places by name, and the things wholly inside it,
/// placed from the region's corner.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Clip {
    cols: u32,
    rows: u32,
    ground: Vec<u8>,
    areas: Vec<Option<String>>,
    things: Vec<Thing>,
}

/// A map being edited.
#[derive(Clone, Debug)]
pub struct Editor {
    map: Map,
    /// The map as it was opened or last saved.
    saved: Map,
    undo: Vec<Map>,
    redo: Vec<Map>,
    /// Whether the stroke in hand has changed the map yet, and so been given its undo.
    touched: bool,
    brush: u32,
    /// Goes up whenever the map changes, by a stroke, an undo or a redo: what draws the map
    /// reads it to know when to look again.
    revision: u64,
    clip: Option<Clip>,
    hidden: Vec<Layer>,
}

impl Editor {
    /// An editor on `map`, with a brush of one cell, every layer showing and nothing to undo.
    pub fn new(map: Map) -> Editor {
        Editor {
            saved: map.clone(),
            map,
            undo: Vec::new(),
            redo: Vec::new(),
            touched: false,
            brush: 1,
            revision: 0,
            clip: None,
            hidden: Vec::new(),
        }
    }

    /// The map as it now is.
    pub fn map(&self) -> &Map {
        &self.map
    }

    /// A number that goes up whenever the map changes: by a change in a stroke, an undo or a
    /// redo.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Whether the map differs from how it was opened or last saved.
    pub fn changed(&self) -> bool {
        self.map != self.saved
    }

    /// The map as its file's text, and from now the map counts as unchanged.
    pub fn save(&mut self) -> String {
        self.saved = self.map.clone();
        self.map.to_text()
    }

    // --- strokes ---

    /// Begins a stroke: everything changed until the next `begin` is undone as one.
    pub fn begin(&mut self) {
        self.touched = false;
    }

    /// Called just before the map is changed: gives the stroke in hand its undo, once.
    fn touch(&mut self) {
        self.revision += 1;
        if !self.touched {
            self.touched = true;
            self.undo.push(self.map.clone());
            if self.undo.len() > MOST_UNDO {
                self.undo.remove(0);
            }
            self.redo.clear();
        }
    }

    /// Whether there is a stroke to undo.
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    /// Undoes the last stroke. False if there is none.
    pub fn undo(&mut self) -> bool {
        let Some(before) = self.undo.pop() else {
            return false;
        };
        self.redo.push(std::mem::replace(&mut self.map, before));
        self.revision += 1;
        self.touched = false;
        true
    }

    /// Does again the stroke last undone. False if there is none.
    pub fn redo(&mut self) -> bool {
        let Some(after) = self.redo.pop() else {
            return false;
        };
        self.undo.push(std::mem::replace(&mut self.map, after));
        self.revision += 1;
        self.touched = false;
        true
    }

    // --- the brush ---

    /// How many cells across the brush is.
    pub fn brush(&self) -> u32 {
        self.brush
    }

    /// Sets the brush's size, from 1 to 9 cells across. False, and unchanged, otherwise.
    pub fn set_brush(&mut self, cells: u32) -> bool {
        if (1..=9).contains(&cells) {
            self.brush = cells;
            true
        } else {
            false
        }
    }

    /// The cells on the map under a brush on cell `x`, `y`: a square round it, and for an even
    /// brush the extra row and column to the south and east.
    fn under_brush(&self, x: u32, y: u32) -> Vec<(u32, u32)> {
        let back = i64::from((self.brush - 1) / 2);
        let (first_x, first_y) = (i64::from(x) - back, i64::from(y) - back);
        let mut cells = Vec::new();
        for cy in first_y..first_y + i64::from(self.brush) {
            for cx in first_x..first_x + i64::from(self.brush) {
                if cx >= 0
                    && cy >= 0
                    && cx < i64::from(self.map.cols())
                    && cy < i64::from(self.map.rows())
                {
                    cells.push((cx as u32, cy as u32));
                }
            }
        }
        cells
    }

    /// Paints `ground` under the brush on a cell.
    pub fn paint(&mut self, x: u32, y: u32, ground: u8) {
        if usize::from(ground) >= self.map.grounds().len() {
            return;
        }
        for (cx, cy) in self.under_brush(x, y) {
            if self.map.ground_at(cx, cy) != Some(ground) {
                self.touch();
                self.map.set_ground(cx, cy, ground);
            }
        }
    }

    /// Changes to `ground` the cell and every cell of the same ground joined to it by a side.
    pub fn fill(&mut self, x: u32, y: u32, ground: u8) {
        let Some(from) = self.map.ground_at(x, y) else {
            return;
        };
        if from == ground || usize::from(ground) >= self.map.grounds().len() {
            return;
        }
        self.touch();
        let mut waiting = vec![(x, y)];
        while let Some((cx, cy)) = waiting.pop() {
            if self.map.ground_at(cx, cy) != Some(from) {
                continue;
            }
            self.map.set_ground(cx, cy, ground);
            if cx > 0 {
                waiting.push((cx - 1, cy));
            }
            if cy > 0 {
                waiting.push((cx, cy - 1));
            }
            waiting.push((cx + 1, cy));
            waiting.push((cx, cy + 1));
        }
    }

    // --- named places ---

    /// Adds a named place, giving it the first letter free for the map's file. Refused if the
    /// name is taken or empty, or the letters have run out.
    pub fn add_area(&mut self, name: &str) -> Result<u8, String> {
        let letter = LETTERS
            .chars()
            .find(|letter| self.map.areas().iter().all(|area| area.letter != *letter))
            .ok_or("the map has a place for every letter")?;
        // Tried on a copy first, so a refusal leaves no stroke behind.
        self.map.clone().add_area(name, letter)?;
        self.touch();
        self.map.add_area(name, letter)
    }

    /// Marks the cells under the brush as belonging to a named place, or to none.
    pub fn mark(&mut self, x: u32, y: u32, area: Option<u8>) {
        if area.is_some_and(|area| usize::from(area) >= self.map.areas().len()) {
            return;
        }
        for (cx, cy) in self.under_brush(x, y) {
            if self.map.area_at(cx, cy) != area {
                self.touch();
                self.map.set_area(cx, cy, area);
            }
        }
    }

    // --- things ---

    /// The first name of the form `kind_n` that no thing on the map has.
    fn fresh_name(&self, kind: &str) -> String {
        (1u32..)
            .map(|number| format!("{kind}_{number}"))
            .find(|name| self.map.thing_named(name).is_none())
            .expect("a number is free")
    }

    /// Puts a thing of `kind` down with its top-left corner at `at`, and gives the name it was
    /// given: its kind and the first number free. Refused where it wouldn't fit.
    pub fn place(
        &mut self,
        kind: &str,
        at: (u32, u32),
        size: (u32, u32),
        solid: bool,
    ) -> Result<String, String> {
        let thing = Thing {
            name: self.fresh_name(kind),
            kind: kind.to_owned(),
            at,
            size,
            solid,
            inside: None,
            inside_map: None,
        };
        self.map.clone().add_thing(thing.clone())?;
        self.touch();
        let name = thing.name.clone();
        self.map.add_thing(thing)?;
        Ok(name)
    }

    /// Puts a thing down under a name of its own (a game's name for it). Refused where it
    /// wouldn't fit or the name is taken.
    pub fn place_named(
        &mut self,
        name: &str,
        kind: &str,
        at: (u32, u32),
        size: (u32, u32),
        solid: bool,
    ) -> Result<(), String> {
        let thing = Thing {
            name: name.to_owned(),
            kind: kind.to_owned(),
            at,
            size,
            solid,
            inside: None,
            inside_map: None,
        };
        self.map.clone().add_thing(thing.clone())?;
        self.touch();
        self.map.add_thing(thing).map(|_| ())
    }

    /// Puts a building with an inside down (map build 5; `DECISIONS.md`, Nov 15, "map build 5,
    /// insides"): solid, its footprint floor, walled along its outline but for `door`. It is
    /// named by its kind, as [`Editor::place`] names things, unless it is given a name. Refused
    /// where it wouldn't fit, the name is taken, or the door is further along than its side is
    /// long. With `inside_map`, its inside is that map instead, and it stays solid here.
    pub fn place_building(
        &mut self,
        name: Option<&str>,
        kind: &str,
        at: (u32, u32),
        size: (u32, u32),
        door: Door,
        inside_map: Option<&str>,
    ) -> Result<String, String> {
        if let Some(problem) = door.off_side(size) {
            return Err(format!("its door {problem}"));
        }
        let thing = Thing {
            name: name.map_or_else(|| self.fresh_name(kind), str::to_owned),
            kind: kind.to_owned(),
            at,
            size,
            solid: true,
            inside: Some(door),
            inside_map: inside_map.map(str::to_owned),
        };
        self.map.clone().add_thing(thing.clone())?;
        self.touch();
        let name = thing.name.clone();
        self.map.add_thing(thing)?;
        Ok(name)
    }

    /// The thing under a cell, to pick it up by.
    pub fn thing_at(&self, x: u32, y: u32) -> Option<usize> {
        self.map.thing_at(x, y)
    }

    /// Moves a thing so its top-left corner is at `to`. False, and nothing moved, where it
    /// wouldn't fit or there is no such thing.
    pub fn move_thing(&mut self, index: usize, to: (u32, u32)) -> bool {
        if self
            .map
            .things()
            .get(index)
            .is_none_or(|thing| thing.at == to)
        {
            return false;
        }
        if !self.map.clone().move_thing(index, to) {
            return false;
        }
        self.touch();
        self.map.move_thing(index, to)
    }

    /// Takes a thing off the map. False if there is no such thing.
    pub fn delete_thing(&mut self, index: usize) -> bool {
        if index >= self.map.things().len() {
            return false;
        }
        self.touch();
        self.map.remove_thing(index).is_some()
    }

    // --- copying and pasting ---

    /// Copies a region: its ground, its named places, and the things wholly inside it. False,
    /// and nothing copied, for a region that isn't wholly on the map or has no cells.
    pub fn copy(&mut self, region: Region) -> bool {
        if region.cols == 0
            || region.rows == 0
            || region.x + region.cols > self.map.cols()
            || region.y + region.rows > self.map.rows()
        {
            return false;
        }
        let mut ground = Vec::new();
        let mut areas = Vec::new();
        for y in region.y..region.y + region.rows {
            for x in region.x..region.x + region.cols {
                ground.push(self.map.ground_at(x, y).expect("the region is on the map"));
                areas.push(
                    self.map
                        .area_at(x, y)
                        .map(|area| self.map.areas()[usize::from(area)].name.clone()),
                );
            }
        }
        let things = self
            .map
            .things()
            .iter()
            .filter(|thing| {
                thing.at.0 >= region.x
                    && thing.at.1 >= region.y
                    && thing.at.0 + thing.size.0 <= region.x + region.cols
                    && thing.at.1 + thing.size.1 <= region.y + region.rows
            })
            .map(|thing| Thing {
                at: (thing.at.0 - region.x, thing.at.1 - region.y),
                ..thing.clone()
            })
            .collect();
        self.clip = Some(Clip {
            cols: region.cols,
            rows: region.rows,
            ground,
            areas,
            things,
        });
        true
    }

    /// The size of what was copied, in cells.
    pub fn clip_size(&self) -> Option<(u32, u32)> {
        self.clip.as_ref().map(|clip| (clip.cols, clip.rows))
    }

    /// Pastes what was copied with its corner at a cell: the ground and the named places of
    /// every cell that lands on the map, and each thing that fits there, under a new name of
    /// its kind. False if nothing has been copied.
    pub fn paste(&mut self, x: u32, y: u32) -> bool {
        let Some(clip) = self.clip.clone() else {
            return false;
        };
        for row in 0..clip.rows {
            for col in 0..clip.cols {
                let (cx, cy) = (x + col, y + row);
                let at = (row * clip.cols + col) as usize;
                let Some(now) = self.map.ground_at(cx, cy) else {
                    continue;
                };
                if now != clip.ground[at] {
                    self.touch();
                    self.map.set_ground(cx, cy, clip.ground[at]);
                }
                // A place the map no longer has is pasted as none.
                let area = clip.areas[at]
                    .as_deref()
                    .and_then(|name| self.map.area_named(name));
                if self.map.area_at(cx, cy) != area {
                    self.touch();
                    self.map.set_area(cx, cy, area);
                }
            }
        }
        for thing in &clip.things {
            // One that doesn't fit where it lands is left out.
            let _ = self.place(
                &thing.kind,
                (x + thing.at.0, y + thing.at.1),
                thing.size,
                thing.solid,
            );
        }
        true
    }

    // --- layers ---

    /// Whether a layer is showing.
    pub fn shows(&self, layer: Layer) -> bool {
        !self.hidden.contains(&layer)
    }

    /// Hides a layer that shows, or shows one that is hidden.
    pub fn toggle(&mut self, layer: Layer) {
        match self.hidden.iter().position(|hidden| *hidden == layer) {
            Some(at) => {
                self.hidden.remove(at);
            }
            None => self.hidden.push(layer),
        }
    }
}

/// A rectangle in pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// The editor's view of a map: which point of the map is at the window's middle, and how many
/// screen pixels an art pixel is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewPort {
    window: (f64, f64),
    /// The map's size in art pixels.
    map: (f64, f64),
    cols: u32,
    rows: u32,
    tile: f64,
    centre: (f64, f64),
    zoom: f64,
}

impl ViewPort {
    /// The least and the most screen pixels an art pixel can be.
    pub const ZOOM: (f64, f64) = (0.125, 8.0);

    /// A view from a window of `window` pixels onto a map of `cols` by `rows` cells of `tile`
    /// art pixels: on the map's middle, at one screen pixel an art pixel.
    pub fn new(window: (f64, f64), cols: u32, rows: u32, tile: u32) -> ViewPort {
        let tile = f64::from(tile);
        let map = (f64::from(cols) * tile, f64::from(rows) * tile);
        ViewPort {
            window,
            map,
            cols,
            rows,
            tile,
            centre: (map.0 / 2.0, map.1 / 2.0),
            zoom: 1.0,
        }
    }

    /// The window changed size.
    pub fn resize(&mut self, window: (f64, f64)) {
        self.window = window;
    }

    /// The point of the map, in art pixels, at the window's middle.
    pub fn centre(&self) -> (f64, f64) {
        self.centre
    }

    /// How many screen pixels an art pixel is.
    pub fn zoom(&self) -> f64 {
        self.zoom
    }

    fn keep_on_map(&mut self) {
        self.centre = (
            self.centre.0.clamp(0.0, self.map.0),
            self.centre.1.clamp(0.0, self.map.1),
        );
    }

    /// The point of the map, in art pixels, under a point of the window.
    pub fn map_point(&self, point: (f64, f64)) -> (f64, f64) {
        (
            self.centre.0 + (point.0 - self.window.0 / 2.0) / self.zoom,
            self.centre.1 + (point.1 - self.window.1 / 2.0) / self.zoom,
        )
    }

    /// The cell under a point of the window, if the map is under it.
    pub fn cell_at(&self, point: (f64, f64)) -> Option<(u32, u32)> {
        let (x, y) = self.map_point(point);
        if x < 0.0 || y < 0.0 || x >= self.map.0 || y >= self.map.1 {
            return None;
        }
        Some(((x / self.tile) as u32, (y / self.tile) as u32))
    }

    /// Drags the map by a number of screen pixels: what was under the pointer stays under it.
    /// The window's middle stays on the map.
    pub fn drag(&mut self, by: (f64, f64)) {
        self.centre = (
            self.centre.0 - by.0 / self.zoom,
            self.centre.1 - by.1 / self.zoom,
        );
        self.keep_on_map();
    }

    /// Zooms by `factor` about a point of the window, which keeps the point of the map under
    /// it. The zoom stays within [`ViewPort::ZOOM`].
    pub fn zoom_about(&mut self, factor: f64, point: (f64, f64)) {
        if !factor.is_finite() || factor <= 0.0 {
            return;
        }
        let under = self.map_point(point);
        self.zoom = (self.zoom * factor).clamp(Self::ZOOM.0, Self::ZOOM.1);
        self.centre = (
            under.0 - (point.0 - self.window.0 / 2.0) / self.zoom,
            under.1 - (point.1 - self.window.1 / 2.0) / self.zoom,
        );
        self.keep_on_map();
    }

    /// The cells of the map the window shows, whole or in part.
    pub fn cells_in_view(&self) -> Region {
        let (left, top) = self.map_point((0.0, 0.0));
        let (right, bottom) = self.map_point(self.window);
        let first = |low: f64| (low / self.tile).floor().max(0.0) as u32;
        let last = |high: f64, count: u32| ((high / self.tile).ceil().max(0.0) as u32).min(count);
        let (x, y) = (first(left).min(self.cols), first(top).min(self.rows));
        Region {
            x,
            y,
            cols: last(right, self.cols).saturating_sub(x),
            rows: last(bottom, self.rows).saturating_sub(y),
        }
    }

    /// The minimap's size when it is `width` pixels wide: the whole map, in its own shape.
    pub fn minimap(&self, width: f64) -> Frame {
        Frame {
            x: 0.0,
            y: 0.0,
            width,
            height: width * self.map.1 / self.map.0,
        }
    }

    /// The part of the map in view, as a rectangle on a minimap `width` pixels wide.
    pub fn minimap_frame(&self, width: f64) -> Frame {
        let scale = width / self.map.0;
        let (wide, tall) = (
            self.window.0 / self.zoom * scale,
            self.window.1 / self.zoom * scale,
        );
        Frame {
            x: self.centre.0 * scale - wide / 2.0,
            y: self.centre.1 * scale - tall / 2.0,
            width: wide,
            height: tall,
        }
    }

    /// A click on a minimap `width` pixels wide, at a point measured from its corner: the view
    /// moves so that point of the map is at the window's middle.
    pub fn minimap_click(&mut self, width: f64, point: (f64, f64)) {
        let scale = self.map.0 / width;
        self.centre = (point.0 * scale, point.1 * scale);
        self.keep_on_map();
    }
}
