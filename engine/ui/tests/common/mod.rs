//! Shared by the UI tests: a theme over one small atlas, the baked Noto Sans, bindings, and
//! scripted input.
#![allow(dead_code)]

use engine_platform::input::{
    ActionMap, Button, InputEvent, InputFrame, Key, MouseButton, PadButton, PadSlot, PointerKind,
};
use engine_platform::viewport::Insets;
use engine_render::color::Color;
use engine_render::scene::{Rect as Source, TextureId};
use engine_render::text::{Font, FontId};
use engine_ui::{
    ButtonLook, ChoiceLook, Fonts, NineSlice, Rect, Repeat, SliderLook, SpriteStyle, TextStyle,
    Theme, ToggleLook, Ui, UiBindings, UiConfig, UiSettings,
};

pub const METRICS: &str = include_str!("../../../../assets/fonts/noto-sans.msdf.txt");
pub const PAGE: &[u8] = include_bytes!("../../../../assets/fonts/noto-sans-0.msdf.png");
pub const NOTO: FontId = FontId(1);
/// The UI's one atlas image: a 4x4 grid of 16x16 cells, each with a gutter (see
/// [`atlas_image`]).
pub const ATLAS: TextureId = TextureId(40);
pub const VIEW: Rect = Rect::new(0.0, 0.0, 320.0, 180.0);

/// Each cell's slot in the atlas: the cell and a one-texel gutter on every side.
const SLOT: u32 = 18;

pub fn fonts() -> Fonts {
    let mut fonts = Fonts::new();
    fonts.add(NOTO, Font::parse(METRICS).unwrap());
    fonts
}

/// Cell `(col, row)` of the atlas, 16 texels square, one texel inside its slot.
pub fn cell(col: u32, row: u32) -> Source {
    Source {
        x: (col * SLOT + 1) as f64,
        y: (row * SLOT + 1) as f64,
        width: 16.0,
        height: 16.0,
    }
}

fn nine(col: u32, row: u32, tint: Color) -> NineSlice {
    NineSlice {
        texture: ATLAS,
        source: cell(col, row),
        border: Insets::all(4.0),
        scale: 1.0,
        tint,
    }
}

pub fn sprite(col: u32, row: u32) -> SpriteStyle {
    SpriteStyle {
        texture: ATLAS,
        source: cell(col, row),
        tint: Color::WHITE,
    }
}

/// The atlas: each cell a flat colour with a 4-texel darker border, so nine-slices show their
/// corners. Cells: (0,0) panel, (1,0) button, (2,0) hover, (3,0) pressed, (0,1) disabled,
/// (1,1) ring, (2,1) toggle off, (3,1) toggle on, (0,2) track, (1,2) fill, (2,2) knob, (3,2)
/// arrow left, (0,3) arrow right, (1,3) dim.
///
/// Each cell sits in an 18x18 slot whose one-texel border repeats the cell's edge texels (a
/// gutter), so smooth sampling at a cell's edge reads the cell's own colour, not the next
/// cell's (`DECISIONS.md`, 2026-11-12, "Track G, M2's demo: bleed between packed pieces"). The
/// cells' own texels are as they were when the cells touched in a 64x64 image.
pub fn atlas_image() -> (u32, u32, Vec<u8>) {
    let colors: [[u8; 3]; 14] = [
        [40, 44, 60],
        [70, 90, 140],
        [90, 120, 180],
        [50, 60, 100],
        [60, 60, 60],
        [250, 210, 80],
        [80, 80, 80],
        [80, 200, 120],
        [30, 30, 40],
        [200, 120, 60],
        [230, 230, 230],
        [180, 180, 200],
        [180, 180, 200],
        [0, 0, 0],
    ];
    let (w, h) = (4 * SLOT, 4 * SLOT);
    let mut rgba = vec![0u8; (w * h * 4) as usize];
    for (i, c) in colors.iter().enumerate() {
        let (sx, sy) = ((i % 4) as u32 * SLOT, (i / 4) as u32 * SLOT);
        for y in 0..SLOT {
            for x in 0..SLOT {
                // The cell's texel under this one: itself inside, its nearest edge in the gutter.
                let (cx, cy) = (x.clamp(1, 16) - 1, y.clamp(1, 16) - 1);
                let edge = cx < 4 || cy < 4 || cx >= 12 || cy >= 12;
                let k = if edge { 2 } else { 1 };
                let at = (((sy + y) * w + sx + x) * 4) as usize;
                rgba[at] = c[0] / k;
                rgba[at + 1] = c[1] / k;
                rgba[at + 2] = c[2] / k;
                rgba[at + 3] = if i == 13 { 160 } else { 255 };
            }
        }
    }
    (w, h, rgba)
}

