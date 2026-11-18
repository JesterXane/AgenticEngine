//! The showcase's picture and its controls (`DECISIONS.md`, "Living Minds showcase, step 17"):
//! the plan of the village drawn in code, the place-feeling heatmap and the inspector's panel
//! from `engine-minds-overlay`, and six on-screen buttons in the engine's UI.
//!
//! - **The plan:** roads as lines, regions as named rectangles, a dot a villager. A dot reddens
//!   with its villager's fear of the mill, and walks along its road.
//! - **The heatmap** tints each region by how the open villager, or the village, feels about it.
//! - **The buttons:** a wolf attack at the mill; the speed; the previous and the next villager;
//!   close; and whose feelings the heatmap shows. A click, a tap or the keyboard presses them.
//!
//! [`Showcase`] holds the village, the scene and the UI, with no window, so the same code runs
//! under the host, in the stills and in tests.

use engine_ecs::entity::Entity;
use engine_minds::affordances::Affordances;
use engine_minds::decisions::{Doing, Intent};
use engine_minds_overlay::heat::{Heatmap, RegionRects};
use engine_minds_overlay::panel::{MindPanel, PanelLook};
use engine_minds_overlay::{HeatOf, MindOverlay};
use engine_platform::input::{ActionMap, Button, InputFrame, Key, MouseButton};
use engine_platform::viewport::Insets;
use engine_render::atlas::{AtlasBuilder, Sampling};
use engine_render::color::Color;
use engine_render::gpu::Gpu;
use engine_render::image::Image;
use engine_render::renderer::Renderer;
use engine_render::scene::{
    NodeId, Pass, Rect as Source, Scene, Sprite, TextId, TextureId, View, Visual,
};
use engine_render::text::{Font, FontId, TextSpec};
use engine_render::transform::Transform;
use engine_ui::{
    Arrange, ButtonLook, ChoiceLook, Fonts, Length, NineSlice, Rect, Repeat, ScreenSpec,
    SliderLook, Spec, SpriteStyle, TextStyle, Theme, ToggleLook, Ui, UiBindings, UiConfig, UiEvent,
    UiSettings, WidgetId,
};

use crate::figures::{FIGURE_SIZE, draw, shadow};
use crate::map_view::{MapView, Marks, swatch_images, to_world};
use crate::plan::{FIGURE, MAP, NAME_STRIP, VIEWPORT, dot_position, link_segments, region_rect};
use crate::region_art::{REGION_ART, pick};
use crate::sim::{Figure, Village};
use engine_minds::player::PlayerControl;

/// The world pass's layers, back to front.
pub const ROADS_LAYER: i32 = 0;
pub const REGIONS_LAYER: i32 = 1;
pub const HEAT_LAYER: i32 = 2;
/// A dark bar behind each region's name, over the heat and under the figures, so a villager
/// walking in at the top of a region isn't hidden by it. The names are over everything.
pub const STRIPS_LAYER: i32 = 3;
/// A soft dark shadow behind each villager's figure, so a pale figure reads on a pale picture.
pub const SHADOWS_LAYER: i32 = 4;
pub const DOTS_LAYER: i32 = 5;
/// A dark casing under each line between two villagers, so a red line reads on a wash of fear
/// and a green one on a wash of liking.
pub const CASINGS_LAYER: i32 = 6;
/// A line between two villagers for as long as one does something to the other, above the
/// figures so a crowd can't hide it.
pub const ACTS_LAYER: i32 = 7;
/// A dark ring under the ring, a little larger, so the pale ring reads on a pale picture.
pub const RING_EDGE_LAYER: i32 = 8;
/// The ring round the open villager, above every figure so a crowd can't hide it.
pub const RING_LAYER: i32 = 9;
const LABELS_LAYER: i32 = 10;
/// The screen pass layer the UI draws from.
const UI_LAYER: i32 = 100;

/// The screen pass's layer of the dark band under the notes, below the notes' own layer (map
/// build 7's demo, Nov 17, "A dark band behind them").
pub const NOTES_BAND_LAYER: i32 = 2;
/// The screen pass's layer of the dark column behind the buttons and panel, under the bands (Nov
/// 18, "Map stops at the buttons").
pub const COLUMN_LAYER: i32 = 1;
/// The band: from just left of the notes to past their width, from above the first to the
/// screen's foot, near black and see-through (the size and the see-through amount mine).
const NOTES_BAND: Rect = Rect {
    x: MAP.x - 10.0,
    y: 994.0,
    width: MAP.width + 20.0,
    height: VIEWPORT.1 - 994.0,
};
const NOTES_BAND_ALPHA: f32 = 0.85;
/// How far a top band reaches past its text, across and down (mine).
const BAND_MARGIN: (f64, f64) = (10.0, 6.0);

/// The colour of every band behind the screen's text: near black, see-through.
fn band_color() -> Color {
    Color::linear(0.02, 0.024, 0.034, NOTES_BAND_ALPHA)
}

/// Behind everything.
pub const CLEAR: Color = Color {
    r: 0.012,
    g: 0.014,
    b: 0.022,
    a: 1.0,
};

pub(crate) const SOLID: TextureId = TextureId(1);
const RING: TextureId = TextureId(2);
const SHEET: TextureId = TextureId(3);
/// The number of the texture that holds the four villager figures.
pub const FIGURES_TEXTURE: u32 = 4;
const FIGURES: TextureId = TextureId(FIGURES_TEXTURE);
/// The number of the texture that holds the four figures' shadows, cell for cell.
pub const SHADOWS_TEXTURE: u32 = 5;
const SHADOWS: TextureId = TextureId(SHADOWS_TEXTURE);
/// The number of the first region picture's texture; the rest follow in the table's order.
const FIRST_REGION_TEXTURE: u32 = 100;
const FONT: FontId = FontId(0);
const TITLE_TEXT: TextId = TextId(1);
/// The status, in two lines, and the three notes under the map.
const STATUS_TEXTS: [TextId; 2] = [TextId(2), TextId(3)];
const NOTE_TEXTS: [TextId; 3] = [TextId(4), TextId(5), TextId(6)];
/// Region `n`'s name is text `FIRST_LABEL + n`.
const FIRST_LABEL: u32 = 10;
/// The text ids the UI may use: the buttons' words and the panel's lines.
const UI_TEXTS: std::ops::Range<u32> = 1000..1200;

const METRICS: &str = include_str!("../../../assets/fonts/noto-sans.msdf.txt");
const PAGE: &[u8] = include_bytes!("../../../assets/fonts/noto-sans-0.msdf.png");

/// Where the panel and the buttons are: right of the map.
pub(crate) const SIDE_X: f64 = MAP.x + MAP.width + 20.0;
const SIDE_WIDTH: f64 = VIEWPORT.0 - SIDE_X - 20.0;
const BUTTONS_Y: f64 = 76.0;
const PANEL_Y: f64 = 290.0;

/// The speeds the speed button steps through: real time, eight times, and two game minutes a
/// second.
pub const SPEEDS: [u32; 3] = [1, 8, 120];

/// How afraid of the mill counts as fearing it, in the status line and in a figure's tint. It
/// was 0.05 until Nov 14: with acts between villagers a quarrel seen at the mill takes 0.1 off
/// a feeling about it, which is souring and not fear; the least any of seed 1's witnesses felt
/// of the wolf was 0.34 (`DECISIONS.md`, "organic events, build 10", second round).
const FEARS: f32 = 0.25;

/// What a button does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Control {
    /// A wolf attack at the mill.
    Wolf,
    /// The next speed.
    Speed,
    /// Open the villager before the open one.
    Previous,
    /// Open the villager after the open one.
    Next,
    /// Close the open villager.
    Close,
    /// Switch the heatmap between the open villager's feelings and the village's.
    Heat,
    /// The open villager falls ill, which halves its pace, or recovers.
    Ill,
}

