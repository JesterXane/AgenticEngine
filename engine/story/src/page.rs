//! The pictured tutorial page (track L step 1; `DECISIONS.md`, 2026-11-19, "Track L step 1, the
//! page as data").
//!
//! A page is a TOML file:
//!
//! ```toml
//! [page]
//! name = "page/double-jump"
//! card = "page/paper"      # the card's picture, by name
//! size = [480, 360]        # screen units
//!
//! [figure]
//! name = "wanderer"        # a figure the game registers
//! clip = "double-jump"     # looped
//! at = [0.5, 0.78]         # its feet, as fractions of the card
//! scale = 0.35
//!
//! [glyph]
//! action = "jump"          # the action whose button is shown (track L step 2)
//! at = [0.5, 0.92]
//! size = 56
//! ```
//!
//! [`Page::build`] puts it in the screen pass: a group node at the card's bottom middle holding
//! the card and the figure. [`Page::open`] and [`Page::close`] fold it up from flat over
//! [`FOLD_TIME`], its height scaled about its bottom edge, eased; folded, it isn't drawn.

use std::collections::BTreeMap;

use engine_agent::doc::{self, Entry, Item, Table};
use engine_assets::{Name, Registry, Texture};
use engine_cutout::figure::Figure;
use engine_platform::input::{Button, Device};

use crate::glyph::{fallback, glyph_name};
use engine_render::color::Color;
use engine_render::scene::{MeshId, NodeId, Pass, Rect, Scene, Sprite, TextureId, Visual};
use engine_render::shapes::Shape;
use engine_render::transform::Transform;

/// How long a page takes to fold up or back, in seconds.
pub const FOLD_TIME: f64 = 0.25;

/// A page as its file gives it.
#[derive(Clone, Debug, PartialEq)]
pub struct PageDoc {
    pub name: Name,
    pub card: Name,
    pub size: (f64, f64),
    pub figure: FigureSpec,
    pub glyph: GlyphSpec,
    /// The card key's line.
    pub card_line: usize,
}

/// The figure a page shows.
#[derive(Clone, Debug, PartialEq)]
pub struct FigureSpec {
    pub name: String,
    pub clip: String,
    pub at: (f64, f64),
    pub scale: f64,
    pub name_line: usize,
    pub clip_line: usize,
}

/// The button a page shows: its action's, for the current device.
#[derive(Clone, Debug, PartialEq)]
pub struct GlyphSpec {
    pub action: String,
    pub at: (f64, f64),
    pub size: f64,
}

/// One table of a page, with the keys it allows.
struct Section<'a> {
    name: &'static str,
    table: &'a Table,
}

impl Section<'_> {
    fn entry(&self, key: &str) -> Result<&Entry, String> {
        self.table
            .get(key)
            .ok_or_else(|| format!("[{}] needs `{key}`", self.name))
    }

    fn text(&self, key: &str) -> Result<(String, usize), String> {
        let e = self.entry(key)?;
        match &e.item {
            Item::Str(s) => Ok((s.clone(), e.line)),
            _ => Err(format!("line {}: `{key}` must be a string", e.line)),
        }
    }

    fn number(&self, key: &str) -> Result<f64, String> {
        let e = self.entry(key)?;
        number(e).ok_or_else(|| format!("line {}: `{key}` must be a number", e.line))
    }

    fn pair(&self, key: &str) -> Result<(f64, f64), String> {
        let e = self.entry(key)?;
        match &e.item {
            Item::Array(a) if a.items.len() == 2 => {
                match (number(&a.items[0]), number(&a.items[1])) {
                    (Some(x), Some(y)) => Ok((x, y)),
                    _ => Err(format!("line {}: `{key}` must be two numbers", e.line)),
                }
            }
            _ => Err(format!("line {}: `{key}` must be two numbers", e.line)),
        }
    }

    fn only(&self, keys: &[&str]) -> Result<(), String> {
        match self.table.iter().find(|(k, _)| !keys.contains(k)) {
            Some((k, e)) => Err(format!(
                "line {}: [{}] has no key `{k}` (it has {keys:?})",
                e.line, self.name
            )),
            None => Ok(()),
        }
    }
}

fn number(e: &Entry) -> Option<f64> {
    match e.item {
        Item::Int(v) => Some(v as f64),
        Item::Float(v) if v.is_finite() => Some(v),
        _ => None,
    }
}

fn name(text: &str, line: usize) -> Result<Name, String> {
    Name::new(text).map_err(|e| format!("line {line}: {e}"))
}