pub fn text(size: f32) -> TextStyle {
    TextStyle::new(NOTO, size, Color::WHITE)
}

pub fn theme() -> Theme {
    Theme {
        label: text(12.0),
        button: ButtonLook {
            normal: nine(1, 0, Color::WHITE),
            hover: nine(2, 0, Color::WHITE),
            pressed: nine(3, 0, Color::WHITE),
            disabled: nine(0, 1, Color::WHITE),
            text: text(12.0),
            disabled_text: Color::linear(0.5, 0.5, 0.5, 1.0),
            padding: Insets {
                top: 4.0,
                right: 8.0,
                bottom: 4.0,
                left: 8.0,
            },
        },
        toggle: ToggleLook {
            off: sprite(2, 1),
            on: sprite(3, 1),
            box_size: 12.0,
            gap: 4.0,
            text: text(12.0),
        },
        slider: SliderLook {
            track: nine(0, 2, Color::WHITE),
            fill: nine(1, 2, Color::WHITE),
            knob: sprite(2, 2),
            width: 100.0,
            height: 6.0,
            knob_size: 12.0,
        },
        choice: ChoiceLook {
            left: sprite(3, 2),
            right: sprite(0, 3),
            arrow_size: 10.0,
            gap: 4.0,
            text: text(12.0),
        },
        focus_ring: nine(1, 1, Color::WHITE),
        ring_margin: 2.0,
        ring_steps: 4,
        drag_cancel: 8.0,
    }
}

pub fn panel_look() -> NineSlice {
    nine(0, 0, Color::WHITE)
}

pub fn dim() -> SpriteStyle {
    sprite(1, 3)
}

pub fn ui_with(settings: UiSettings) -> Ui {
    let mut ui = Ui::new(
        UiConfig {
            theme: theme(),
            layer: 100,
            texts: 1000..1100,
            repeat: Repeat::DEFAULT,
            step_seconds: 1.0 / 60.0,
        },
        settings,
    );
    ui.set_area(VIEW, VIEW);
    ui
}

