//! The map editor's program, without its window (the walkable village, map build 2;
//! `DECISIONS.md`, 2026-11-15, "the map editor's first version and home"): an [`App`] holds an
//! [`Editor`] and its [`ViewPort`], draws them into a scene, and turns a step's input into the
//! editor's calls. The binary gives it a window and a file.
//!
//! **On screen.** The map fills the window, drawn through the renderer's tile layer in plain
//! colours until the village's art exists. A panel at the right has the tools, the grounds,
//! the named places, the kinds of thing, the brush, undo and redo, copy and paste, save, the
//! layers, three lines of status and the minimap.
//!
//! **The mouse.** The left button uses the tool in hand on the cell under the pointer; the
//! right or the middle button drags the map; the wheel zooms about the pointer; a click on the
//! minimap moves the view there.
//!
//! **The tools.** Paint lays the chosen ground under the brush while the button is held. Fill
//! floods from the cell clicked. Mark gives the cells under the brush to the chosen named
//! place, or to none. Thing puts the chosen kind down where clicked, or picks up the thing
//! clicked and puts it down where the button is let go. Erase takes away the thing clicked.
//! Select drags out a region, which Copy copies and Paste puts down at the pointer.
//!
//! **The keys.** `[` and `]` change the brush. With Control held: Z undoes, Y does again, C
//! copies, V pastes, S saves.

use engine_map::Map;
use engine_platform::input::{Button, InputFrame, Key, MouseButton};
use engine_platform::viewport::Insets;
use engine_render::atlas::AtlasBuilder;
use engine_render::color::Color;
use engine_render::flipbook::FrameImage;
use engine_render::gpu::Gpu;
use engine_render::image::Image;
use engine_render::renderer::Renderer;
use engine_render::scene::{
    NodeId, Pass, Rect as Source, Scene, Sprite, TextId, TextureId, View, Visual,
};
use engine_render::text::{Font, FontId, TextSpec};
use engine_render::tiles::{EMPTY, TileArt, TileGrid, TileKind, TileLayer};
use engine_render::transform::Transform;
use engine_ui::{
    Arrange, ButtonLook, ChoiceLook, Fonts, Length, NineSlice, Rect, Repeat, ScreenSpec,
    SliderLook, Spec, SpriteStyle, TextStyle, Theme, ToggleLook, Ui, UiBindings, UiConfig, UiEvent,
    UiSettings, WidgetId,
};

use crate::plan::ground_colour;
use crate::{Editor, Layer, Region, ViewPort};

/// The window's size in logical pixels.
pub const VIEWPORT: (f64, f64) = (1920.0, 1080.0);
/// Where the panel begins, and how wide the minimap in it is.
pub const PANEL_X: f64 = 1540.0;
const PANEL_WIDTH: f64 = VIEWPORT.0 - PANEL_X;
const MINIMAP_WIDTH: f64 = 320.0;
const MINIMAP_AT: (f64, f64) = (PANEL_X + 30.0, 820.0);
/// How many cells of the map one block of the minimap stands for, along each side.
const MINIMAP_CELLS: u32 = 8;

/// The scene's layers: world pass first, then the screen pass.
pub const GROUND_LAYER: i32 = 0;
pub const AREAS_LAYER: i32 = 1;
pub const THINGS_LAYER: i32 = 2;
pub const GRID_LAYER: i32 = 3;
pub const MARKS_LAYER: i32 = 4;
const PANEL_LAYER: i32 = 90;
const MINIMAP_LAYER: i32 = 95;
const UI_LAYER: i32 = 100;

const SOLID: TextureId = TextureId(1);
const SHEET: TextureId = TextureId(3);
/// The texture of ground `index`, and of the tint over named place `index`.
const FIRST_GROUND: u32 = 100;
const FIRST_AREA: u32 = 400;
const AREA_TINTS: u32 = 12;
const FONT: FontId = FontId(0);
const UI_TEXTS: std::ops::Range<u32> = 1000..1400;
const METRICS: &str = include_str!("../../../assets/fonts/noto-sans.msdf.txt");
const PAGE: &[u8] = include_bytes!("../../../assets/fonts/noto-sans-0.msdf.png");

/// What the keys and buttons can ask for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Action {
    Up,
    Down,
    Left,
    Right,
    Confirm,
    Back,
    Control,
    Undo,
    Redo,
    Save,
    Copy,
    Paste,
    BrushDown,
    BrushUp,
}