impl PageDoc {
    /// Reads a page file, or says what is wrong and where.
    pub fn read(source: &str) -> Result<PageDoc, String> {
        let root = doc::parse(source).map_err(|e| e.to_string())?;
        const TABLES: [&str; 3] = ["page", "figure", "glyph"];
        if let Some((k, e)) = root.iter().find(|(k, _)| !TABLES.contains(k)) {
            return Err(format!(
                "line {}: a page has no table [{k}] (it has [page], [figure] and [glyph])",
                e.line
            ));
        }
        let section = |name: &'static str| match root.get(name).map(|e| &e.item) {
            Some(Item::Table(table)) => Ok(Section { name, table }),
            _ => Err(format!("a page needs a [{name}] table")),
        };
        let page = section("page")?;
        page.only(&["name", "card", "size"])?;
        let (n, n_line) = page.text("name")?;
        let (card, card_line) = page.text("card")?;
        let figure = section("figure")?;
        figure.only(&["name", "clip", "at", "scale"])?;
        let (f_name, name_line) = figure.text("name")?;
        let (clip, clip_line) = figure.text("clip")?;
        let glyph = section("glyph")?;
        glyph.only(&["action", "at", "size"])?;
        Ok(PageDoc {
            name: name(&n, n_line)?,
            card: name(&card, card_line)?,
            size: page.pair("size")?,
            figure: FigureSpec {
                name: f_name,
                clip,
                at: figure.pair("at")?,
                scale: figure.number("scale")?,
                name_line,
                clip_line,
            },
            glyph: GlyphSpec {
                action: glyph.text("action")?.0,
                at: glyph.pair("at")?,
                size: glyph.number("size")?,
            },
            card_line,
        })
    }
}

/// Makes a figure playing the clip it is given.
pub type MakeFigure = fn(&str) -> Result<Figure, String>;

/// The game's figures by name, each made fresh for the page that shows it.
#[derive(Default)]
pub struct Figures {
    makers: BTreeMap<String, MakeFigure>,
}

impl Figures {
    pub fn new() -> Self {
        Figures::default()
    }

    /// Registers `make` as the figure called `name`.
    pub fn add(&mut self, name: &str, make: MakeFigure) {
        self.makers.insert(name.to_string(), make);
    }

    /// The figure called `name`, playing `clip`.
    fn make(&self, name: &str, clip: &str) -> Option<Result<Figure, String>> {
        self.makers.get(name).map(|m| m(clip))
    }

    fn names(&self) -> Vec<&str> {
        self.makers.keys().map(String::as_str).collect()
    }
}

/// A page in a scene's screen pass.
pub struct Page {
    doc: PageDoc,
    root: NodeId,
    at: (f64, f64),
    figure: Figure,
    /// How far it is unfolded, 0 to 1, before easing.
    unfolded: f64,
    /// The glyph's node and the button it shows.
    glyph: Option<NodeId>,
    button: Option<Button>,
    /// The device whose glyph [`Page::follow`] shows, once it has.
    device: Option<Device>,
    open: bool,
}

