//! The engine's pack loading and failure screens, built from the UI's widgets (track G, M16
//! step 6): a title, a bar and "x of y MB" while loading; the error and a Retry button when a
//! group fails.

mod common;

use common::*;
use engine_platform::input::Key;
use engine_ui::loading::{LoadView, LoadingScreen, megabytes};
use engine_ui::{InputMode, Kind, UiEvent};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn look() -> engine_ui::loading::LoadingLook {
    loading_look()
}

fn label_text(ui: &engine_ui::Ui, id: engine_ui::WidgetId) -> String {
    match &ui.spec(id).kind {
        Kind::Label { text, .. } | Kind::Button { text } => text.clone(),
        other => panic!("{other:?}"),
    }
}

#[test]
fn megabytes_read_to_one_decimal() {
    assert_eq!(megabytes(0), "0.0");
    assert_eq!(megabytes(1_260_000), "1.3");
    assert_eq!(megabytes(50_000_000), "50.0");
}

#[test]
fn loading_shows_the_title_a_bar_and_how_much_has_arrived() {
    let mut ui = ui();
    let screen = LoadingScreen::new(&mut ui, &look(), "Harvest 1621");
    ui.open(screen.screen);
    screen.show(
        &mut ui,
        &LoadView::Loading {
            fraction: 0.25,
            received: 3_000_000,
            total: 12_000_000,
        },
    );
    let fonts = fonts();
    step(&mut ui, &mut map(), &fonts, &[]);
    assert_eq!(label_text(&ui, screen.title), "Harvest 1621");
    assert_eq!(label_text(&ui, screen.status), "3.0 of 12.0 MB");
    assert_eq!(ui.rect(screen.track).width, 200.0);
    assert_eq!(ui.rect(screen.fill).width, 50.0, "a quarter of the bar");
    assert!(ui.is_shown(screen.fill));
    assert!(!ui.is_shown(screen.retry), "no Retry while loading");
    assert!(ui.overflows(&fonts).is_empty());
}

#[test]
fn a_failure_shows_its_error_and_a_retry_button_to_press() {
    let mut ui = ui();
    let screen = LoadingScreen::new(&mut ui, &look(), "Harvest 1621");
    ui.open(screen.screen);
    screen.show(
        &mut ui,
        &LoadView::Failed {
            message: "Couldn't download the game's art. Check the connection.".into(),
        },
    );
    ui.set_mode(InputMode::Navigate);
    let fonts = fonts();
    let mut map = map();
    step(&mut ui, &mut map, &fonts, &[]);
    assert!(ui.is_shown(screen.retry) && ui.is_shown(screen.message));
    assert!(!ui.is_shown(screen.track), "no bar once failed");
    assert_eq!(ui.focused(), Some(screen.retry));
    assert_eq!(
        step(&mut ui, &mut map, &fonts, &tap(Key::Enter)),
        [UiEvent::Activated(screen.retry)]
    );
    assert!(ui.overflows(&fonts).is_empty());
    // Retrying goes back to the bar.
    screen.show(
        &mut ui,
        &LoadView::Loading {
            fraction: 0.0,
            received: 0,
            total: 12_000_000,
        },
    );
    step(&mut ui, &mut map, &fonts, &[]);
    assert!(!ui.is_shown(screen.retry) && ui.is_shown(screen.track));
}

#[test]
fn the_fraction_is_clamped() {
    let mut ui = ui();
    let screen = LoadingScreen::new(&mut ui, &look(), "Game");
    ui.open(screen.screen);
    for (fraction, width) in [(-1.0, 0.0), (2.0, 200.0), (f64::NAN, 0.0)] {
        screen.show(
            &mut ui,
            &LoadView::Loading {
                fraction,
                received: 0,
                total: 0,
            },
        );
        step(&mut ui, &mut map(), &fonts(), &[]);
        assert_eq!(ui.rect(screen.fill).width, width, "{fraction}");
    }
}
