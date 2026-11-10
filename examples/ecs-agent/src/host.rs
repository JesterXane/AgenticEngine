//! The scene in a window or a page. Y approves the waiting request, N denies it, and A approves it and
//! allows the agent's session to write without asking again. Natively, an MCP server on 127.0.0.1
//! serves the same agent API to a real agent; its URL and token go to the console and a token file.

use crate::AgentScene;
use crate::draw::{AgentView, CLEAR, VIEWPORT, load};
use engine_host::{Config, Game, Graphics, GraphicsConfig};
use engine_platform::input::{ActionMap, Button, InputFrame, Key};
use engine_platform::viewport::{Fit, Viewport};
use engine_render::color::Color;
use engine_render::gpu::Target;
use engine_render::scene::Scene;
use std::sync::atomic::{AtomicU64, Ordering};

/// How many ticks have run, for a page to wait on.
pub static STEPS_RUN: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Action {
    Approve,
    Deny,
    Allow,
}

pub struct AgentGame {
    scene: AgentScene,
    view: AgentView,
    stop: Option<u64>,
    #[cfg(not(target_arch = "wasm32"))]
    server: Option<engine_ecs_agent::McpServer>,
}

impl AgentGame {
    pub fn new() -> AgentGame {
        AgentGame {
            scene: AgentScene::new(),
            view: AgentView::new(),
            stop: None,
            #[cfg(not(target_arch = "wasm32"))]
            server: None,
        }
    }

    /// With the MCP server on its default address. If it can't start, such as when the port is taken,
    /// the console says so and the game runs on without it.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn with_server() -> AgentGame {
        let mut game = AgentGame::new();
        let service = game.scene.service_mut();
        match engine_ecs_agent::McpServer::start(service, engine_ecs_agent::McpConfig::default()) {
            Ok(server) => {
                println!("agent API: {}", server.url());
                println!("token: {}", service.token());
                match server.write_token_file(service) {
                    Ok(path) => println!("token file: {}", path.display()),
                    Err(error) => eprintln!("ecs-agent: no token file: {error}"),
                }
                game.server = Some(server);
            }
            Err(error) => eprintln!("ecs-agent: the MCP server didn't start: {error}"),
        }
        game
    }

    /// Holds the scene at this tick and keeps drawing it, so two builds can show the same frame.
    pub fn stopping_at(mut self, stop: Option<u64>) -> AgentGame {
        self.stop = stop;
        self
    }

    pub fn advance(&mut self) {
        if self.stop.is_some_and(|stop| self.scene.tick() >= stop) {
            return;
        }
        self.scene.advance();
        STEPS_RUN.fetch_add(1, Ordering::Relaxed);
    }

    pub fn scene(&self) -> &AgentScene {
        &self.scene
    }

    fn url(&self) -> Option<&str> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.server.as_ref().map(engine_ecs_agent::McpServer::url)
        }
        #[cfg(target_arch = "wasm32")]
        {
            None
        }
    }
}

impl Default for AgentGame {
    fn default() -> AgentGame {
        AgentGame::new()
    }
}

impl Game for AgentGame {
    type Action = Action;

    fn config(&self) -> Config {
        Config {
            title: "AgenticEngine: ECS Phase 4, Agent at the wheel".into(),
            rate_hz: crate::sim::STEP_HZ,
            max_frame_ns: 250_000_000,
            max_steps: 2,
            fit: Fit::Fixed {
                width: VIEWPORT.0,
                height: VIEWPORT.1,
                max_scale: 2.0,
            },
            wheel_line_px: 40.0,
            graphics: GraphicsConfig {
                samples: Some(1),
                vsync: false,
                ..GraphicsConfig::default()
            },
        }
    }

    fn bind(&self, map: &mut ActionMap<Action>) {
        map.bind_button(Action::Approve, Button::Key(Key::KeyY));
        map.bind_button(Action::Deny, Button::Key(Key::KeyN));
        map.bind_button(Action::Allow, Button::Key(Key::KeyA));
    }

    fn step(&mut self, input: &InputFrame<Action>) {
        if input.presses(Action::Approve) > 0 {
            self.scene.answer(true, false);
        }
        if input.presses(Action::Allow) > 0 {
            self.scene.answer(true, true);
        }
        if input.presses(Action::Deny) > 0 {
            self.scene.answer(false, false);
        }
        self.advance();
    }

    fn draw(&mut self, _alpha: f64, _viewport: &Viewport) {
        self.view.sync(&self.scene);
    }

    fn scene(&self) -> Option<&Scene> {
        Some(self.view.scene())
    }

    fn clear_color(&self) -> Color {
        CLEAR
    }

    fn load(&mut self, graphics: &mut Graphics) {
        if let Err(error) = load(graphics.gpu, graphics.renderer) {
            eprintln!("ecs-agent: could not load: {error}");
        }
    }

    fn render(&mut self, graphics: &mut Graphics, _target: &Target) -> bool {
        if let Err(error) = self
            .view
            .set_text(graphics.renderer, &self.scene, self.url())
        {
            eprintln!("ecs-agent: {error}");
        }
        false
    }

    fn focus_changed(&mut self, _focused: bool) {}
}