/// The keys that move among the buttons and press one, and on the map the player's: walking,
/// a door, and the plan.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Action {
    Up,
    Down,
    Left,
    Right,
    Confirm,
    Back,
    WalkUp,
    WalkDown,
    WalkLeft,
    WalkRight,
    /// E: open or shut a door the player stands at.
    Door,
    /// Tab: between the map and the plan.
    Plan,
}

/// Binds the map's keys (`DECISIONS.md`, Nov 16, "map build 6, the player": "WASD or the arrow
/// keys walk the player"; E at a door; "Map by default, plan on a key", Tab): the arrows and WASD
/// walk, E is the door, Tab the plan, and Enter, Space and Escape are the buttons' as before. The
/// arrows walk on the map, so they don't move among the buttons there (mine).
pub fn bind_map_keys(map: &mut ActionMap<Action>) {
    for (action, key) in [
        (Action::WalkUp, Key::ArrowUp),
        (Action::WalkUp, Key::KeyW),
        (Action::WalkDown, Key::ArrowDown),
        (Action::WalkDown, Key::KeyS),
        (Action::WalkLeft, Key::ArrowLeft),
        (Action::WalkLeft, Key::KeyA),
        (Action::WalkRight, Key::ArrowRight),
        (Action::WalkRight, Key::KeyD),
        (Action::Door, Key::KeyE),
        (Action::Plan, Key::Tab),
        (Action::Confirm, Key::Enter),
        (Action::Confirm, Key::Space),
        (Action::Back, Key::Escape),
    ] {
        map.bind_button(action, Button::Key(key));
    }
}

/// The player's figure's seed: its recipe's (`art/recipes/figure/traveller.recipe.toml`), until
/// the owner keeps one of the six offered.
pub fn traveller_seed() -> u64 {
    51
}

const BINDINGS: UiBindings<Action> = UiBindings {
    up: Action::Up,
    down: Action::Down,
    left: Action::Left,
    right: Action::Right,
    confirm: Action::Confirm,
    back: Action::Back,
    next: None,
    previous: None,
};

/// How much of its colour a sleeper's dot keeps in the plan view (routines build 4; mine).
pub const ASLEEP_DIM: f32 = 0.45;

/// A sleeper's dot's tint: its tint as it would be awake, darkened to [`ASLEEP_DIM`] of it.
pub fn asleep_color(awake: Color) -> Color {
    Color {
        r: awake.r * ASLEEP_DIM,
        g: awake.g * ASLEEP_DIM,
        b: awake.b * ASLEEP_DIM,
        a: awake.a,
    }
}

/// A dot's colour by its villager's fear of the mill, from 0 to 1: pale when calm, red by the
/// time the fear is half of all it can be.
pub fn dot_color(fear: f32) -> Color {
    // A calm villager's figure keeps its own colours.
    const CALM: [f32; 3] = [1.0, 1.0, 1.0];
    const AFRAID: [f32; 3] = [1.0, 0.1, 0.06];
    // A villager the status line counts as afraid is visibly tinted, and from there the red
    // deepens all the way to the most a villager can fear, so half and whole can be told apart.
    let along = if fear.is_nan() || fear <= FEARS {
        0.0
    } else {
        (0.25 + 0.75 * (fear - FEARS) / (1.0 - FEARS)).clamp(0.0, 1.0)
    };
    let mix = |calm: f32, afraid: f32| calm + (afraid - calm) * along;
    Color::linear(
        mix(CALM[0], AFRAID[0]),
        mix(CALM[1], AFRAID[1]),
        mix(CALM[2], AFRAID[2]),
        1.0,
    )
}

/// What an act between two villagers is, for the colour of its line (decided Nov 14,
/// `DECISIONS.md`, "organic events, build 10: the showcase's two numbers, its stills").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActKind {
    /// A quarrel: red.
    Quarrel,
    /// Comfort, or shared food: green.
    Kindness,
    /// Making up, or a word of peace: blue.
    Peace,
    /// Anything else a game's data has one villager do to another: white.
    Other,
}

impl ActKind {
    /// The kind of an act, by its action's name in the showcase's affordances document.
    pub fn of(action: &str) -> ActKind {
        match action {
            "quarrel" => ActKind::Quarrel,
            "comfort" | "share_food" => ActKind::Kindness,
            "make_up" | "mediate" => ActKind::Peace,
            _ => ActKind::Other,
        }
    }
}

/// A line's colour by what the act is.
pub fn act_color(kind: ActKind) -> Color {
    match kind {
        ActKind::Quarrel => Color::linear(1.0, 0.18, 0.12, 0.95),
        ActKind::Kindness => Color::linear(0.25, 0.95, 0.35, 0.95),
        ActKind::Peace => Color::linear(0.3, 0.6, 1.0, 0.95),
        ActKind::Other => Color::linear(1.0, 1.0, 1.0, 0.95),
    }
}

/// One act between two villagers as it is drawn: a line from the one doing it to the one it is
/// done to, each by its place in the village's list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ActLine {
    pub from: usize,
    pub to: usize,
    pub kind: ActKind,
}

/// The most lines drawn at once. Seed 1's village has at most a few acts between villagers at
/// a time; more than this many are not drawn.
pub const MAX_ACT_LINES: usize = 16;

/// How thick a line is, in logical pixels.
pub(crate) const ACT_LINE: f64 = 4.0;

/// How far a line's casing reaches past it on every side, in logical pixels.
pub(crate) const ACT_CASING: f64 = 2.0;

/// The colour of the casing under every line: near black, whatever the act.
pub fn casing_color() -> Color {
    Color::linear(0.02, 0.024, 0.034, 0.9)
}

/// The casing of a line `length` long: the line's rectangle grown on every side, anchored at
/// the same point (the middle of the line's start).
fn casing_sprite(length: f64) -> Visual {
    let size = (length + 2.0 * ACT_CASING, ACT_LINE + 2.0 * ACT_CASING);
    Visual::Sprite(Sprite {
        texture: SOLID,
        source: solid(),
        size,
        anchor: (ACT_CASING / size.0, 0.5),
        tint: casing_color(),
    })
}

/// A line `length` long, anchored at the middle of its start.
fn act_sprite(length: f64, kind: ActKind) -> Visual {
    Visual::Sprite(Sprite {
        texture: SOLID,
        source: solid(),
        size: (length, ACT_LINE),
        anchor: (0.0, 0.5),
        tint: act_color(kind),
    })
}

/// A cell of the UI's sheet, 16 texels square.
fn cell(column: u32) -> Source {
    Source {
        x: f64::from(column) * 16.0,
        y: 0.0,
        width: 16.0,
        height: 16.0,
    }
}

/// The whole of the solid white texture.
pub(crate) fn solid() -> Source {
    Source {
        x: 0.0,
        y: 0.0,
        width: 4.0,
        height: 4.0,
    }
}

fn nine(column: u32) -> NineSlice {
    NineSlice {
        texture: SHEET,
        source: cell(column),
        border: Insets::all(4.0),
        scale: 1.0,
        tint: Color::WHITE,
    }
}

fn sheet_sprite(column: u32) -> SpriteStyle {
    SpriteStyle {
        texture: SHEET,
        source: cell(column),
        tint: Color::WHITE,
    }
}

