//! Button glyphs (track L step 2; `DECISIONS.md`, 2026-11-19, "Track L step 2, glyphs").
//!
//! A glyph picture is named by device and button: `glyph/keyboard/<key>` from the key's W3C code
//! with a dash before each capital after the first (`Space` → `space`, `KeyA` → `key-a`,
//! `ArrowLeft` → `arrow-left`, `Digit1` → `digit1`), and `glyph/pad/<button>` from the Standard
//! Gamepad position the same way (`South` → `south`, `DPadUp` → `d-pad-up`). Of an action's
//! bindings, the first bound on the device shows. Where the game has no picture, [`fallback`]
//! draws a paper cap: a key's name in the engine's cut-paper capitals, arrows as arrows; a face
//! button a diamond of four circles with its own filled and the d-pad a cross with its arm filled,
//! each on the cap; other pad buttons a labelled cap.

use engine_platform::input::{ActionMap, Button, Device, Key, PadButton};
use engine_render::color::Color;
use engine_render::letters::{Lettering, cut_line};
use engine_render::shapes::{Join, Paint, Part, Path, Shape, Stroke};

/// The device a button belongs to.
pub fn device_of(button: Button) -> Option<Device> {
    match button {
        Button::Key(_) => Some(Device::Keyboard),
        Button::Pad(..) => Some(Device::Gamepad),
        Button::Mouse(_) => Some(Device::Mouse),
        Button::Touch => Some(Device::Touch),
        Button::Virtual(_) => None,
    }
}

/// The button whose glyph shows for `action` on `device`: the first bound there.
pub fn button_for<A: Copy + Ord>(map: &ActionMap<A>, action: A, device: Device) -> Option<Button> {
    map.buttons_of(action)
        .into_iter()
        .find(|b| device_of(*b) == Some(device))
}

/// `KeyA` → `key-a`: lower case, a dash before each capital after the first.
fn kebab(name: &str) -> String {
    let mut out = String::new();
    for (i, c) in name.chars().enumerate() {
        if c.is_ascii_uppercase() && i > 0 {
            out.push('-');
        }
        out.push(c.to_ascii_lowercase());
    }
    out
}

/// A button's glyph picture name, for a key or a pad button.
pub fn glyph_name(button: Button) -> Option<String> {
    match button {
        Button::Key(k) => Some(format!("glyph/keyboard/{}", kebab(&format!("{k:?}")))),
        Button::Pad(_, b) => Some(format!("glyph/pad/{}", kebab(&format!("{b:?}")))),
        _ => None,
    }
}

fn paper() -> Color {
    Color::srgb8(238, 228, 206, 255)
}

fn ink() -> Color {
    Color::srgb8(40, 32, 28, 255)
}

/// A key's label: its name without a side, shortened where long (mine).
fn key_label(k: Key) -> String {
    let name = format!("{k:?}");
    let name = name
        .strip_prefix("Key")
        .or_else(|| name.strip_prefix("Digit"))
        .unwrap_or(&name);
    let name = name
        .strip_suffix("Left")
        .or_else(|| name.strip_suffix("Right"))
        .filter(|s| !s.is_empty())
        .unwrap_or(name);
    match name {
        "Control" => "CTRL".into(),
        "Escape" => "ESC".into(),
        "Backspace" => "BKSP".into(),
        other => other.to_ascii_uppercase(),
    }
}

fn pad_label(b: PadButton) -> &'static str {
    match b {
        PadButton::LeftShoulder => "LB",
        PadButton::RightShoulder => "RB",
        PadButton::LeftTrigger => "LT",
        PadButton::RightTrigger => "RT",
        PadButton::Select => "SELECT",
        PadButton::Start => "START",
        PadButton::LeftStick => "LS",
        PadButton::RightStick => "RS",
        PadButton::Home => "HOME",
        _ => "",
    }
}

fn edge(size: f64) -> Stroke {
    let mut s = Stroke::new((size * 0.06) as f32);
    s.join = Join::Round;
    s
}

/// A cap `w` by `h` centered on (0, 0), and its edge.
fn cap(w: f64, h: f64, size: f64) -> [Part; 2] {
    let path = || {
        Path::rounded_rect(
            (-w / 2.0) as f32,
            (-h / 2.0) as f32,
            w as f32,
            h as f32,
            (size * 0.18) as f32,
        )
    };
    [
        Part::fill(path(), Paint::Solid(paper())),
        Part::stroke(path(), edge(size), Paint::Solid(ink())),
    ]
}

/// A labelled cap: square, or wider to fit its label.
fn labelled(label: &str, size: f64) -> (Shape, (f64, f64)) {
    let line = cut_line(label, size * 0.42, &Lettering::DEFAULT);
    let w = size.max(line.width + size * 0.5);
    let [fill, rim] = cap(w, size, size);
    let letters = line.to_shape(ink(), None).parts;
    let mut parts = vec![fill, rim];
    parts.extend(letters);
    (Shape { parts, pen: None }, (w, size))
}