/// The keys each action is on.
pub const KEYS: [(Action, Button); 15] = [
    (Action::Up, Button::Key(Key::ArrowUp)),
    (Action::Down, Button::Key(Key::ArrowDown)),
    (Action::Left, Button::Key(Key::ArrowLeft)),
    (Action::Right, Button::Key(Key::ArrowRight)),
    (Action::Confirm, Button::Key(Key::Enter)),
    (Action::Back, Button::Key(Key::Escape)),
    (Action::Control, Button::Key(Key::ControlLeft)),
    (Action::Control, Button::Key(Key::ControlRight)),
    (Action::Undo, Button::Key(Key::KeyZ)),
    (Action::Redo, Button::Key(Key::KeyY)),
    (Action::Save, Button::Key(Key::KeyS)),
    (Action::Copy, Button::Key(Key::KeyC)),
    (Action::Paste, Button::Key(Key::KeyV)),
    (Action::BrushDown, Button::Key(Key::BracketLeft)),
    (Action::BrushUp, Button::Key(Key::BracketRight)),
];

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

/// What the left button does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Paint,
    Fill,
    Mark,
    Thing,
    Erase,
    Select,
}

/// A button of the panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Control {
    Tool(Tool),
    Ground(u8),
    /// A named place to mark with, or none to rub a name out.
    Area(Option<u8>),
    NewArea,
    /// A kind of thing, by its place in [`KINDS`].
    Kind(usize),
    BrushDown,
    BrushUp,
    Undo,
    Redo,
    Copy,
    Paste,
    Save,
    Toggle(Layer),
}

/// The kinds of thing the panel offers: a name, a size in cells, and whether it is solid.
pub const KINDS: [(&str, (u32, u32), bool); 6] = [
    ("house", (4, 3), true),
    ("stall", (4, 3), true),
    ("hearth", (7, 5), true),
    ("forge", (6, 5), true),
    ("field", (1, 1), false),
    ("well", (1, 1), true),
];

/// The texts to give the renderer after a sync.
#[derive(Clone, Debug, Default)]
pub struct Texts {
    pub set: Vec<(TextId, TextSpec)>,
    pub removed: Vec<TextId>,
}