/// The UI's look: dark panels and buttons with a lighter edge, and pale text.
fn theme() -> Theme {
    let words = TextStyle::new(FONT, 20.0, Color::linear(0.9, 0.9, 0.86, 1.0));
    Theme {
        label: TextStyle::new(FONT, 17.0, Color::linear(0.88, 0.88, 0.84, 1.0)),
        button: ButtonLook {
            normal: nine(1),
            hover: nine(2),
            pressed: nine(3),
            disabled: nine(0),
            text: words,
            disabled_text: Color::linear(0.5, 0.5, 0.5, 1.0),
            padding: Insets {
                top: 8.0,
                right: 12.0,
                bottom: 8.0,
                left: 12.0,
            },
        },
        // The showcase has only buttons; these looks are here because a theme has them all.
        toggle: ToggleLook {
            off: sheet_sprite(0),
            on: sheet_sprite(2),
            box_size: 16.0,
            gap: 6.0,
            text: words,
        },
        slider: SliderLook {
            track: nine(0),
            fill: nine(2),
            knob: sheet_sprite(3),
            width: 120.0,
            height: 8.0,
            knob_size: 16.0,
        },
        choice: ChoiceLook {
            left: sheet_sprite(3),
            right: sheet_sprite(3),
            arrow_size: 12.0,
            gap: 6.0,
            text: words,
        },
        focus_ring: nine(4),
        ring_margin: 3.0,
        ring_steps: 4,
        drag_cancel: 8.0,
    }
}

/// The UI's sheet: five cells, each a flat colour with a lighter 2-texel edge. Panel, button,
/// button under the pointer, button pressed, and the focus ring, which is an edge and no middle.
fn sheet_image() -> Result<Image, String> {
    const CELLS: [([u8; 4], [u8; 4]); 5] = [
        ([18, 21, 30, 235], [70, 78, 100, 255]),
        ([38, 46, 70, 255], [110, 124, 160, 255]),
        ([56, 70, 108, 255], [150, 168, 210, 255]),
        ([28, 34, 52, 255], [90, 100, 130, 255]),
        ([0, 0, 0, 0], [250, 214, 90, 255]),
    ];
    let mut rgba = vec![0_u8; CELLS.len() * 16 * 16 * 4];
    for (column, (middle, edge)) in CELLS.iter().enumerate() {
        for y in 0..16 {
            for x in 0..16 {
                let on_edge = x < 2 || y < 2 || x >= 14 || y >= 14;
                let at = (y * CELLS.len() * 16 + column * 16 + x) * 4;
                rgba[at..at + 4].copy_from_slice(if on_edge { edge } else { middle });
            }
        }
    }
    Image::new((CELLS.len() as u32 * 16, 16), rgba)
}

/// A ring with a clear middle, 64 texels across, soft at both edges.
fn ring_image() -> Result<Image, String> {
    let mut rgba = Vec::with_capacity(64 * 64 * 4);
    for y in 0..64 {
        for x in 0..64 {
            let (across, down) = (f64::from(x) - 31.5, f64::from(y) - 31.5);
            let from_middle = (across * across + down * down).sqrt();
            // Solid within 2.5 texels of a circle of radius 27, fading over the next 1.5.
            let alpha = ((4.0 - (from_middle - 27.0).abs()) / 1.5).clamp(0.0, 1.0);
            rgba.extend_from_slice(&[255, 255, 255, (alpha * 255.0) as u8]);
        }
    }
    Image::new((64, 64), rgba)
}

/// The number of the texture a region shows for a seed: the one of the owner's keeps the seed
/// picks ([`pick`]). Nothing for a region with no kept picture, which stays a plain rectangle.
pub fn region_texture(seed: u64, region: &str) -> Option<u32> {
    let which = pick(seed, region)?;
    let before: usize = REGION_ART
        .iter()
        .take_while(|(name, _)| *name != region)
        .map(|(_, pictures)| pictures.len())
        .sum();
    Some(FIRST_REGION_TEXTURE + (before + which) as u32)
}

/// The seed each figure is drawn with: its recipe's, in `art/recipes/figure/`. A test checks
/// the two agree.
pub fn figure_seed(figure: Figure) -> u64 {
    match figure {
        Figure::Man => 16,
        Figure::Woman => 25,
        Figure::Child => 35,
        Figure::Elder => 42,
    }
}

/// The seed a villager is drawn with on the map (Nov 18, "A build per villager"): its kind's kept
/// seed mixed with its name by FNV-1a, so each villager has its own build of its kind's shapes
/// (the mixing mine).
pub fn villager_seed(name: &str, figure: Figure) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in name.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    figure_seed(figure) ^ hash
}

/// Where a figure is in the figures' texture: the four stand side by side.
pub fn figure_cell(figure: Figure) -> Source {
    let at = Figure::ALL
        .iter()
        .position(|&held| held == figure)
        .expect("one of the four figures");
    Source {
        x: f64::from(FIGURE_SIZE.0) * at as f64,
        y: 0.0,
        width: f64::from(FIGURE_SIZE.0),
        height: f64::from(FIGURE_SIZE.1),
    }
}

/// The four figures side by side, each drawn in code with its recipe's seed; or, for
/// `shadows`, each figure's shadow in its place.
fn figures_image(shadows: bool) -> Result<Image, String> {
    let (width, height) = FIGURE_SIZE;
    let across = width * Figure::ALL.len() as u32;
    let mut rgba = vec![0_u8; (across * height * 4) as usize];
    for (at, figure) in Figure::ALL.into_iter().enumerate() {
        let picture = draw(figure, figure_seed(figure));
        let picture = if shadows { shadow(&picture) } else { picture };
        for y in 0..height {
            let from = (y * width * 4) as usize;
            let to = ((y * across + at as u32 * width) * 4) as usize;
            let row = (width * 4) as usize;
            rgba[to..to + row].copy_from_slice(&picture.rgba()[from..from + row]);
        }
    }
    Image::new((across, height), rgba)
}

/// A figure's shadow, at the figure's place and size.
fn shadow_sprite(figure: Figure) -> Visual {
    Visual::Sprite(Sprite {
        texture: SHADOWS,
        source: figure_cell(figure),
        size: FIGURE,
        anchor: (0.5, 1.0),
        tint: Color::linear(1.0, 1.0, 1.0, 0.95),
    })
}

/// A villager's figure, standing with its feet at the node's place.
fn figure_sprite(figure: Figure, tint: Color) -> Visual {
    Visual::Sprite(Sprite {
        texture: FIGURES,
        source: figure_cell(figure),
        size: FIGURE,
        anchor: (0.5, 1.0),
        tint,
    })
}

/// Every texture the showcase draws with, by its number: the plan's, the region pictures, and
/// the map's (the traveller's sheet and the plain colours).
pub fn textures() -> Result<Vec<(TextureId, Image)>, String> {
    let mut textures = vec![
        (SOLID, Image::new((4, 4), vec![255; 4 * 4 * 4])?),
        (RING, ring_image()?),
        (SHEET, sheet_image()?),
        (FIGURES, figures_image(false)?),
        (SHADOWS, figures_image(true)?),
    ];
    // The traveller's and the villagers' walk sheets reduced to pixels, and the shadow (map
    // build 7).
    textures.extend(crate::map_view::figure_images()?);
    textures.extend(swatch_images());
    // The grounds' pixel-art pieces (map build 7).
    textures.extend(crate::map_view::ground_tile_images());
    // Each building's roof picture, in its material (map build 7).
    textures.extend(crate::map_view::roof_images());
    // The walls' two textures (map build 7).
    textures.extend(crate::map_view::wall_images());
    // The furniture's sprites (map build 7).
    textures.extend(crate::map_view::thing_images());
    // Every kept region picture, so any seed's pick is there.
    let mut texture = FIRST_REGION_TEXTURE;
    for (_, pictures) in REGION_ART {
        for bytes in *pictures {
            textures.push((TextureId(texture), Image::decode_png(bytes)?));
            texture += 1;
        }
    }
    Ok(textures)
}