/// An arrow pointing `dir` (x, y), in a cap.
fn arrow(dir: (f64, f64), size: f64) -> (Shape, (f64, f64)) {
    let [fill, rim] = cap(size, size, size);
    let (dx, dy) = dir;
    let (px, py) = (-dy, dx);
    let s = size * 0.26;
    let pt = |a: f64, b: f64| ((dx * a + px * b) * s, (dy * a + py * b) * s);
    let points = [
        pt(1.0, 0.0),
        pt(0.0, 0.9),
        pt(0.0, 0.35),
        pt(-1.0, 0.35),
        pt(-1.0, -0.35),
        pt(0.0, -0.35),
        pt(0.0, -0.9),
    ];
    let pts: Vec<(f32, f32)> = points.iter().map(|&(x, y)| (x as f32, y as f32)).collect();
    let head = Part::fill(Path::polygon(&pts), Paint::Solid(ink()));
    (
        Shape {
            parts: vec![fill, rim, head],
            pen: None,
        },
        (size, size),
    )
}

/// Four circles in a diamond on a paper cap, the one at `which` (0 south, 1 east, 2 west, 3 north)
/// filled.
fn diamond(which: usize, size: f64) -> (Shape, (f64, f64)) {
    let r = size * 0.13;
    let d = size * 0.25;
    let at = [(0.0, d), (d, 0.0), (-d, 0.0), (0.0, -d)];
    let mut parts = Vec::from(cap(size, size, size));
    for (i, &(x, y)) in at.iter().enumerate() {
        let path = || Path::circle(x as f32, y as f32, r as f32);
        parts.push(Part::fill(
            path(),
            Paint::Solid(if i == which { ink() } else { paper() }),
        ));
        parts.push(Part::stroke(path(), edge(size), Paint::Solid(ink())));
    }
    (Shape { parts, pen: None }, (size, size))
}

/// A d-pad cross on a paper cap, with the arm toward `dir` filled.
fn cross(dir: (f64, f64), size: f64) -> (Shape, (f64, f64)) {
    let a = size * 0.13;
    let l = size * 0.38;
    let plus: Vec<(f32, f32)> = [
        (-a, -l),
        (a, -l),
        (a, -a),
        (l, -a),
        (l, a),
        (a, a),
        (a, l),
        (-a, l),
        (-a, a),
        (-l, a),
        (-l, -a),
        (-a, -a),
    ]
    .iter()
    .map(|&(x, y)| (x as f32, y as f32))
    .collect();
    let (dx, dy) = dir;
    // The arm: from the centre square's edge out to the cross's end.
    let (x0, x1) = if dx != 0.0 {
        let (p, q) = (a * dx, l * dx);
        (p.min(q), p.max(q))
    } else {
        (-a, a)
    };
    let (y0, y1) = if dy != 0.0 {
        let (p, q) = (a * dy, l * dy);
        (p.min(q), p.max(q))
    } else {
        (-a, a)
    };
    let arm = Path::rect(x0 as f32, y0 as f32, (x1 - x0) as f32, (y1 - y0) as f32);
    let [fill, rim] = cap(size, size, size);
    (
        Shape {
            parts: vec![
                fill,
                rim,
                Part::fill(Path::polygon(&plus), Paint::Solid(paper())),
                Part::fill(arm, Paint::Solid(ink())),
                Part::stroke(Path::polygon(&plus), edge(size), Paint::Solid(ink())),
            ],
            pen: None,
        },
        (size, size),
    )
}

/// The engine's glyph for `button`, `size` tall and centered on (0, 0), with its width and
/// height; none for buttons that aren't keys or pad buttons.
pub fn fallback(button: Button, size: f64) -> Option<(Shape, (f64, f64))> {
    Some(match button {
        Button::Key(Key::ArrowUp) => arrow((0.0, -1.0), size),
        Button::Key(Key::ArrowDown) => arrow((0.0, 1.0), size),
        Button::Key(Key::ArrowLeft) => arrow((-1.0, 0.0), size),
        Button::Key(Key::ArrowRight) => arrow((1.0, 0.0), size),
        Button::Key(k) => labelled(&key_label(k), size),
        Button::Pad(_, b) => match b {
            PadButton::South => diamond(0, size),
            PadButton::East => diamond(1, size),
            PadButton::West => diamond(2, size),
            PadButton::North => diamond(3, size),
            PadButton::DPadUp => cross((0.0, -1.0), size),
            PadButton::DPadDown => cross((0.0, 1.0), size),
            PadButton::DPadLeft => cross((-1.0, 0.0), size),
            PadButton::DPadRight => cross((1.0, 0.0), size),
            other => labelled(pad_label(other), size),
        },
        _ => return None,
    })
}
