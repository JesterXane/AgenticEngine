//! Text input's window side (track G; `DECISIONS.md`, 2026-11-15, "Track G, text input"):
//! when the game wants text (`Game::text_input`), the window is asked for its input method,
//! with the field's place in window pixels for the candidate box, and told when the field moves
//! and when text is no longer wanted.

use engine_host::text_entry::{DeviceArea, TextChange, TextEntry};
use engine_platform::input::TextArea;
use engine_platform::viewport::{Fit, Viewport, fit};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

/// 1280x800 for a 960x540 game: drawn at (0, 40), 4/3 device pixels per logical pixel.
fn viewport() -> Viewport {
    fit(
        Fit::Fixed {
            width: 960.0,
            height: 540.0,
            max_scale: 4.0,
        },
        1280,
        800,
    )
}

fn field() -> TextArea {
    TextArea {
        x: 300.0,
        y: 120.0,
        width: 240.0,
        height: 30.0,
    }
}

#[test]
fn nothing_happens_until_the_game_wants_text() {
    let mut entry = TextEntry::new();
    assert!(!entry.is_on());
    assert_eq!(entry.frame(None, &viewport()), None);
    assert!(!entry.is_on());
}

#[test]
fn wanting_text_starts_it_at_the_field_in_window_pixels() {
    let mut entry = TextEntry::new();
    assert_eq!(
        entry.frame(Some(field()), &viewport()),
        Some(TextChange::Start(DeviceArea {
            x: 400.0,
            y: 200.0,
            width: 320.0,
            height: 40.0,
        }))
    );
    assert!(entry.is_on());
    assert_eq!(
        entry.frame(Some(field()), &viewport()),
        None,
        "nothing more while the field stays put"
    );
}

#[test]
fn a_field_that_moves_moves_the_input_method() {
    let mut entry = TextEntry::new();
    entry.frame(Some(field()), &viewport());
    let moved = TextArea {
        y: 150.0,
        ..field()
    };
    assert_eq!(
        entry.frame(Some(moved), &viewport()),
        Some(TextChange::Move(DeviceArea {
            x: 400.0,
            y: 240.0,
            width: 320.0,
            height: 40.0,
        }))
    );
    // A resized window moves it too, the field unchanged.
    let wider = fit(
        Fit::Fixed {
            width: 960.0,
            height: 540.0,
            max_scale: 4.0,
        },
        1920,
        1080,
    );
    assert_eq!(
        entry.frame(Some(moved), &wider),
        Some(TextChange::Move(DeviceArea {
            x: 600.0,
            y: 300.0,
            width: 480.0,
            height: 60.0,
        }))
    );
}

#[test]
fn not_wanting_text_stops_it_once() {
    let mut entry = TextEntry::new();
    entry.frame(Some(field()), &viewport());
    assert_eq!(entry.frame(None, &viewport()), Some(TextChange::Stop));
    assert!(!entry.is_on());
    assert_eq!(entry.frame(None, &viewport()), None);
    assert!(matches!(
        entry.frame(Some(field()), &viewport()),
        Some(TextChange::Start(_))
    ));
}

#[test]
fn a_clamped_web_canvas_maps_back_to_window_pixels() {
    // The surface is half the window's size (`clamp_side`); the viewport is fitted to it.
    let half = fit(
        Fit::Fixed {
            width: 960.0,
            height: 540.0,
            max_scale: 4.0,
        },
        640,
        400,
    );
    let mut entry = TextEntry::new();
    entry.set_surface_scale(0.5);
    assert_eq!(
        entry.frame(Some(field()), &half),
        Some(TextChange::Start(DeviceArea {
            x: 400.0,
            y: 200.0,
            width: 320.0,
            height: 40.0,
        }))
    );
}

#[test]
fn an_area_that_isnt_finite_counts_as_nothing_there() {
    let mut entry = TextEntry::new();
    let bad = TextArea {
        x: f64::NAN,
        y: f64::INFINITY,
        width: -5.0,
        height: 30.0,
    };
    assert_eq!(
        entry.frame(Some(bad), &viewport()),
        Some(TextChange::Start(DeviceArea {
            x: 0.0,
            y: 40.0,
            width: 0.0,
            height: 40.0,
        })),
        "text still starts; the candidate box goes to the view's corner"
    );
}