/// Whether a texture is the map's pixel art, sampled nearest so its pixels stay whole blocks
/// (Nov 18, "Nearest for pixel art"): the traveller's and villagers' sheets and the shadow (7 to
/// 9), and from the plain colours (200) on: the walls, ground tiles, roofs and furniture. The
/// plan's art, the ring, the buttons' sheet and the region pictures (below 200) are painted.
pub fn is_pixel_art(id: TextureId) -> bool {
    (crate::map_view::TRAVELLER_TEXTURE..=crate::map_view::FIGURE_SHADOW_TEXTURE).contains(&id.0)
        || id.0 >= crate::map_view::FIRST_SWATCH
}

/// The showcase's two atlases: its painted art sampled linear, and the map's pixel art sampled
/// nearest (the engine's [`Sampling`]).
pub fn atlases() -> Result<(AtlasBuilder, AtlasBuilder), String> {
    let mut painted = AtlasBuilder::default();
    let mut pixel = AtlasBuilder::default();
    pixel.set_sampling(Sampling::Nearest);
    for (id, image) in textures()? {
        if is_pixel_art(id) {
            pixel.add(id, image);
        } else {
            painted.add(id, image);
        }
    }
    Ok((painted, pixel))
}

/// Loads what the showcase draws with: its two atlases and the baked font.
pub fn load(gpu: &Gpu, renderer: &mut Renderer) -> Result<(), String> {
    let (painted, pixel) = atlases()?;
    renderer.load_atlas(gpu, &painted)?;
    renderer.load_atlas(gpu, &pixel)?;
    let page = Image::decode_png(PAGE)?;
    renderer.add_font(gpu, FONT, Font::parse(METRICS)?, &[page])
}

/// The texts to give the renderer after a sync: the ones that are new or changed, and the ones
/// that are gone.
#[derive(Clone, Debug, Default)]
pub struct Texts {
    pub set: Vec<(TextId, TextSpec)>,
    pub removed: Vec<TextId>,
}

impl Texts {
    /// Gives the renderer these texts.
    pub fn apply(self, renderer: &mut Renderer) -> Result<(), String> {
        for id in self.removed {
            renderer.remove_text(id);
        }
        for (id, spec) in self.set {
            renderer.set_text(id, spec)?;
        }
        Ok(())
    }
}

/// The showcase: the village, its picture and its controls.
pub struct Showcase {
    village: Village,
    scene: Scene,
    ui: Ui,
    fonts: Fonts,
    overlay: MindOverlay,
    /// The inspector's panel, which the overlay fills.
    panel: MindPanel,
    buttons: [(WidgetId, Control); 7],
    dots: Vec<NodeId>,
    /// The figure each of those nodes is drawn as.
    figures: Vec<Figure>,
    /// Each villager's shadow, which goes where its figure goes.
    shadows: Vec<NodeId>,
    /// The dark bands behind the title and the status, fitted to their text at each sync (Nov 18,
    /// "Dark bands, as the notes").
    title_band: NodeId,
    status_band: NodeId,
    ring: NodeId,
    /// The ring's dark edge, placed with it.
    ring_edge: NodeId,
    /// The nodes the lines for acts between villagers are drawn with, [`MAX_ACT_LINES`] of
    /// them, each hidden while it has no act to show.
    lines: Vec<NodeId>,
    /// The casing under each of `lines`, in the same order.
    casings: Vec<NodeId>,
    /// The open villager's place in the village's list.
    open: Option<usize>,
    /// Which of [`SPEEDS`] the village runs at.
    speed: usize,
    /// Each region's rectangle, in the geography's order.
    region_rects: Vec<Source>,
    mill: usize,
    /// Arrivals at the mill and at the ford when the last wolf came.
    at_wolf: Option<(u64, u64)>,
    /// The names and the title have been handed over.
    labelled: bool,
    /// The title as last handed to the renderer.
    said_title: String,
    /// The status line as last handed over.
    said: Vec<String>,
    /// The node the plan's world hangs from, hidden while the map shows.
    plan_root: NodeId,
    /// The map view, for a village on its maps.
    map: Option<MapView>,
    /// Whether the map shows, not the plan.
    on_map: bool,
    /// The plan's rectangles for the heatmap, taken out of the world while the map shows.
    plan_rects: Option<RegionRects>,
}

/// A sprite of the solid texture, `size` big, anchored at its top left.
fn block(size: (f64, f64), tint: Color) -> Visual {
    Visual::Sprite(Sprite {
        texture: SOLID,
        source: solid(),
        size,
        anchor: (0.0, 0.0),
        tint,
    })
}

/// The ring round the open villager: across and up enough to clear a figure.
pub(crate) fn ring_sprite() -> Visual {
    Visual::Sprite(Sprite {
        texture: RING,
        source: Source {
            x: 0.0,
            y: 0.0,
            width: 64.0,
            height: 64.0,
        },
        size: (58.0, 66.0),
        anchor: (0.5, 0.5),
        tint: Color::linear(1.0, 0.95, 0.6, 1.0),
    })
}

/// The ring's dark edge: the same ring, six pixels wider and taller and near black, drawn
/// under it, so three pixels of it show all round.
pub(crate) fn ring_edge_sprite() -> Visual {
    Visual::Sprite(Sprite {
        texture: RING,
        source: Source {
            x: 0.0,
            y: 0.0,
            width: 64.0,
            height: 64.0,
        },
        size: (64.0, 72.0),
        anchor: (0.5, 0.5),
        tint: casing_color(),
    })
}

fn words(text: TextId) -> Visual {
    Visual::Text {
        text,
        tint: Color::WHITE,
    }
}

impl Showcase {
    /// The showcase at the start of the village's day, on the plan. `seed` is the village's.
    pub fn new(seed: u64) -> Showcase {
        Showcase::built(Village::new(seed), seed)
    }

    /// The showcase on the village's maps (the walkable village, map build 8): it opens on the
    /// map, close in on the player, and Tab shows the plan.
    pub fn on_maps(seed: u64) -> Showcase {
        let mut showcase = Showcase::built(Village::on_maps(seed), seed);
        showcase.map = Some(MapView::new(&showcase.village, &mut showcase.scene));
        // The map's place washes show the feelings: the panel lists no bars for them (mine).
        showcase.overlay.set_bars(false);
        showcase.show_map(true);
        showcase
    }

