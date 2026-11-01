//! The failure screen's wording (`DECISIONS.md`, "3b-P step 3, the no-GPU failure screen"):
//! which reason each startup failure gets, and a game's own wording.

use engine_host::GraphicsConfig;
use engine_host::unsupported::{StartError, UnsupportedText, panel_lines};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[test]
fn games_get_the_engines_wording_by_default() {
    let text = GraphicsConfig::default().unsupported;
    assert_eq!(text, UnsupportedText::default());
    assert!(text.no_backend.contains("WebGPU") && text.no_backend.contains("WebGL2"));
    assert!(text.help.contains("hardware acceleration"));
}

#[test]
fn each_failure_gets_its_reason_under_the_games_title() {
    let text = UnsupportedText::default();
    let none = panel_lines("Spark Run", &text, &StartError::NoBackend);
    assert_eq!(
        none,
        [
            "Spark Run can't run in this browser".to_string(),
            text.no_backend.clone(),
            text.help.clone(),
        ]
    );
    let failed = StartError::Failed("could not open the device: lost".into());
    let lines = panel_lines("Spark Run", &text, &failed);
    assert_eq!(lines[1], text.no_device);
    assert_eq!(lines[2], text.help);
}

#[test]
fn a_game_may_word_it_its_own_way() {
    let text = UnsupportedText {
        no_backend: "Ce navigateur ne peut pas afficher le jeu.".into(),
        no_device: "Le graphisme n'a pas démarré.".into(),
        help: "Essayez un autre navigateur.".into(),
    };
    let lines = panel_lines("Jeu", &text, &StartError::NoBackend);
    assert_eq!(lines[1], "Ce navigateur ne peut pas afficher le jeu.");
    assert_eq!(lines[2], "Essayez un autre navigateur.");
}

#[test]
fn errors_say_what_failed_for_the_console() {
    assert!(
        StartError::NoBackend
            .to_string()
            .contains("neither WebGPU nor WebGL2")
    );
    let failed = StartError::Failed("no surface: refused".into());
    assert_eq!(failed.to_string(), "no surface: refused");
}
