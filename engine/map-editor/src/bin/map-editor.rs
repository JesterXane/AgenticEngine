//! `cargo run -p engine-map-editor --bin map-editor --release -- <map.json>`: the map editor in a
//! window, on a game's map file (`DECISIONS.md`, 2026-11-15, "the map editor's first version and
//! home"; `docs/spec/map-editor.md`).
//!
//! It opens the file, and Save (the panel's button, or Control and S) writes it back. What the
//! mouse, the keys and the panel do is in `engine_map_editor::app`.

#[cfg(target_arch = "wasm32")]
fn main() {}

#[cfg(not(target_arch = "wasm32"))]
fn main() -> Result<(), String> {
    use std::path::PathBuf;

    use engine_host::{Config, Game, Graphics, GraphicsConfig};
    use engine_map::Map;
    use engine_map_editor::app::{Action, App, KEYS, Texts, VIEWPORT, load};
    use engine_platform::input::{ActionMap, InputFrame};
    use engine_platform::viewport::{Fit, Viewport};
    use engine_render::color::Color;
    use engine_render::gpu::Target;
    use engine_render::scene::Scene;

    struct Program {
        app: App,
        path: PathBuf,
        /// The texts each draw found new or changed, until the renderer is there to take them.
        waiting: Vec<Texts>,
    }

    impl Game for Program {
        type Action = Action;

        fn config(&self) -> Config {
            Config {
                title: format!("AgenticEngine map editor: {}", self.path.display()),
                rate_hz: 60,
                max_frame_ns: 250_000_000,
                max_steps: 2,
                fit: Fit::Fixed {
                    width: VIEWPORT.0,
                    height: VIEWPORT.1,
                    max_scale: 2.0,
                },
                wheel_line_px: 40.0,
                graphics: GraphicsConfig::default(),
            }
        }

        fn bind(&self, map: &mut ActionMap<Action>) {
            for (action, button) in KEYS {
                map.bind_button(action, button);
            }
        }

        fn step(&mut self, input: &InputFrame<Action>) {
            self.app.step(input);
            if let Some(text) = self.app.take_save()
                && let Err(error) = std::fs::write(&self.path, text)
            {
                eprintln!("map-editor: {}: {error}", self.path.display());
            }
        }

        fn draw(&mut self, _alpha: f64, _viewport: &Viewport) {
            let texts = self.app.sync();
            if !texts.set.is_empty() || !texts.removed.is_empty() {
                self.waiting.push(texts);
            }
        }

        fn scene(&self) -> Option<&Scene> {
            Some(self.app.scene())
        }

        fn clear_color(&self) -> Color {
            Color::linear(0.01, 0.012, 0.018, 1.0)
        }

        fn load(&mut self, graphics: &mut Graphics) {
            if let Err(error) = load(graphics.gpu, graphics.renderer, self.app.editor().map()) {
                eprintln!("map-editor: could not load: {error}");
            }
        }

        fn render(&mut self, graphics: &mut Graphics, _target: &Target) -> bool {
            for texts in self.waiting.drain(..) {
                if let Err(error) = texts.apply(graphics.renderer) {
                    eprintln!("map-editor: {error}");
                }
            }
            false
        }

        fn focus_changed(&mut self, _focused: bool) {}
    }

    let path = std::env::args()
        .nth(1)
        .map(PathBuf::from)
        .ok_or("usage: map-editor <map.json>")?;
    let text =
        std::fs::read_to_string(&path).map_err(|error| format!("{}: {error}", path.display()))?;
    let map = Map::parse(&text).map_err(|problems| {
        problems
            .iter()
            .map(|problem| format!("{}: {}: {}", path.display(), problem.path, problem.message))
            .collect::<Vec<_>>()
            .join("\n")
    })?;
    engine_host::run(Program {
        app: App::new(map),
        path,
        waiting: Vec::new(),
    })
}