    fn built(mut village: Village, seed: u64) -> Showcase {
        let region_rects: Vec<Source> = village
            .regions()
            .iter()
            .map(|name| {
                region_rect(name).unwrap_or_else(|| panic!("{name} has no place on the plan"))
            })
            .collect();
        let mill = usize::from(village.region("mill").0);

        // One world unit a logical pixel, the view's top left at the world's origin.
        let mut scene = Scene::new();
        scene.teleport_view(plan_view());
        let plan_root = scene.add(
            Pass::World,
            None,
            ROADS_LAYER,
            Visual::Group,
            Transform::IDENTITY,
        );
        // Each piece of the plan keeps its own place in its layer's order.
        scene.set_sort_root(plan_root, false);

        let road = Color::linear(0.32, 0.3, 0.26, 1.0);
        for segment in link_segments(&village) {
            let (across, down) = (segment.to.0 - segment.from.0, segment.to.1 - segment.from.1);
            scene.add(
                Pass::World,
                Some(plan_root),
                ROADS_LAYER,
                Visual::Sprite(Sprite {
                    texture: SOLID,
                    source: solid(),
                    size: (segment.length(), 6.0),
                    anchor: (0.0, 0.5),
                    tint: road,
                }),
                Transform {
                    translation: segment.from,
                    rotation: engine_core::math::atan2(down, across),
                    ..Transform::IDENTITY
                },
            );
        }
        let ground = Color::linear(0.1, 0.115, 0.15, 1.0);
        let mut rects = RegionRects::default();
        for (index, rect) in region_rects.iter().enumerate() {
            // The picture the seed picks among the owner's keeps, or a plain rectangle.
            let name = &village.regions()[index];
            let visual = match region_texture(seed, name) {
                Some(texture) => Visual::Sprite(Sprite {
                    texture: TextureId(texture),
                    source: Source {
                        x: 0.0,
                        y: 0.0,
                        width: rect.width,
                        height: rect.height,
                    },
                    size: (rect.width, rect.height),
                    anchor: (0.0, 0.0),
                    tint: Color::WHITE,
                }),
                None => block((rect.width, rect.height), ground),
            };
            scene.add(
                Pass::World,
                Some(plan_root),
                REGIONS_LAYER,
                visual,
                Transform::at(rect.x, rect.y),
            );
            scene.add(
                Pass::World,
                Some(plan_root),
                STRIPS_LAYER,
                block(
                    (rect.width, NAME_STRIP),
                    Color::linear(0.02, 0.024, 0.034, 0.92),
                ),
                Transform::at(rect.x, rect.y),
            );
            scene.add(
                Pass::World,
                Some(plan_root),
                LABELS_LAYER,
                words(TextId(FIRST_LABEL + index as u32)),
                // Inside the rectangle's top strip, where no road crosses it.
                Transform::at(rect.x + 8.0, rect.y + 5.0),
            );
            rects.set(engine_minds::geography::RegionId(index as u8), *rect);
        }
        village.world_mut().insert_resource(rects);

        let ring = scene.add(
            Pass::World,
            Some(plan_root),
            RING_LAYER,
            ring_sprite(),
            Transform::IDENTITY,
        );
        scene.set_visible(ring, false);
        let ring_edge = scene.add(
            Pass::World,
            Some(plan_root),
            RING_EDGE_LAYER,
            ring_edge_sprite(),
            Transform::IDENTITY,
        );
        scene.set_visible(ring_edge, false);
        let casings: Vec<NodeId> = (0..MAX_ACT_LINES)
            .map(|_| {
                let node = scene.add(
                    Pass::World,
                    Some(plan_root),
                    CASINGS_LAYER,
                    casing_sprite(0.0),
                    Transform::IDENTITY,
                );
                scene.set_visible(node, false);
                node
            })
            .collect();
        let lines: Vec<NodeId> = (0..MAX_ACT_LINES)
            .map(|_| {
                let node = scene.add(
                    Pass::World,
                    Some(plan_root),
                    ACTS_LAYER,
                    act_sprite(0.0, ActKind::Other),
                    Transform::IDENTITY,
                );
                scene.set_visible(node, false);
                node
            })
            .collect();
        let figures: Vec<Figure> = village
            .villagers()
            .iter()
            .map(|villager| villager.figure)
            .collect();
        let shadows = figures
            .iter()
            .map(|&figure| {
                scene.add(
                    Pass::World,
                    Some(plan_root),
                    SHADOWS_LAYER,
                    shadow_sprite(figure),
                    Transform::IDENTITY,
                )
            })
            .collect();
        let dots = figures
            .iter()
            .map(|&figure| {
                scene.add(
                    Pass::World,
                    Some(plan_root),
                    DOTS_LAYER,
                    figure_sprite(figure, dot_color(0.0)),
                    Transform::IDENTITY,
                )
            })
            .collect();
        // The dark column from the open area's edge to the right, so the map stops at the buttons.
        scene.add(
            Pass::Screen,
            None,
            COLUMN_LAYER,
            block(
                (VIEWPORT.0 - (MAP.x + MAP.width), VIEWPORT.1),
                Color::linear(0.02, 0.024, 0.034, 1.0),
            ),
            Transform::at(MAP.x + MAP.width, 0.0),
        );
        // The dark band under the notes, so they read on the map's pale grounds too.
        scene.add(
            Pass::Screen,
            None,
            NOTES_BAND_LAYER,
            block((NOTES_BAND.width, NOTES_BAND.height), band_color()),
            Transform::at(NOTES_BAND.x, NOTES_BAND.y),
        );
        // The bands behind the title and the status, sized to their text at each sync.
        let top_band = |scene: &mut Scene| {
            scene.add(
                Pass::Screen,
                None,
                NOTES_BAND_LAYER,
                block((0.0, 0.0), band_color()),
                Transform::IDENTITY,
            )
        };
        let title_band = top_band(&mut scene);
        let status_band = top_band(&mut scene);
        for (text, at) in [
            (TITLE_TEXT, (MAP.x, 14.0)),
            (STATUS_TEXTS[0], (SIDE_X, 10.0)),
            (STATUS_TEXTS[1], (SIDE_X, 36.0)),
            (NOTE_TEXTS[0], (MAP.x, 1002.0)),
            (NOTE_TEXTS[1], (MAP.x, 1026.0)),
            (NOTE_TEXTS[2], (MAP.x, 1050.0)),
        ] {
            scene.add(
                Pass::Screen,
                None,
                3,
                words(text),
                Transform::at(at.0, at.1),
            );
        }

        let mut fonts = Fonts::new();
        fonts.add(FONT, Font::parse(METRICS).expect("the engine's baked font"));
        let mut ui = Ui::new(
            UiConfig {
                theme: theme(),
                layer: UI_LAYER,
                texts: UI_TEXTS,
                repeat: Repeat::DEFAULT,
                step_seconds: 1.0 / f64::from(crate::sim::STEP_HZ),
            },
            UiSettings::DEFAULT,
        );
        let view = Rect::new(0.0, 0.0, VIEWPORT.0, VIEWPORT.1);
        ui.set_area(view, view);
        let screen = ui.add_screen(ScreenSpec::default());
        let root = ui.root(screen);
        let grid = ui.add(
            root,
            Spec::group()
                .at((0.0, 0.0), (SIDE_X, BUTTONS_Y))
                .size(Length::Px(SIDE_WIDTH), Length::Fit)
                .arrange(Arrange::Grid {
                    columns: 2,
                    spacing: (10.0, 10.0),
                }),
        );
        let button =
            |ui: &mut Ui, text: &str, control: Control| (ui.add(grid, Spec::button(text)), control);
        let buttons = [
            button(&mut ui, "Wolf at the mill", Control::Wolf),
            button(&mut ui, "Speed: 1x", Control::Speed),
            button(&mut ui, "Previous villager", Control::Previous),
            button(&mut ui, "Next villager", Control::Next),
            button(&mut ui, "Close villager", Control::Close),
            button(&mut ui, "Heatmap: village", Control::Heat),
            button(&mut ui, "Fall ill", Control::Ill),
        ];
        let panel = MindPanel::new(
            &mut ui,
            root,
            PanelLook {
                background: nine(0),
                offset: (SIDE_X, PANEL_Y),
                width: SIDE_WIDTH,
                padding: 12.0,
                spacing: 3.0,
            },
        );
        ui.open(screen);
        // The short form of a view: the long one runs off the screen for a mind that is full.
        let mut overlay = MindOverlay::new(
            panel,
            Heatmap::new(
                SpriteStyle {
                    texture: SOLID,
                    source: solid(),
                    tint: Color::WHITE,
                },
                HEAT_LAYER,
            ),
        );
        overlay.set_brief(true);

        let mut showcase = Showcase {
            village,
            scene,
            ui,
            fonts,
            overlay,
            panel,
            buttons,
            dots,
            figures,
            shadows,
            title_band,
            status_band,
            ring,
            ring_edge,
            lines,
            casings,
            open: None,
            speed: 0,
            region_rects,
            mill,
            at_wolf: None,
            labelled: false,
            said_title: String::new(),
            said: Vec::new(),
            plan_root,
            map: None,
            on_map: false,
            plan_rects: None,
        };
        // Everyone starts at home, not gliding there from the corner the dots were made at.
        showcase.place(true);
        showcase
    }

