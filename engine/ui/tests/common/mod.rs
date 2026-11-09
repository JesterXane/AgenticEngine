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
/// The UI's one atlas image: a 4x4 grid of 16x16 cells (see [`atlas_image`]).
pub const ATLAS: TextureId = TextureId(40);
pub const VIEW: Rect = Rect::new(0.0, 0.0, 320.0, 180.0);

pub fn fonts() -> Fonts {
    let mut fonts = Fonts::new();
    fonts.add(NOTO, Font::parse(METRICS).unwrap());
    fonts
}

/// Cell `(col, row)` of the atlas, 16 texels square.
pub fn cell(col: u32, row: u32) -> Source {
    Source {
        x: col as f64 * 16.0,
        y: row as f64 * 16.0,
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

fn sprite(col: u32, row: u32) -> SpriteStyle {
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
    let (w, h) = (64u32, 64u32);
    let mut rgba = vec![0u8; (w * h * 4) as usize];
    for (i, c) in colors.iter().enumerate() {
        let (cx, cy) = ((i % 4) as u32 * 16, (i / 4) as u32 * 16);
        for y in 0..16 {
            for x in 0..16 {
                let edge = x < 4 || y < 4 || x >= 12 || y >= 12;
                let k = if edge { 2 } else { 1 };
                let at = (((cy + y) * w + cx + x) * 4) as usize;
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