pub fn ui() -> Ui {
    ui_with(UiSettings::DEFAULT)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Action {
    Up,
    Down,
    Left,
    Right,
    Confirm,
    Back,
    Next,
    Previous,
}

pub const BINDINGS: UiBindings<Action> = UiBindings {
    up: Action::Up,
    down: Action::Down,
    left: Action::Left,
    right: Action::Right,
    confirm: Action::Confirm,
    back: Action::Back,
    next: Some(Action::Next),
    previous: Some(Action::Previous),
};

/// Arrow keys and the pad's d-pad, Enter or south to confirm, Escape or east to go back, Tab
/// and Q for next and previous.
pub fn map() -> ActionMap<Action> {
    let mut map = ActionMap::new();
    let pad = |b| Button::Pad(PadSlot::Any, b);
    for (action, key, button) in [
        (Action::Up, Key::ArrowUp, PadButton::DPadUp),
        (Action::Down, Key::ArrowDown, PadButton::DPadDown),
        (Action::Left, Key::ArrowLeft, PadButton::DPadLeft),
        (Action::Right, Key::ArrowRight, PadButton::DPadRight),
        (Action::Confirm, Key::Enter, PadButton::South),
        (Action::Back, Key::Escape, PadButton::East),
    ] {
        map.bind_button(action, Button::Key(key));
        map.bind_button(action, pad(button));
    }
    map.bind_button(Action::Next, Button::Key(Key::Tab));
    map.bind_button(Action::Previous, Button::Key(Key::KeyQ));
    map
}

/// A key tap (down and up within one step).
pub fn tap(key: Key) -> [InputEvent; 2] {
    [
        InputEvent::KeyDown { key, repeat: false },
        InputEvent::KeyUp { key },
    ]
}

pub fn mouse_move(x: f64, y: f64) -> InputEvent {
    InputEvent::PointerMoved {
        id: 0,
        kind: PointerKind::Mouse,
        x,
        y,
    }
}

pub fn mouse_down(x: f64, y: f64) -> InputEvent {
    InputEvent::PointerDown {
        id: 0,
        kind: PointerKind::Mouse,
        button: MouseButton::Left,
        x,
        y,
    }
}

pub fn mouse_up(x: f64, y: f64) -> InputEvent {
    InputEvent::PointerUp {
        id: 0,
        kind: PointerKind::Mouse,
        button: MouseButton::Left,
        x,
        y,
    }
}

pub fn touch_down(id: u64, x: f64, y: f64) -> InputEvent {
    InputEvent::PointerDown {
        id,
        kind: PointerKind::Touch,
        button: MouseButton::Left,
        x,
        y,
    }
}

pub fn touch_move(id: u64, x: f64, y: f64) -> InputEvent {
    InputEvent::PointerMoved {
        id,
        kind: PointerKind::Touch,
        x,
        y,
    }
}

/// A lifted finger: released, then gone (as the host reports it).
pub fn touch_up(id: u64, x: f64, y: f64) -> [InputEvent; 2] {
    [
        InputEvent::PointerUp {
            id,
            kind: PointerKind::Touch,
            button: MouseButton::Left,
            x,
            y,
        },
        InputEvent::PointerGone { id },
    ]
}

/// Feeds one step's events and steps the UI, returning its events.
pub fn step(
    ui: &mut Ui,
    map: &mut ActionMap<Action>,
    fonts: &Fonts,
    events: &[InputEvent],
) -> Vec<engine_ui::UiEvent> {
    for &e in events {
        map.handle(e);
    }
    let frame: InputFrame<Action> = map.take_step();
    ui.step(&frame, &BINDINGS, fonts)
}

pub fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

pub fn rect_close(a: Rect, b: Rect) -> bool {
    close(a.x, b.x) && close(a.y, b.y) && close(a.width, b.width) && close(a.height, b.height)
}

/// The sample menu for recorded draws and pixels: a centred panel with a title, a wrapped
/// paragraph, two buttons (the second disabled), a toggle, a slider and a choice.
pub fn sample_menu(ui: &mut Ui) -> Vec<engine_ui::WidgetId> {
    use engine_ui::{Arrange, Axis, Length, ScreenSpec, Spec, TextAlign};
    let screen = ui.add_screen(ScreenSpec::default());
    let panel = ui.add(
        ui.root(screen),
        Spec::panel(panel_look())
            .at((0.5, 0.5), (0.0, 0.0))
            .size(Length::Px(220.0), Length::Fit)
            .padding(Insets::all(8.0))
            .arrange(Arrange::stack(Axis::Vertical, 4.0)),
    );
    let ids = vec![
        ui.add(
            panel,
            Spec::label("Harvest 1621").text_layout(TextAlign::Center, false),
        ),
        ui.add(
            panel,
            Spec::label("The long summer is over; the stores must last the winter.")
                .text_layout(TextAlign::Left, true),
        ),
        ui.add(panel, Spec::button("Continue")),
        ui.add(panel, Spec::button("Load").disabled()),
        ui.add(panel, Spec::toggle("Subtitles", true)),
        ui.add(panel, Spec::slider(0.6, 0.0, 1.0, 0.1)),
        ui.add(panel, Spec::choice(&["Low", "Medium", "High"], 1)),
    ];
    ui.open(screen);
    ids
}

// On-screen touch controls (track G, M2).

pub const MOVE: u32 = 1;
pub const FIRE: u32 = 7;
pub const JUMP: u32 = 8;
pub const LOOK: u32 = 9;

/// The controls' look over the test atlas: the panel cell as the stick's base, the slider's
/// knob as its knob (half the base's width), the button cells for buttons, and the left arrow
/// as Fire's icon (half the button's side).
pub fn touch_look() -> engine_ui::touch::TouchLook {
    engine_ui::touch::TouchLook {
        stick_base: sprite(0, 0),
        stick_knob: sprite(2, 2),
        knob_scale: 0.5,
        button: sprite(1, 0),
        button_pressed: sprite(3, 0),
        icons: vec![(FIRE, sprite(3, 2))],
        icon_scale: 0.5,
    }
}

/// A floating stick over the left half, resting 10 points in from the bottom-left corner
/// (radius 20); Fire and Jump, 30 points square, 10 and 50 points in from the bottom-right
/// corner; and a look zone over the right half. Sized for the tests' 320x180 view, so each is
/// marked occasional (under the 44 point floor for frequent controls).
pub fn touch_layout() -> engine_platform::input::touch::TouchLayout {
    use engine_platform::input::touch::{
        ButtonSpec, LookSpec, Place, Span, StickSpec, TouchLayout,
    };
    TouchLayout::new()
        .stick(
            StickSpec::floating(
                MOVE,
                Span::new(0.0, 0.0, 0.5, 1.0),
                Place::new((0.0, 1.0), (10.0, -10.0)),
                20.0,
            )
            .occasional(),
        )
        .button(
            ButtonSpec::new(FIRE, Place::new((1.0, 1.0), (-10.0, -10.0)), (30.0, 30.0))
                .occasional(),
        )
        .button(
            ButtonSpec::new(JUMP, Place::new((1.0, 1.0), (-50.0, -10.0)), (30.0, 30.0))
                .occasional(),
        )
        .look(LookSpec::new(LOOK, Span::new(0.5, 0.0, 1.0, 1.0)))
}

/// [`touch_layout`] as the current layout ("play") over `view` with its `safe` part.
pub fn touch_controls(
    view: engine_platform::input::touch::Area,
    safe: engine_platform::input::touch::Area,
) -> engine_platform::input::touch::TouchControls {
    use engine_platform::input::touch::{TouchConfig, TouchControls};
    let mut controls = TouchControls::new(TouchConfig::new(1.0 / 60.0));
    controls.set_view(view, safe);
    controls.add_layout("play", touch_layout());
    controls.set_layout("play");
    controls
}

/// The sample controls drawn (on layer 50) over a `size` view with its `safe` part, mid-play:
/// the stick held and pushed up and right past its radius, and Fire pressed. Also gives Fire's
/// centre, a pixel that must not be background.
pub fn touch_scene(
    size: (u32, u32),
    safe: engine_platform::input::touch::Area,
) -> (engine_render::scene::Scene, (f64, f64)) {
    use engine_platform::input::touch::Area;
    let (width, height) = (size.0 as f64, size.1 as f64);
    let mut controls = touch_controls(Area::new(0.0, 0.0, width, height), safe);
    let fire = controls
        .area(1)
        .expect("Fire is the layout's second control")
        .center();
    let mut map = map();
    let thumb = (safe.x + 60.0, height - 80.0);
    for event in [
        touch_down(1, thumb.0, thumb.1),
        touch_move(1, thumb.0 + 40.0, thumb.1 - 40.0),
        touch_down(2, fire.0, fire.1),
    ] {
        controls.feed(event, &mut map);
    }
    // Long enough for every fade to finish: the held stick and the buttons at full.
    for _ in 0..60 {
        controls.step();
    }
    let mut scene = engine_render::scene::Scene::new();
    untoned(&mut scene);
    let mut draw = engine_ui::touch::TouchDraw::new(touch_look(), 50);
    scene.begin_step();
    draw.sync(&mut scene, &controls);
    (scene, fire)
}

/// Turns the scene's finish's tone map and dither off, as engine-render's own tests do for
/// scenes that test other features (`docs/spec/render.md`, "Final pass"). With the default
/// finish the world's clear colour goes through the final pass, tone mapped and dithered, so
/// the background is not the colour the tests clear to (on lavapipe, (19, 23, 31) for
/// (20, 24, 32)). The screen pass, where the UI draws, is untouched either way.
pub fn untoned(scene: &mut engine_render::scene::Scene) {
    use engine_render::finish::Finish;
    let finish = Finish {
        tone_map: false,
        dither: false,
        ..Finish::DEFAULT
    };
    scene.teleport_finish(finish).unwrap();
}

/// The controls' edit screen's look over the test atlas: the panel, and the focus ring's cell
/// as the frame over the selected control.
pub fn edit_look() -> engine_ui::touch::EditLook {
    engine_ui::touch::EditLook {
        panel: panel_look(),
        selected: sprite(1, 1),
        width: 200.0,
        spacing: 4.0,
        padding: Insets::all(6.0),
    }
}

pub const EDIT_TEXT: engine_ui::touch::EditText<'static> = engine_ui::touch::EditText {
    title: "Controls",
    size: "Size",
    opacity: "Opacity",
    mirror: "Left-handed",
    reset: "Reset",
    done: "Done",
};

/// An RGBA image of the atlas, for the renderer.
pub fn atlas_rgba() -> engine_render::image::Image {
    let (w, h, rgba) = atlas_image();
    engine_render::image::Image::new((w, h), rgba).unwrap()
}

/// The loading screen's look over the test atlas.
pub fn loading_look() -> engine_ui::loading::LoadingLook {
    engine_ui::loading::LoadingLook {
        backdrop: dim(),
        track: panel_look(),
        fill: theme().slider.fill,
        bar: (200.0, 12.0),
        spacing: 8.0,
        padding: Insets::all(12.0),
    }
}