    pub fn village(&self) -> &Village {
        &self.village
    }

    /// The village, to change by hand (tests and scripts).
    pub fn village_mut(&mut self) -> &mut Village {
        &mut self.village
    }

    /// Whether the map shows (a showcase on the maps, until Tab), not the plan.
    pub fn showing_map(&self) -> bool {
        self.on_map
    }

    /// The map view, for a showcase on the maps.
    pub fn map_view(&self) -> Option<&MapView> {
        self.map.as_ref()
    }

    /// Shows the map, or the plan: hides the other's world, gives the heatmap its rectangles
    /// only on the plan, and puts the view where the one shown looks.
    fn show_map(&mut self, on: bool) {
        if self.map.is_none() {
            return;
        }
        self.on_map = on;
        self.scene.set_visible(self.plan_root, !on);
        if on {
            if let Some(rects) = self.village.world_mut().remove_resource::<RegionRects>() {
                self.plan_rects = Some(rects);
            }
        } else if let Some(rects) = self.plan_rects.take() {
            self.village.world_mut().insert_resource(rects);
        }
        if on {
            self.sync_map();
        } else {
            if let Some(map) = &mut self.map {
                map.hide(&mut self.scene);
            }
            self.scene.teleport_view(plan_view());
        }
    }

    /// Brings the map view up to the village, with the marks the plan shows too.
    fn sync_map(&mut self) {
        let Some(map) = &mut self.map else {
            return;
        };
        let acts = act_lines_of(&self.village);
        let heat: Vec<(engine_minds::geography::RegionId, f32)> = self
            .overlay
            .feelings(self.village.world())
            .into_iter()
            .map(|(region, _, feeling)| (region, feeling))
            .collect();
        let marks = Marks {
            acts: &acts,
            open: self.open,
            heat: &heat,
            sounds: self.village.sounds(),
        };
        map.sync(
            &self.village,
            &mut self.scene,
            self.village.seconds(),
            &marks,
        );
    }

    /// Walks the player to a cell of the map it stands on, as a click there does, from the next
    /// step: the stills' script's hand (map build 8). Nothing for a showcase off the maps.
    pub fn walk_to(&mut self, cell: (u32, u32)) {
        let player = self.village.player();
        if let Some(control) = self.village.world_mut().get_mut::<PlayerControl>(player) {
            control.click(cell);
        }
    }

    /// Presses E for the player, as the key does, on the next step: a door beside it opens or
    /// shuts.
    pub fn press_door(&mut self) {
        let player = self.village.player();
        if let Some(control) = self.village.world_mut().get_mut::<PlayerControl>(player) {
            control.press_door();
        }
    }

    /// Presses Tab, as the key does: the plan shows, or the map again.
    pub fn press_plan(&mut self) {
        let on = !self.on_map;
        self.show_map(on);
    }

    /// Whether a point on the screen is on a button, or on the open villager's panel.
    fn over_controls(&self, point: (f64, f64)) -> bool {
        self.buttons
            .iter()
            .any(|(widget, _)| self.ui.rect(*widget).contains(point))
            || (self.open.is_some() && self.ui.rect(self.panel.widget()).contains(point))
    }

    /// The step's input on the map: Tab, the keys that walk, E, and clicks on a villager (its
    /// mind opens) or on the ground (the player walks there).
    fn take_map_input(&mut self, input: &InputFrame<Action>) {
        if self.map.is_none() {
            return;
        }
        if input.presses(Action::Plan) > 0 {
            let on = !self.on_map;
            self.show_map(on);
        }
        if !self.on_map {
            return;
        }
        let held = |action: Action| if input.held(action) { 1.0 } else { 0.0 };
        let keys = (
            held(Action::WalkRight) - held(Action::WalkLeft),
            held(Action::WalkDown) - held(Action::WalkUp),
        );
        let door = input.presses(Action::Door) > 0;
        let mut clicked_cell = None;
        let mut opened = None;
        if let Some(map) = &self.map {
            let tile = self
                .village
                .world()
                .get::<engine_minds::standing::Standing>(self.village.player())
                .and_then(|standing| self.village.maps().get(usize::from(standing.map())))
                .map_or(32.0, |(_, map)| f64::from(map.tile()));
            for press in input.pointer_presses() {
                if !press.down || press.button != MouseButton::Left {
                    continue;
                }
                if self.over_controls((press.x, press.y)) {
                    continue;
                }
                let world = to_world(map.view(), (press.x, press.y));
                match map.figure_at(world) {
                    Some(at) => opened = Some(at),
                    None if world.0 >= 0.0 && world.1 >= 0.0 => {
                        clicked_cell = Some(((world.0 / tile) as u32, (world.1 / tile) as u32));
                    }
                    None => {}
                }
            }
        }
        if let Some(at) = opened {
            let name = self.village.villagers()[at].name.clone();
            self.open_named(&name);
        }
        let player = self.village.player();
        if let Some(control) = self.village.world_mut().get_mut::<PlayerControl>(player) {
            control.hold(keys);
            if door {
                control.press_door();
            }
            if let Some(cell) = clicked_cell {
                control.click(cell);
            }
        }
    }

    pub fn scene(&self) -> &Scene {
        &self.scene
    }

    /// The name of the villager whose mind is open.
    pub fn opened(&self) -> Option<&str> {
        self.open
            .map(|at| self.village.villagers()[at].name.as_str())
    }

    /// The figure each villager is drawn as, in the village's order.
    pub fn figures(&self) -> Vec<Figure> {
        self.figures.clone()
    }

    fn widget(&self, control: Control) -> WidgetId {
        self.buttons
            .iter()
            .find(|(_, does)| *does == control)
            .map(|(widget, _)| *widget)
            .expect("every control has a button")
    }

    /// The middle of a control's button, in logical pixels, as last laid out.
    pub fn button_centre(&self, control: Control) -> (f64, f64) {
        let rect = self.ui.rect(self.widget(control));
        (rect.x + rect.width / 2.0, rect.y + rect.height / 2.0)
    }

    /// Where the open villager's panel ends, in logical pixels down the screen, as it was last
    /// laid out. Nothing with nobody open.
    pub fn panel_bottom(&self) -> Option<f64> {
        self.open?;
        let rect = self.ui.rect(self.panel.widget());
        Some(rect.y + rect.height)
    }

    /// Does what a button does.
    pub fn act(&mut self, control: Control) {
        let villagers = self.village.villagers().len();
        match control {
            Control::Wolf => {
                let ford = self.village.region("ford");
                let mill = engine_minds::geography::RegionId(self.mill as u8);
                self.at_wolf = Some((self.village.arrivals(mill), self.village.arrivals(ford)));
                self.village.wolf_attack();
            }
            Control::Speed => {
                self.speed = (self.speed + 1) % SPEEDS.len();
                self.village.set_speed(SPEEDS[self.speed]);
                let widget = self.widget(Control::Speed);
                self.ui
                    .set_text(widget, &format!("Speed: {}x", SPEEDS[self.speed]));
            }
            Control::Next => self.open_at(match self.open {
                Some(at) => (at + 1) % villagers,
                None => 0,
            }),
            Control::Previous => self.open_at(match self.open {
                Some(at) => (at + villagers - 1) % villagers,
                None => villagers - 1,
            }),
            Control::Close => {
                self.open = None;
                self.overlay.close();
                self.say_ill();
            }
            Control::Ill => {
                if let Some(at) = self.open {
                    let villager = self.village.villagers()[at].entity;
                    let ill = self.village.is_ill(villager);
                    self.village.set_ill(villager, !ill);
                    self.say_ill();
                }
            }
            Control::Heat => {
                let heat = match self.overlay.heat() {
                    HeatOf::Open => HeatOf::Village,
                    HeatOf::Village => HeatOf::Open,
                };
                self.overlay.set_heat(heat);
                self.say_heat();
            }
        }
    }

