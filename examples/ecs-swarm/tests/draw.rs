//! The swarm's picture: nodes follow the simulation, the panel fits, and a real render shows it.

#![cfg(not(target_arch = "wasm32"))]

use ecs_swarm::draw::{
    CELL_COLUMNS, CELL_STEP, CLEAR, PANEL_X, SwarmView, VIEWPORT, hud_text, load,
};
use ecs_swarm::{HALF_FIELD, Swarm, SwarmConfig};
use engine_render::gpu::{Target, read_rgba};
use engine_render::renderer::Renderer;
use engine_testkit::pixels::{Rasterizer, block_on, gpu};

fn swarm_at(step: u64) -> Swarm {
    let mut swarm = Swarm::new(SwarmConfig {
        full: 3000,
        low: 900,
        seed: 1,
    });
    while swarm.step_number() < step {
        swarm.step();
    }
    swarm
}

#[test]
fn a_visible_dot_exists_for_each_entity_and_extras_hide() {
    let mut swarm = swarm_at(200);
    let mut view = SwarmView::new();
    view.sync(&mut swarm);
    assert_eq!(view.visible_dots(), 3000);

    while swarm.step_number() < 620 {
        swarm.step();
    }
    view.sync(&mut swarm);
    assert_eq!(
        view.visible_dots(),
        900,
        "drained dots hide, and stay pooled"
    );
    assert_eq!(view.pooled_dots(), 3000);
}

#[test]
fn the_panels_cells_fit_on_screen_beside_the_field() {
    assert!(PANEL_X + f64::from(CELL_COLUMNS) * CELL_STEP <= VIEWPORT.0);
    assert!(PANEL_X > HALF_FIELD.0 * 2.0);
}

#[test]
fn a_cell_is_shown_per_chunk() {
    let mut swarm = swarm_at(200);
    let mut view = SwarmView::new();
    view.sync(&mut swarm);
    assert_eq!(view.visible_cells(), swarm.world().chunk_stats().len());
}

#[test]
fn the_hud_names_what_is_happening() {
    let mut swarm = swarm_at(200);
    swarm.step();
    let hud = hud_text(&swarm);
    for needed in ["entities", "chunks", "ecs step", "holding", "shared values"] {
        assert!(hud.contains(needed), "{needed} missing from:\n{hud}");
    }
}

#[test]
fn the_hud_percentage_counts_only_the_swarms_own_chunks() {
    // Anchors sit in chunks holding about 4x as many rows, which once skewed this number: a nearly
    // full swarm read as 96% full.
    let swarm = swarm_at(200);
    let hud = hud_text(&swarm);
    let line = hud
        .lines()
        .find(|line| line.starts_with("row chunks"))
        .unwrap();
    let percent: f64 = line
        .split_whitespace()
        .find(|word| word.ends_with('%'))
        .and_then(|word| word.trim_end_matches('%').parse().ok())
        .unwrap();

    let stats = swarm.world().chunk_stats();
    let capacity = stats.iter().map(|s| s.capacity).min().unwrap();
    let chunks: Vec<_> = stats.iter().filter(|s| s.capacity == capacity).collect();
    let rows: u32 = chunks.iter().map(|s| s.len).sum();
    assert_eq!(rows, swarm.alive(), "the anchors are left out");
    let in_use = chunks.iter().filter(|s| s.len > 0).count() as u32;
    let expected = f64::from(rows) * 100.0 / f64::from(in_use * capacity);
    assert!((percent - expected).abs() <= 0.05, "{line} vs {expected}");
    assert!(line.contains(&format!("{in_use} in use")), "{line}");
}

#[test]
fn a_real_render_lights_the_field_and_the_panel() {
    let mut swarm = swarm_at(200);
    let gpu = gpu(Rasterizer::Warp).unwrap();
    let mut renderer = Renderer::with_samples(&gpu, 1).unwrap();
    load(&gpu, &mut renderer).unwrap();
    let mut view = SwarmView::new();
    view.sync(&mut swarm);
    view.set_hud(&mut renderer, &swarm).unwrap();

    let size = (480, 270);
    let target = Target::new(&gpu, size);
    let frame = view.scene().frame(1.0, VIEWPORT);
    renderer.render(&gpu, &frame, VIEWPORT, &target, CLEAR);
    let rgba = block_on(read_rgba(&gpu, &target)).unwrap();
    assert_eq!(rgba.len(), 480 * 270 * 4);

    let region = |x0: usize, x1: usize| -> usize {
        let mut lit = 0;
        for y in 0..270 {
            for x in x0..x1 {
                let at = (y * 480 + x) * 4;
                if rgba[at] > 40 || rgba[at + 1] > 40 || rgba[at + 2] > 40 {
                    lit += 1;
                }
            }
        }
        lit
    };
    let field = (HALF_FIELD.0 * 2.0 / VIEWPORT.0 * 480.0) as usize;
    assert!(
        region(0, field) > 500,
        "the field has dots: {}",
        region(0, field)
    );
    let panel = (PANEL_X / VIEWPORT.0 * 480.0) as usize;
    assert!(
        region(panel, 480) > 200,
        "the panel shows: {}",
        region(panel, 480)
    );
}