impl Texts {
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

fn solid() -> Source {
    Source {
        x: 0.0,
        y: 0.0,
        width: 4.0,
        height: 4.0,
    }
}

fn block(size: (f64, f64), tint: Color) -> Visual {
    Visual::Sprite(Sprite {
        texture: SOLID,
        source: solid(),
        size,
        anchor: (0.0, 0.0),
        tint,
    })
}

fn rgb(colour: [u8; 3], alpha: f32) -> Color {
    let part = |value: u8| f32::from(value) / 255.0;
    // Colours are written as on screen; the renderer works in linear light.
    let linear = |value: u8| engine_core::math::pow(f64::from(part(value)), 2.2) as f32;
    Color::linear(
        linear(colour[0]),
        linear(colour[1]),
        linear(colour[2]),
        alpha,
    )
}

fn cell(column: u32) -> Source {
    Source {
        x: f64::from(column) * 16.0,
        y: 0.0,
        width: 16.0,
        height: 16.0,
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

/// The UI's look, as the Living Minds showcase has it, with smaller words: a tool's panel is
/// dense.
fn theme() -> Theme {
    let words = TextStyle::new(FONT, 15.0, Color::linear(0.9, 0.9, 0.86, 1.0));
    Theme {
        label: TextStyle::new(FONT, 15.0, Color::linear(0.88, 0.88, 0.84, 1.0)),
        button: ButtonLook {
            normal: nine(1),
            hover: nine(2),
            pressed: nine(3),
            disabled: nine(0),
            text: words,
            disabled_text: Color::linear(0.5, 0.5, 0.5, 1.0),
            padding: Insets {
                top: 4.0,
                right: 6.0,
                bottom: 4.0,
                left: 6.0,
            },
        },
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

/// The UI's sheet: five cells, each a flat colour with a lighter 2-texel edge.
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

/// The colours the tints over named places cycle through.
const TINTS: [[u8; 3]; AREA_TINTS as usize] = [
    [255, 255, 255],
    [255, 210, 90],
    [255, 140, 140],
    [150, 220, 255],
    [220, 160, 255],
    [160, 255, 190],
    [255, 180, 220],
    [200, 200, 120],
    [140, 180, 255],
    [255, 160, 90],
    [190, 255, 120],
    [210, 210, 210],
];

/// Loads what the editor draws with: a white texel, the UI's sheet, a plain colour for each
/// of `map`'s grounds, the tints for named places, and the engine's baked font.
pub fn load(gpu: &Gpu, renderer: &mut Renderer, map: &Map) -> Result<(), String> {
    let flat = |colour: [u8; 3], alpha: u8| {
        let mut rgba = Vec::with_capacity(4 * 4 * 4);
        for _ in 0..16 {
            rgba.extend_from_slice(&[colour[0], colour[1], colour[2], alpha]);
        }
        Image::new((4, 4), rgba)
    };
    let mut atlas = AtlasBuilder::default();
    atlas.add(SOLID, flat([255, 255, 255], 255)?);
    atlas.add(SHEET, sheet_image()?);
    for (index, ground) in map.grounds().iter().enumerate() {
        atlas.add(
            TextureId(FIRST_GROUND + index as u32),
            flat(ground_colour(&ground.name, index), 255)?,
        );
    }
    for (index, tint) in TINTS.iter().enumerate() {
        atlas.add(TextureId(FIRST_AREA + index as u32), flat(*tint, 70)?);
    }
    renderer.load_atlas(gpu, &atlas)?;
    let page = Image::decode_png(PAGE)?;
    renderer.add_font(gpu, FONT, Font::parse(METRICS)?, &[page])
}

fn flat_kind(texture: u32, tile: f64) -> TileKind {
    TileKind {
        rank: 0,
        pieces: vec![TileArt {
            frames: vec![FrameImage {
                texture: TextureId(texture),
                texels: (4.0, 4.0),
                size: (tile, tile),
                anchor: (0.0, 0.0),
            }],
            seconds: 0.0,
        }],
    }
}

/// The map editor as a program: an editor, its view, and what is drawn of them.
pub struct App {
    editor: Editor,
    view: ViewPort,
    scene: Scene,
    ui: Ui,
    fonts: Fonts,
    buttons: Vec<(WidgetId, Control)>,
    /// The group the named places' buttons are in, for a place added later.
    places: WidgetId,
    status: [WidgetId; 3],
    tool: Tool,
    ground: u8,
    area: Option<u8>,
    kind: usize,
    /// The revision of the editor's map the scene was last brought up to.
    drawn: Option<u64>,
    grounds: TileLayer,
    areas: TileLayer,
    things: Vec<NodeId>,
    lines: Vec<NodeId>,
    marks: Vec<NodeId>,
    minimap: Vec<NodeId>,
    minimap_frame: Vec<NodeId>,
    /// Where the pointer was last, and which of its buttons are doing what.
    pointer: (f64, f64),
    painting: bool,
    panning: bool,
    select_from: Option<(u32, u32)>,
    selection: Option<Region>,
    moving: Option<usize>,
    /// The map's text, when a save was asked for and the binary hasn't taken it yet.
    to_save: Option<String>,
    said: [String; 3],
}

impl App {
    /// An editor program on `map`, with the paint tool in hand.
    pub fn new(map: Map) -> App {
        let tile = f64::from(map.tile());
        let view = ViewPort::new(VIEWPORT, map.cols(), map.rows(), map.tile());
        let mut scene = Scene::new();
        scene.teleport_view(View::new(view.centre(), view.zoom()));
        // The panel's ground, behind its buttons.
        scene.add(
            Pass::Screen,
            None,
            PANEL_LAYER,
            block(
                (PANEL_WIDTH, VIEWPORT.1),
                Color::linear(0.02, 0.024, 0.034, 0.96),
            ),
            Transform::at(PANEL_X, 0.0),
        );
        let mut fonts = Fonts::new();
        fonts.add(FONT, Font::parse(METRICS).expect("the engine's baked font"));
        let mut ui = Ui::new(
            UiConfig {
                theme: theme(),
                layer: UI_LAYER,
                texts: UI_TEXTS,
                repeat: Repeat::DEFAULT,
                step_seconds: 1.0 / 60.0,
            },
            UiSettings::DEFAULT,
        );
        let full = Rect::new(0.0, 0.0, VIEWPORT.0, VIEWPORT.1);
        ui.set_area(full, full);
        let screen = ui.add_screen(ScreenSpec::default());
        let root = ui.root(screen);
        let column = ui.add(
            root,
            Spec::group()
                .at((0.0, 0.0), (PANEL_X + 14.0, 10.0))
                .size(Length::Px(PANEL_WIDTH - 28.0), Length::Fit)
                .arrange(Arrange::stack(engine_ui::Axis::Vertical, 6.0)),
        );
        let mut buttons = Vec::new();
        let grid = |ui: &mut Ui, title: &str| -> WidgetId {
            ui.add(column, Spec::label(title));
            ui.add(
                column,
                Spec::group()
                    .size(Length::Fill, Length::Fit)
                    .arrange(Arrange::Grid {
                        columns: 3,
                        spacing: (6.0, 6.0),
                    }),
            )
        };
        let tools = grid(&mut ui, "Tool");
        for (name, tool) in [
            ("Paint", Tool::Paint),
            ("Fill", Tool::Fill),
            ("Mark", Tool::Mark),
            ("Thing", Tool::Thing),
            ("Erase", Tool::Erase),
            ("Select", Tool::Select),
        ] {
            buttons.push((ui.add(tools, Spec::button(name)), Control::Tool(tool)));
        }
        let grounds_group = grid(&mut ui, "Ground");
        for (index, ground) in map.grounds().iter().enumerate() {
            buttons.push((
                ui.add(grounds_group, Spec::button(&ground.name)),
                Control::Ground(index as u8),
            ));
        }
        let places = grid(&mut ui, "Named place");
        buttons.push((ui.add(places, Spec::button("(none)")), Control::Area(None)));
        buttons.push((ui.add(places, Spec::button("+ new")), Control::NewArea));
        for (index, area) in map.areas().iter().enumerate() {
            buttons.push((
                ui.add(places, Spec::button(&area.name)),
                Control::Area(Some(index as u8)),
            ));
        }
        let kinds = grid(&mut ui, "Thing");
        for (index, (name, _, _)) in KINDS.iter().enumerate() {
            buttons.push((ui.add(kinds, Spec::button(name)), Control::Kind(index)));
        }
        let edit = grid(&mut ui, "Brush and edit");
        for (name, control) in [
            ("Brush -", Control::BrushDown),
            ("Brush +", Control::BrushUp),
            ("Save", Control::Save),
            ("Undo", Control::Undo),
            ("Redo", Control::Redo),
            ("Copy", Control::Copy),
            ("Paste", Control::Paste),
        ] {
            buttons.push((ui.add(edit, Spec::button(name)), control));
        }
        let layers = grid(&mut ui, "Show or hide");
        for (name, layer) in [
            ("Ground", Layer::Ground),
            ("Places", Layer::Areas),
            ("Things", Layer::Things),
            ("Grid", Layer::Grid),
        ] {
            buttons.push((ui.add(layers, Spec::button(name)), Control::Toggle(layer)));
        }
        let status = [
            ui.add(column, Spec::label("")),
            ui.add(column, Spec::label("")),
            ui.add(column, Spec::label("")),
        ];
        ui.open(screen);

        // The ground and the named places' tints, each a tile layer of flat colours.
        let ground_kinds: Vec<TileKind> = (0..map.grounds().len())
            .map(|index| flat_kind(FIRST_GROUND + index as u32, tile))
            .collect();
        let grounds = TileLayer::new(
            TileGrid::new(map.cols(), map.rows(), 0),
            ground_kinds,
            tile,
            (0.0, 0.0),
            GROUND_LAYER,
        )
        .expect("a ground layer of the map's grounds");
        let tint_kinds: Vec<TileKind> = (0..AREA_TINTS)
            .map(|index| flat_kind(FIRST_AREA + index, tile))
            .collect();
        let areas = TileLayer::new(
            TileGrid::new(map.cols(), map.rows(), EMPTY),
            tint_kinds,
            tile,
            (0.0, 0.0),
            AREAS_LAYER,
        )
        .expect("a layer of tints");
        App {
            editor: Editor::new(map),
            view,
            scene,
            ui,
            fonts,
            buttons,
            places,
            status,
            tool: Tool::Paint,
            ground: 0,
            area: None,
            kind: 0,
            drawn: None,
            grounds,
            areas,
            things: Vec::new(),
            lines: Vec::new(),
            marks: Vec::new(),
            minimap: Vec::new(),
            minimap_frame: Vec::new(),
            pointer: (0.0, 0.0),
            painting: false,
            panning: false,
            select_from: None,
            selection: None,
            moving: None,
            to_save: None,
            said: [String::new(), String::new(), String::new()],
        }
    }

    pub fn editor(&self) -> &Editor {
        &self.editor
    }

    pub fn view(&self) -> &ViewPort {
        &self.view
    }

    pub fn scene(&self) -> &Scene {
        &self.scene
    }

    pub fn tool(&self) -> Tool {
        self.tool
    }

    /// The region dragged out with the select tool, if there is one.
    pub fn selection(&self) -> Option<Region> {
        self.selection
    }

    /// The three lines of status, as shown.
    pub fn status(&self) -> &[String; 3] {
        &self.said
    }

    /// The map's text, if a save was asked for since this was last called: the binary writes it
    /// to the file.
    pub fn take_save(&mut self) -> Option<String> {
        self.to_save.take()
    }

    /// The middle of a panel button, to click it by.
    pub fn button_centre(&self, control: Control) -> Option<(f64, f64)> {
        let (widget, _) = self.buttons.iter().find(|(_, held)| *held == control)?;
        let rect = self.ui.rect(*widget);
        Some((rect.x + rect.width / 2.0, rect.y + rect.height / 2.0))
    }

    /// The point of the window at the middle of a cell.
    pub fn cell_centre(&self, x: u32, y: u32) -> (f64, f64) {
        let tile = f64::from(self.editor.map().tile());
        let (cx, cy) = self.view.centre();
        (
            ((f64::from(x) + 0.5) * tile - cx) * self.view.zoom() + VIEWPORT.0 / 2.0,
            ((f64::from(y) + 0.5) * tile - cy) * self.view.zoom() + VIEWPORT.1 / 2.0,
        )
    }

    /// The point of the window at a cell of the minimap's own grid of map cells.
    pub fn minimap_point(&self, x: u32, y: u32) -> (f64, f64) {
        let scale = MINIMAP_WIDTH / f64::from(self.editor.map().cols());
        (
            MINIMAP_AT.0 + (f64::from(x) + 0.5) * scale,
            MINIMAP_AT.1 + (f64::from(y) + 0.5) * scale,
        )
    }

    fn over_panel(point: (f64, f64)) -> bool {
        point.0 >= PANEL_X
    }

    /// Does what a panel button asks.
    pub fn act(&mut self, control: Control) {
        match control {
            Control::Tool(tool) => self.tool = tool,
            Control::Ground(ground) => {
                self.ground = ground;
                self.tool = Tool::Paint;
            }
            Control::Area(area) => {
                self.area = area;
                self.tool = Tool::Mark;
            }
            Control::NewArea => {
                // Named by number: the engine's UI has no text entry on this panel yet.
                let name = (1u32..)
                    .map(|number| format!("place_{number}"))
                    .find(|name| self.editor.map().area_named(name).is_none())
                    .expect("a number is free");
                self.editor.begin();
                if let Ok(area) = self.editor.add_area(&name) {
                    let widget = self.ui.add(self.places, Spec::button(&name));
                    self.buttons.push((widget, Control::Area(Some(area))));
                    self.area = Some(area);
                    self.tool = Tool::Mark;
                }
            }
            Control::Kind(kind) => {
                self.kind = kind.min(KINDS.len() - 1);
                self.tool = Tool::Thing;
            }
            Control::BrushDown => {
                let _ = self.editor.set_brush(self.editor.brush().saturating_sub(1));
            }
            Control::BrushUp => {
                let _ = self.editor.set_brush(self.editor.brush() + 1);
            }
            Control::Undo => {
                self.editor.undo();
            }
            Control::Redo => {
                self.editor.redo();
            }
            Control::Copy => {
                if let Some(region) = self.selection {
                    self.editor.copy(region);
                }
            }
            Control::Paste => {
                // At the cell under the pointer, when the pointer is over the map.
                if !Self::over_panel(self.pointer)
                    && let Some((x, y)) = self.view.cell_at(self.pointer)
                {
                    self.editor.begin();
                    self.editor.paste(x, y);
                }
            }
            Control::Save => self.to_save = Some(self.editor.save()),
            Control::Toggle(layer) => self.editor.toggle(layer),
        }
    }

    /// The tool in hand, used on a cell: `pressed` on the step the button went down.
    fn use_tool(&mut self, cell: (u32, u32), pressed: bool) {
        let (x, y) = cell;
        match self.tool {
            Tool::Paint => self.editor.paint(x, y, self.ground),
            Tool::Mark => self.editor.mark(x, y, self.area),
            Tool::Fill if pressed => self.editor.fill(x, y, self.ground),
            Tool::Erase if pressed => {
                if let Some(thing) = self.editor.thing_at(x, y) {
                    self.editor.delete_thing(thing);
                }
            }
            Tool::Thing if pressed => match self.editor.thing_at(x, y) {
                Some(thing) => self.moving = Some(thing),
                None => {
                    let (kind, size, solid) = KINDS[self.kind];
                    let _ = self.editor.place(kind, (x, y), size, solid);
                }
            },
            Tool::Select => {
                let from = *self.select_from.get_or_insert(cell);
                let (left, top) = (from.0.min(x), from.1.min(y));
                self.selection = Some(Region {
                    x: left,
                    y: top,
                    cols: from.0.max(x) - left + 1,
                    rows: from.1.max(y) - top + 1,
                });
            }
            _ => {}
        }
    }

    /// One step: the panel takes the input, then the map does.
    pub fn step(&mut self, input: &InputFrame<Action>) {
        self.scene.begin_step();
        for event in self.ui.step(input, &BINDINGS, &self.fonts) {
            if let UiEvent::Activated(widget) = event
                && let Some(&(_, control)) =
                    self.buttons.iter().find(|(button, _)| *button == widget)
            {
                self.act(control);
            }
        }
        // The keys.
        if input.presses(Action::BrushDown) > 0 {
            self.act(Control::BrushDown);
        }
        if input.presses(Action::BrushUp) > 0 {
            self.act(Control::BrushUp);
        }
        if input.held(Action::Control) {
            for (action, control) in [
                (Action::Undo, Control::Undo),
                (Action::Redo, Control::Redo),
                (Action::Copy, Control::Copy),
                (Action::Paste, Control::Paste),
                (Action::Save, Control::Save),
            ] {
                if input.presses(action) > 0 {
                    self.act(control);
                }
            }
        }
        // The pointer: where it is, and how far it moved.
        let mut before = self.pointer;
        if let Some(pointer) = input.pointers().first() {
            self.pointer = (pointer.x, pointer.y);
        }
        for press in input.pointer_presses() {
            let at = (press.x, press.y);
            self.pointer = at;
            match (press.button, press.down) {
                (MouseButton::Left, true) if !Self::over_panel(at) => {
                    self.painting = true;
                    self.select_from = None;
                    self.editor.begin();
                    if let Some(cell) = self.view.cell_at(at) {
                        self.use_tool(cell, true);
                    }
                }
                (MouseButton::Left, true) => {
                    // A click on the minimap moves the view there.
                    let mini = self.view.minimap(MINIMAP_WIDTH);
                    let (x, y) = (at.0 - MINIMAP_AT.0, at.1 - MINIMAP_AT.1);
                    if x >= 0.0 && y >= 0.0 && x < mini.width && y < mini.height {
                        self.view.minimap_click(MINIMAP_WIDTH, (x, y));
                    }
                }
                (MouseButton::Left, false) => {
                    if let (Some(thing), Some(cell)) = (self.moving.take(), self.view.cell_at(at)) {
                        self.editor.move_thing(thing, cell);
                    }
                    self.painting = false;
                }
                (MouseButton::Right | MouseButton::Middle, down) => {
                    self.panning = down && !Self::over_panel(at);
                    // The drag is counted from where the button went down.
                    before = at;
                }
                _ => {}
            }
        }
        if self.panning {
            self.view
                .drag((self.pointer.0 - before.0, self.pointer.1 - before.1));
        }
        if self.painting
            && !Self::over_panel(self.pointer)
            && let Some(cell) = self.view.cell_at(self.pointer)
        {
            self.use_tool(cell, false);
        }
        // The wheel zooms about the pointer: a notch toward the user draws back.
        let (_, wheel) = input.wheel();
        if wheel != 0.0 && !Self::over_panel(self.pointer) {
            self.view
                .zoom_about(engine_core::math::pow(1.15, -wheel / 40.0), self.pointer);
        }
    }

    /// Brings the scene up to date with the editor and the view, and gives the texts that
    /// changed.
    pub fn sync(&mut self) -> Texts {
        self.scene
            .teleport_view(View::new(self.view.centre(), self.view.zoom()));
        let tile = f64::from(self.editor.map().tile());
        let revision = self.editor.revision();
        if self.drawn != Some(revision) {
            self.drawn = Some(revision);
            self.mirror();
        }
        // The cells in view, as a rectangle of the world, with a chunk to spare.
        let shown = self.view.cells_in_view();
        let view = Source {
            x: f64::from(shown.x) * tile,
            y: f64::from(shown.y) * tile,
            width: f64::from(shown.cols) * tile,
            height: f64::from(shown.rows) * tile,
        };
        if self.editor.shows(Layer::Ground) {
            self.grounds.sync(&mut self.scene, view, 0.0);
        } else {
            self.grounds.clear(&mut self.scene);
        }
        if self.editor.shows(Layer::Areas) {
            self.areas.sync(&mut self.scene, view, 0.0);
        } else {
            self.areas.clear(&mut self.scene);
        }
        let things = self.editor.shows(Layer::Things);
        for &node in &self.things {
            self.scene.set_visible(node, things);
        }
        self.draw_lines(shown, tile);
        self.draw_marks(tile);
        self.draw_minimap_frame();
        // The status.
        let map = self.editor.map();
        let under = match self
            .view
            .cell_at(self.pointer)
            .filter(|_| !Self::over_panel(self.pointer))
        {
            None => "pointer off the map".to_owned(),
            Some((x, y)) => {
                let ground = map.ground_at(x, y).map_or("?".to_owned(), |ground| {
                    let ground = &map.grounds()[usize::from(ground)];
                    if ground.see_through {
                        ground.name.clone()
                    } else {
                        format!("{}, can't be seen through", ground.name)
                    }
                });
                let place = map
                    .area_at(x, y)
                    .map_or("no place", |area| &map.areas()[usize::from(area)].name);
                let thing = map.thing_at(x, y).map_or(String::new(), |index| {
                    let thing = &map.things()[index];
                    match thing.inside {
                        None => format!(", {}", thing.name),
                        Some(door) if thing.door_cell() == Some((x, y)) => {
                            format!(", {}, inside, door {}", thing.name, door.side.name())
                        }
                        Some(_) => format!(", {}, inside", thing.name),
                    }
                });
                format!("cell {x}, {y}: {ground}, {place}{thing}")
            }
        };
        let holding = match self.tool {
            Tool::Paint | Tool::Fill => map.grounds()[usize::from(self.ground)].name.clone(),
            Tool::Mark => self.area.map_or("(none)".to_owned(), |area| {
                map.areas()[usize::from(area)].name.clone()
            }),
            Tool::Thing => KINDS[self.kind].0.to_owned(),
            Tool::Erase => "a thing".to_owned(),
            Tool::Select => self.selection.map_or("drag a region".to_owned(), |region| {
                format!("{} by {}", region.cols, region.rows)
            }),
        };
        let lines = [
            format!("{:?}: {holding}; brush {}", self.tool, self.editor.brush()),
            under,
            format!(
                "{} by {} cells, zoom {:.2}; {}",
                map.cols(),
                map.rows(),
                self.view.zoom(),
                if self.editor.changed() {
                    "changed"
                } else {
                    "saved"
                }
            ),
        ];
        for (at, line) in lines.into_iter().enumerate() {
            if self.said[at] != line {
                self.ui.set_text(self.status[at], &line);
                self.said[at] = line;
            }
        }
        let changes = self.ui.sync(&mut self.scene, &self.fonts);
        Texts {
            set: changes.set,
            removed: changes.removed,
        }
    }

    /// Brings the two tile layers, the things and the minimap up to the editor's map.
    fn mirror(&mut self) {
        let map = self.editor.map();
        let tile = f64::from(map.tile());
        for y in 0..map.rows() {
            for x in 0..map.cols() {
                let ground = map.ground_at(x, y).unwrap_or(0);
                if self.grounds.grid().get(x, y) != Some(ground) {
                    self.grounds.set(x, y, ground);
                }
                let tint = map
                    .area_at(x, y)
                    .map_or(EMPTY, |area| area % AREA_TINTS as u8);
                if self.areas.grid().get(x, y) != Some(tint) {
                    self.areas.set(x, y, tint);
                }
            }
        }
        for node in self.things.drain(..) {
            self.scene.remove(node);
        }
        for thing in map.things() {
            let colour = if thing.solid {
                [92, 60, 44]
            } else {
                [170, 130, 100]
            };
            let node = self.scene.add(
                Pass::World,
                None,
                THINGS_LAYER,
                block(
                    (
                        f64::from(thing.size.0) * tile,
                        f64::from(thing.size.1) * tile,
                    ),
                    rgb(colour, 0.92),
                ),
                Transform::at(f64::from(thing.at.0) * tile, f64::from(thing.at.1) * tile),
            );
            self.things.push(node);
        }
        // The minimap: a block for every eight cells each way, in the colour of its first.
        for node in self.minimap.drain(..) {
            self.scene.remove(node);
        }
        let scale = MINIMAP_WIDTH / f64::from(map.cols());
        let side = scale * f64::from(MINIMAP_CELLS);
        for y in (0..map.rows()).step_by(MINIMAP_CELLS as usize) {
            for x in (0..map.cols()).step_by(MINIMAP_CELLS as usize) {
                let ground = usize::from(map.ground_at(x, y).unwrap_or(0));
                let colour = if map.thing_at(x, y).is_some() {
                    [92, 60, 44]
                } else {
                    ground_colour(&map.grounds()[ground].name, ground)
                };
                let node = self.scene.add(
                    Pass::Screen,
                    None,
                    MINIMAP_LAYER,
                    block((side, side), rgb(colour, 1.0)),
                    Transform::at(
                        MINIMAP_AT.0 + f64::from(x) * scale,
                        MINIMAP_AT.1 + f64::from(y) * scale,
                    ),
                );
                self.minimap.push(node);
            }
        }
    }

    /// Sets a pool of sprite nodes on a layer to these rectangles, adding and hiding as needed.
    fn rects(
        scene: &mut Scene,
        pool: &mut Vec<NodeId>,
        pass: Pass,
        layer: i32,
        tint: Color,
        rects: &[(f64, f64, f64, f64)],
    ) {
        while pool.len() < rects.len() {
            pool.push(scene.add(
                pass,
                None,
                layer,
                block((0.0, 0.0), tint),
                Transform::IDENTITY,
            ));
        }
        for (at, &node) in pool.iter().enumerate() {
            match rects.get(at) {
                Some(&(x, y, width, height)) => {
                    scene.set_visual(node, block((width, height), tint));
                    scene.teleport(node, Transform::at(x, y));
                    scene.set_visible(node, true);
                }
                None => {
                    scene.set_visible(node, false);
                }
            }
        }
    }

    /// The lines between the cells in view, where the grid shows and the cells are big enough.
    fn draw_lines(&mut self, shown: Region, tile: f64) {
        let mut rects = Vec::new();
        if self.editor.shows(Layer::Grid) && self.view.zoom() >= 0.5 {
            let thick = 1.0 / self.view.zoom();
            let (left, top) = (f64::from(shown.x) * tile, f64::from(shown.y) * tile);
            let (wide, tall) = (f64::from(shown.cols) * tile, f64::from(shown.rows) * tile);
            for column in 0..=shown.cols {
                rects.push((left + f64::from(column) * tile, top, thick, tall));
            }
            for row in 0..=shown.rows {
                rects.push((left, top + f64::from(row) * tile, wide, thick));
            }
        }
        Self::rects(
            &mut self.scene,
            &mut self.lines,
            Pass::World,
            GRID_LAYER,
            Color::linear(0.0, 0.0, 0.0, 0.22),
            &rects,
        );
    }

    /// The edge of a rectangle of the world, as four thin rectangles.
    fn edge(
        rects: &mut Vec<(f64, f64, f64, f64)>,
        x: f64,
        y: f64,
        wide: f64,
        tall: f64,
        thick: f64,
    ) {
        rects.push((x, y, wide, thick));
        rects.push((x, y + tall - thick, wide, thick));
        rects.push((x, y, thick, tall));
        rects.push((x + wide - thick, y, thick, tall));
    }

    /// The brush's outline under the pointer, and the selected region's.
    fn draw_marks(&mut self, tile: f64) {
        let mut rects = Vec::new();
        let thick = 2.0 / self.view.zoom();
        if !Self::over_panel(self.pointer)
            && let Some((x, y)) = self.view.cell_at(self.pointer)
        {
            let brush = match self.tool {
                Tool::Paint | Tool::Mark => self.editor.brush(),
                _ => 1,
            };
            let back = f64::from((brush - 1) / 2);
            Self::edge(
                &mut rects,
                (f64::from(x) - back) * tile,
                (f64::from(y) - back) * tile,
                f64::from(brush) * tile,
                f64::from(brush) * tile,
                thick,
            );
        }
        if let Some(region) = self.selection {
            Self::edge(
                &mut rects,
                f64::from(region.x) * tile,
                f64::from(region.y) * tile,
                f64::from(region.cols) * tile,
                f64::from(region.rows) * tile,
                thick,
            );
        }
        Self::rects(
            &mut self.scene,
            &mut self.marks,
            Pass::World,
            MARKS_LAYER,
            Color::linear(1.0, 0.95, 0.6, 0.95),
            &rects,
        );
    }

    /// The part of the map in view, edged on the minimap.
    fn draw_minimap_frame(&mut self) {
        let frame = self.view.minimap_frame(MINIMAP_WIDTH);
        let mini = self.view.minimap(MINIMAP_WIDTH);
        // Kept inside the minimap, so a far zoom doesn't draw over the panel.
        let left = frame.x.max(0.0);
        let top = frame.y.max(0.0);
        let right = (frame.x + frame.width).min(mini.width);
        let bottom = (frame.y + frame.height).min(mini.height);
        let mut rects = Vec::new();
        if right > left && bottom > top {
            Self::edge(
                &mut rects,
                MINIMAP_AT.0 + left,
                MINIMAP_AT.1 + top,
                right - left,
                bottom - top,
                2.0,
            );
        }
        Self::rects(
            &mut self.scene,
            &mut self.minimap_frame,
            Pass::Screen,
            MINIMAP_LAYER + 1,
            Color::linear(1.0, 1.0, 1.0, 0.95),
            &rects,
        );
    }
}