    /// Opens a villager by name, as the previous and next buttons would in several presses.
    /// False, with nothing changed, if nobody has that name.
    pub fn open_named(&mut self, name: &str) -> bool {
        let at = self
            .village
            .villagers()
            .iter()
            .position(|villager| villager.name == name);
        match at {
            Some(at) => {
                self.open_at(at);
                true
            }
            None => false,
        }
    }

    fn open_at(&mut self, at: usize) {
        self.open = Some(at);
        self.overlay.open(self.village.villagers()[at].entity);
        // The ring goes to the newly opened villager at once.
        self.place(true);
        self.say_ill();
    }

    /// Makes the ill button speak for the open villager: "Recover" if it is ill, "Fall ill"
    /// otherwise, and with nobody open.
    fn say_ill(&mut self) {
        let ill = self
            .open
            .is_some_and(|at| self.village.is_ill(self.village.villagers()[at].entity));
        let widget = self.widget(Control::Ill);
        self.ui
            .set_text(widget, if ill { "Recover" } else { "Fall ill" });
        self.say_heat();
    }

    /// Makes the heatmap button say what the map shows now: the open villager's feelings only
    /// when it is set to those and a villager is open, and the village's otherwise.
    fn say_heat(&mut self) {
        let own = self.open.is_some() && self.overlay.heat() == HeatOf::Open;
        let widget = self.widget(Control::Heat);
        self.ui.set_text(
            widget,
            if own {
                "Heatmap: open villager"
            } else {
                "Heatmap: village"
            },
        );
    }

    /// One fixed step: the buttons take the step's input, then the village steps.
    pub fn step(&mut self, input: &InputFrame<Action>) {
        // What the last step drew is what this one blends from.
        self.scene.begin_step();
        for event in self.ui.step(input, &BINDINGS, &self.fonts) {
            if let UiEvent::Activated(widget) = event
                && let Some(&(_, control)) =
                    self.buttons.iter().find(|(button, _)| *button == widget)
            {
                self.act(control);
            }
        }
        self.take_map_input(input);
        self.village.step();
        self.place(false);
        if self.on_map {
            self.sync_map();
        }
        // The panel's lines are set here, so the next step lays them out.
        self.overlay
            .update(self.village.world(), &mut self.ui, &mut self.scene);
    }

    /// Puts each dot, and the ring round the open villager, where the village has it now. A
    /// dot moved in a step is blended to over the step; `at_once` puts it there without.
    fn place(&mut self, at_once: bool) {
        let mut spots = Vec::with_capacity(self.dots.len());
        for (at, villager) in self.village.villagers().iter().enumerate() {
            let place = self.village.place(villager.entity);
            let here = self.region_rects[usize::from(place.region.0)];
            let toward = place
                .toward
                .map(|(next, along)| (self.region_rects[usize::from(next.0)], along));
            let (x, y) = dot_position(here, toward, at);
            spots.push((x, y));
            // The figure stands with its feet at the spot; the ring is round its middle.
            let mut nodes = vec![(self.dots[at], y), (self.shadows[at], y)];
            if self.open == Some(at) {
                nodes.push((self.ring, y - FIGURE.1 / 2.0));
                nodes.push((self.ring_edge, y - FIGURE.1 / 2.0));
            }
            for (node, y) in nodes {
                if at_once {
                    self.scene.teleport(node, Transform::at(x, y));
                } else {
                    self.scene.set_transform(node, Transform::at(x, y));
                }
            }
        }
        // A line for each act between two villagers, from the middle of one figure to the
        // middle of the other. A line is put where it is at once: it has no walk to blend.
        let acts = self.act_lines();
        for (at, (&node, &casing)) in self.lines.iter().zip(&self.casings).enumerate() {
            let Some(act) = acts.get(at) else {
                self.scene.set_visible(node, false);
                self.scene.set_visible(casing, false);
                continue;
            };
            let (from, to) = (spots[act.from], spots[act.to]);
            let (across, down) = (to.0 - from.0, to.1 - from.1);
            let length = engine_core::math::sqrt(across * across + down * down);
            let placed = Transform {
                translation: (from.0, from.1 - FIGURE.1 / 2.0),
                rotation: engine_core::math::atan2(down, across),
                ..Transform::IDENTITY
            };
            self.scene.set_visual(node, act_sprite(length, act.kind));
            self.scene.teleport(node, placed);
            self.scene.set_visible(node, true);
            self.scene.set_visual(casing, casing_sprite(length));
            self.scene.teleport(casing, placed);
            self.scene.set_visible(casing, true);
        }
    }

    /// The acts between villagers going on now, in the village's order of who is doing them:
    /// every villager in the middle of something its data says reaches the one it is done to.
    /// A talk is not one.
    pub fn act_lines(&self) -> Vec<ActLine> {
        act_lines_of(&self.village)
    }

    /// Puts every figure exactly where the village has it now, with no blending from where it
    /// was a step ago. A game that has stopped stepping calls it, so what it draws doesn't
    /// depend on the point between two steps a frame falls at.
    pub fn settle_picture(&mut self) {
        self.place(true);
        // On the map, the view too, so a held game's camera isn't drawn part of the way along
        // its last step's move (found when the held game's tests moved to the map's script,
        // Nov 18).
        if self.on_map {
            // And every figure and shadow where it is now.
            self.scene.begin_step();
            if let Some(map) = &self.map {
                self.scene.teleport_view(map.view());
            }
        }
    }

    /// Makes what the scene holds now what a frame draws, at any point between two steps. A
    /// thing moved since the last step is otherwise drawn part of the way there, and a game
    /// that has stopped stepping never gets a next step to finish the move in: a page that
    /// drew once before its first step left its buttons, laid out since, on their way from the
    /// corner. The figures have [`settle_picture`](Showcase::settle_picture) for the same.
    pub fn rest(&mut self) {
        self.scene.begin_step();
    }

    /// A step with no input, for the stills.
    pub fn step_alone(&mut self) {
        let nothing = ActionMap::<Action>::new().take_step();
        self.step(&nothing);
    }

    fn fear_of_mill(&self, villager: Entity) -> f32 {
        let mill = engine_minds::geography::RegionId(self.mill as u8);
        (-self.village.feeling(villager, mill)).max(0.0)
    }

    /// The status as it is shown, in two lines: the clock and speed, then the count of the
    /// afraid and the attacks. Joined with "; " they are [`status`](Showcase::status).
    pub fn status_lines(&self) -> [String; 2] {
        let status = self.status();
        let (first, second) = status.split_once("; ").expect("the status has two parts");
        // On the map, the clock and speed alone (decided Nov 17, "Map's own notes").
        if self.on_map {
            return [first.to_owned(), String::new()];
        }
        [first.to_owned(), second.to_owned()]
    }