/// Smoothstep: eased in and out.
fn ease(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

impl Page {
    /// Builds `doc` in `scene`'s screen pass, folded, its card's bottom middle at `at` on `layer`:
    /// the card's picture by name from `textures` (its size in texels from `sizes`), and its figure
    /// from `figures`. Every problem names the page's line.
    pub fn build(
        doc: &PageDoc,
        scene: &mut Scene,
        textures: &Registry<Texture>,
        sizes: impl Fn(&str) -> Option<(f64, f64)>,
        figures: &Figures,
        at: (f64, f64),
        layer: i32,
    ) -> Result<Page, String> {
        let card = doc.card.as_str();
        let on_card = |e: String| format!("line {}: {e}", doc.card_line);
        let texture = textures.get(card).map_err(|e| on_card(e.to_string()))?;
        let (tw, th) = sizes(card).ok_or_else(|| on_card(format!("no size for `{card}`")))?;
        let f = &doc.figure;
        let figure = figures.make(&f.name, &f.clip).ok_or_else(|| {
            format!(
                "line {}: no figure `{}` (the game registered {:?})",
                f.name_line,
                f.name,
                figures.names()
            )
        })?;
        let mut figure = figure.map_err(|e| format!("line {}: {e}", f.clip_line))?;
        if figure.clip().0 != f.clip {
            return Err(format!(
                "line {}: figure `{}` doesn't play `{}`",
                f.clip_line, f.name, f.clip
            ));
        }
        let root = scene.add(
            Pass::Screen,
            None,
            layer,
            Visual::Group,
            Transform {
                translation: at,
                rotation: 0.0,
                scale: (1.0, 0.0),
            },
        );
        scene.set_sort_root(root, true);
        scene.set_visible(root, false);
        scene.add(
            Pass::Screen,
            Some(root),
            0,
            Visual::Sprite(Sprite {
                texture: TextureId(texture.id()),
                source: Rect {
                    x: 0.0,
                    y: 0.0,
                    width: tw,
                    height: th,
                },
                size: doc.size,
                anchor: (0.5, 1.0),
                tint: Color::WHITE,
            }),
            Transform::IDENTITY,
        );
        let (w, h) = doc.size;
        let feet = ((f.at.0 - 0.5) * w, (f.at.1 - 1.0) * h);
        figure.add_to(
            scene,
            Pass::Screen,
            Some(root),
            1,
            Transform {
                translation: feet,
                rotation: 0.0,
                scale: (f.scale, f.scale),
            },
        );
        Ok(Page {
            doc: doc.clone(),
            root,
            at,
            figure,
            unfolded: 0.0,
            glyph: None,
            button: None,
            device: None,
            open: false,
        })
    }

    /// Starts folding the page up.
    pub fn open(&mut self) {
        self.open = true;
    }

    /// Starts folding the page back.
    pub fn close(&mut self) {
        self.open = false;
    }

    /// Whether the page is wholly open.
    pub fn is_open(&self) -> bool {
        self.open && self.unfolded >= 1.0
    }

    /// How far it shows unfolded, eased: 0 folded, 1 open.
    pub fn openness(&self) -> f64 {
        ease(self.unfolded)
    }

    /// The page's file.
    pub fn doc(&self) -> &PageDoc {
        &self.doc
    }

    /// Its node in the scene.
    pub fn root(&self) -> NodeId {
        self.root
    }

    /// Follows the input's last device (track L step 3; `DECISIONS.md`, 2026-11-19, "Track L step
    /// 3, device changes"): when a keyboard or a pad was used last and its glyph isn't showing,
    /// shows `button_of` that device's glyph at once, as [`Page::show_button`] does, giving back a
    /// fallback shape to load, drawn as mesh `mesh_of` that device (so a game can load each device's
    /// shape once, at load). The mouse, a pen or touch keep the glyph showing; before any input
    /// the keyboard's shows. Nothing changes, and nothing is given back, while the device stays.
    pub fn follow(
        &mut self,
        scene: &mut Scene,
        last: Option<Device>,
        button_of: impl Fn(Device) -> Option<Button>,
        textures: &Registry<Texture>,
        sizes: impl Fn(&str) -> Option<(f64, f64)>,
        mesh_of: impl Fn(Device) -> MeshId,
    ) -> Option<Shape> {
        let wanted = match last {
            Some(d @ (Device::Keyboard | Device::Gamepad)) => d,
            _ => self.device.unwrap_or(Device::Keyboard),
        };
        if self.device == Some(wanted) {
            return None;
        }
        self.device = Some(wanted);
        self.show_button(scene, button_of(wanted), textures, sizes, mesh_of(wanted))
    }

    /// The button whose glyph shows, if any.
    pub fn button(&self) -> Option<Button> {
        self.button
    }

    /// Shows `button`'s glyph on the page (none for `None`), in place of any before: the game's
    /// picture named by [`glyph_name`] when `textures` and `sizes` have it, `size` tall at its own
    /// aspect; else the engine's [`fallback`], drawn as mesh `mesh`, given back for the game to
    /// load into its renderer under that id.
    pub fn show_button(
        &mut self,
        scene: &mut Scene,
        button: Option<Button>,
        textures: &Registry<Texture>,
        sizes: impl Fn(&str) -> Option<(f64, f64)>,
        mesh: MeshId,
    ) -> Option<Shape> {
        if let Some(node) = self.glyph.take() {
            scene.remove(node);
        }
        self.button = button;
        let button = button?;
        let g = &self.doc.glyph;
        let (w, h) = self.doc.size;
        let at = Transform::at((g.at.0 - 0.5) * w, (g.at.1 - 1.0) * h);
        let picture = glyph_name(button).and_then(|name| {
            let handle = textures.get(&name).ok()?;
            Some((handle, sizes(&name)?))
        });
        let (visual, shape) = match picture {
            Some((handle, (tw, th))) => (
                Visual::Sprite(Sprite {
                    texture: TextureId(handle.id()),
                    source: Rect {
                        x: 0.0,
                        y: 0.0,
                        width: tw,
                        height: th,
                    },
                    size: (g.size * tw / th, g.size),
                    anchor: (0.5, 0.5),
                    tint: Color::WHITE,
                }),
                None,
            ),
            None => {
                let (shape, _) = fallback(button, g.size)?;
                (
                    Visual::Mesh {
                        mesh,
                        tint: Color::WHITE,
                    },
                    Some(shape),
                )
            }
        };
        self.glyph = Some(scene.add(Pass::Screen, Some(self.root), 2, visual, at));
        shape
    }

    /// Its figure.
    pub fn figure(&self) -> &Figure {
        &self.figure
    }

    /// Moves the page on `dt` seconds: its fold and its figure's clip (after the scene's
    /// `begin_step`).
    pub fn step(&mut self, scene: &mut Scene, dt: f64) {
        let toward = if self.open { 1.0 } else { 0.0 };
        let change = dt / FOLD_TIME;
        self.unfolded = if self.unfolded < toward {
            (self.unfolded + change).min(toward)
        } else {
            (self.unfolded - change).max(toward)
        };
        let shown = self.openness();
        scene.set_visible(self.root, shown > 0.0);
        scene.set_transform(
            self.root,
            Transform {
                translation: self.at,
                rotation: 0.0,
                scale: (1.0, shown),
            },
        );
        if shown > 0.0 {
            self.figure.step(scene, dt);
        }
    }
}