    /// The title at the top left: the walkable village's on the map, the plan's on the plan.
    pub fn title(&self) -> &'static str {
        if self.on_map {
            "The walkable village: Living Minds"
        } else {
            "Fear at the mill: Living Minds, Phase 0"
        }
    }

    /// The three notes under the map: what the picture's marks mean, how many have arrived at
    /// the mill and at the ford since the village began, and who is open, with what a line
    /// between two villagers is.
    pub fn notes(&self) -> [String; 3] {
        let legend = "Redder figures fear the mill more. A wash is a region's heatmap, how the \
                      village or the open villager feels about it: red fear, green liking. The \
                      ring marks who is open."
            .to_owned();
        let mill = engine_minds::geography::RegionId(self.mill as u8);
        let ford = self.village.region("ford");
        let (by_mill, by_ford) = (self.village.arrivals(mill), self.village.arrivals(ford));
        let arrived = match self.at_wolf {
            None => format!(
                "Arrived so far: {by_mill} at the mill, {by_ford} at the ford (the long way round)."
            ),
            Some((mill_then, ford_then)) => format!(
                "Arrived before the wolf: {mill_then} at the mill, {ford_then} at the ford. Since: {} at the mill, {} at the ford (the long way round).",
                by_mill - mill_then,
                by_ford - ford_then
            ),
        };
        let open = match self.open {
            None => "Nobody is open.".to_owned(),
            Some(at) => {
                let villager = &self.village.villagers()[at];
                let figure = match villager.figure {
                    Figure::Man => "a man",
                    Figure::Woman => "a woman",
                    Figure::Child => "a child",
                    Figure::Elder => "an elder",
                };
                let ill = if self.village.is_ill(villager.entity) {
                    ", ill"
                } else {
                    ""
                };
                format!("Open: {}, {figure}{ill}.", villager.name)
            }
        };
        // On the map, its keys and what its marks mean (decided Nov 17, "Map's own notes"; the
        // words are mine).
        if self.on_map {
            let keys =
                "Arrows or WASD walk; a click walks there, or on a villager opens its mind; E \
                        opens or shuts a door beside you; Tab shows the plan."
                    .to_owned();
            let marks = "Redder figures fear the mill more. A line joins two villagers while one \
                         does something to the other: red a quarrel, green a kindness, blue \
                         making peace."
                .to_owned();
            let open = format!(
                "{open} The pale ring marks who is open; a coloured ring, a loud act heard. A \
                 wash shows how a place is felt about."
            );
            return [keys, marks, open];
        }
        // What a line between two villagers is, beside who is open.
        let open = format!(
            "{open} A line joins two villagers while one does something to the other: red a \
             quarrel, green a kindness, blue making peace."
        );
        [legend, arrived, open]
    }

    /// The line that says how the village stands.
    pub fn status(&self) -> String {
        let seconds = self.village.seconds() as u64;
        let afraid = self
            .village
            .villagers()
            .iter()
            .filter(|villager| self.fear_of_mill(villager.entity) > FEARS)
            .count();
        let attacks = self.village.attacks();
        format!(
            "{}:{:02}:{:02} game time, speed {}x; {afraid} of {} fear the mill; {attacks} wolf attack{}",
            seconds / 3600,
            seconds / 60 % 60,
            seconds % 60,
            self.village.speed(),
            self.village.villagers().len(),
            if attacks == 1 { "" } else { "s" }
        )
    }

    /// Brings the picture up to the village as it is now, and gives the texts to hand to the
    /// renderer: all of them the first time, then only what changed.
    pub fn sync(&mut self) -> Texts {
        for (at, villager) in self.village.villagers().iter().enumerate() {
            let tint = dot_color(self.fear_of_mill(villager.entity));
            // A sleeper's dot is dimmed (routines build 4, "Hidden in its house").
            let tint = match self.village.sleeping(villager.entity) {
                Some(_) => asleep_color(tint),
                None => tint,
            };
            self.scene
                .set_visual(self.dots[at], figure_sprite(villager.figure, tint));
        }
        self.scene.set_visible(self.ring, self.open.is_some());
        self.scene.set_visible(self.ring_edge, self.open.is_some());

        let changes = self.ui.sync(&mut self.scene, &self.fonts);
        let mut texts = Texts {
            set: changes.set,
            removed: changes.removed,
        };
        if self.said_title != self.title() {
            self.said_title = self.title().to_owned();
            texts
                .set
                .push((TITLE_TEXT, TextSpec::new(FONT, self.title(), 30.0)));
        }
        if !self.labelled {
            self.labelled = true;
            for (index, name) in self.village.regions().iter().enumerate() {
                let mut label = TextSpec::new(FONT, name, 20.0);
                label.color = Color::linear(0.9, 0.9, 0.92, 1.0);
                texts.set.push((TextId(FIRST_LABEL + index as u32), label));
            }
        }
        // The status's two lines in their column, and the notes across the foot of the map.
        let [first, second] = self.status_lines();
        let [legend, arrived, open] = self.notes();
        // The bands behind the title and the status, fitted round their text.
        let title = self.fonts.measure(&TextSpec::new(FONT, self.title(), 30.0));
        let mut status = (0.0_f64, 0.0_f64);
        for (string, top) in [(&first, 10.0), (&second, 36.0)] {
            if !string.is_empty() {
                // Measured unwrapped, so its band fits the words, at most the column's width.
                let size = self.fonts.measure(&TextSpec::new(FONT, string, 20.0));
                status = (
                    status.0.max(size.ink_right.min(SIDE_WIDTH)),
                    top - 10.0 + size.height,
                );
            }
        }
        for (band, (x, y), (width, height)) in [
            (
                self.title_band,
                (MAP.x, 14.0),
                (title.ink_right, title.height),
            ),
            (self.status_band, (SIDE_X, 10.0), status),
        ] {
            let (across, down) = BAND_MARGIN;
            self.scene.set_visual(
                band,
                block((width + 2.0 * across, height + 2.0 * down), band_color()),
            );
            self.scene
                .set_transform(band, Transform::at(x - across, y - down));
        }
        let lines = [
            (STATUS_TEXTS[0], first, 20.0, SIDE_WIDTH),
            (STATUS_TEXTS[1], second, 20.0, SIDE_WIDTH),
            (NOTE_TEXTS[0], legend, 17.0, MAP.width),
            (NOTE_TEXTS[1], arrived, 17.0, MAP.width),
            (NOTE_TEXTS[2], open, 17.0, MAP.width),
        ];
        self.said.resize(lines.len(), String::new());
        for (at, (id, string, size, width)) in lines.into_iter().enumerate() {
            if self.said[at] != string {
                let mut line = TextSpec::new(FONT, &string, size);
                line.max_width = Some(width as f32);
                texts.set.push((id, line));
                self.said[at] = string;
            }
        }
        texts
    }
}

/// The acts between villagers going on now, in the village's order of who is doing them: every
/// villager in the middle of something its data says reaches the one it is done to. A talk is
/// not one. The plan's and the map's lines are drawn from these.
pub fn act_lines_of(village: &Village) -> Vec<ActLine> {
    let world = village.world();
    let Some(acts) = world.resource::<Affordances>() else {
        return Vec::new();
    };
    let villagers = village.villagers();
    let mut lines = Vec::new();
    for (from, villager) in villagers.iter().enumerate() {
        let Some(Doing::Acting {
            affordance, target, ..
        }) = world.get::<Intent>(villager.entity).map(Intent::doing)
        else {
            continue;
        };
        let Some(act) = acts.get(affordance).filter(|act| act.reaches_other()) else {
            continue;
        };
        if let Some(to) = villagers.iter().position(|other| other.entity == target) {
            lines.push(ActLine {
                from,
                to,
                kind: ActKind::of(&act.action),
            });
        }
    }
    lines
}

/// Where the plan's view looks: one world unit a logical pixel, its top left at the world's
/// origin.
fn plan_view() -> View {
    View::new((VIEWPORT.0 / 2.0, VIEWPORT.1 / 2.0), 1.0)
}
