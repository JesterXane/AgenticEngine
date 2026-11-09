//! Layout, headless: anchors and offsets, stacks, grids, padding and fill, scroll lists, the UI
//! scale and text size, reflow and the 200%-text overflow check (track G, M1 steps 1 and 6).

mod common;

use common::*;
use engine_platform::viewport::{Fit, Insets, SafeArea, fit};
use engine_ui::{
    Align, Arrange, Axis, Cross, Length, Rect, ScreenSpec, Spec, TextAlign, UiSettings,
};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn block(w: f64, h: f64) -> Spec {
    Spec::group().size(Length::Px(w), Length::Px(h))
}

#[test]
fn anchors_place_a_widget_at_each_corner_and_the_middle() {
    let mut ui = ui();
    let screen = ui.add_screen(ScreenSpec::default());
    let root = ui.root(screen);
    let cases = [
        ((0.0, 0.0), (4.0, 6.0), Rect::new(4.0, 6.0, 20.0, 10.0)),
        ((1.0, 0.0), (-4.0, 6.0), Rect::new(296.0, 6.0, 20.0, 10.0)),
        ((0.5, 0.5), (0.0, 0.0), Rect::new(150.0, 85.0, 20.0, 10.0)),
        ((1.0, 1.0), (0.0, 0.0), Rect::new(300.0, 170.0, 20.0, 10.0)),
        ((0.0, 1.0), (2.0, -2.0), Rect::new(2.0, 168.0, 20.0, 10.0)),
    ];
    let ids: Vec<_> = cases
        .iter()
        .map(|(anchor, offset, _)| ui.add(root, block(20.0, 10.0).at(*anchor, *offset)))
        .collect();
    ui.layout(&fonts());
    for (id, (_, _, expected)) in ids.iter().zip(cases) {
        assert_eq!(ui.rect(*id), expected);
    }
}

#[test]
fn fill_takes_the_parents_content_box_less_margins() {
    let mut ui = ui();
    let screen = ui.add_screen(ScreenSpec::default());
    let root = ui.root(screen);
    let panel = ui.add(
        root,
        Spec::group().fill(Insets::all(10.0)).padding(Insets {
            top: 1.0,
            right: 2.0,
            bottom: 3.0,
            left: 4.0,
        }),
    );
    let inner = ui.add(panel, Spec::group().fill(Insets::ZERO));
    ui.layout(&fonts());
    assert_eq!(ui.rect(panel), Rect::new(10.0, 10.0, 300.0, 160.0));
    assert_eq!(ui.rect(inner), Rect::new(14.0, 11.0, 294.0, 156.0));
}

#[test]
fn screens_lay_out_inside_the_safe_area() {
    let mut ui = ui();
    // A notch on the left of a landscape phone: 2 device pixels per logical pixel.
    let viewport = fit(
        Fit::Fixed {
            width: 320.0,
            height: 180.0,
            max_scale: 4.0,
        },
        640,
        360,
    )
    .with_safe_area(
        (640, 360),
        SafeArea {
            left: 40,
            ..SafeArea::ZERO
        },
    );
    ui.set_viewport(&viewport);
    let screen = ui.add_screen(ScreenSpec::default());
    let corner = ui.add(ui.root(screen), block(10.0, 10.0));
    ui.layout(&fonts());
    assert_eq!(ui.rect(ui.root(screen)), Rect::new(20.0, 0.0, 300.0, 180.0));
    assert_eq!(ui.rect(corner).x, 20.0, "clear of the notch");
}

#[test]
fn a_vertical_stack_places_children_in_order_with_spacing_and_stretches_across() {
    let mut ui = ui();
    let screen = ui.add_screen(ScreenSpec::default());
    let stack = ui.add(
        ui.root(screen),
        Spec::group()
            .size(Length::Px(100.0), Length::Px(100.0))
            .padding(Insets::all(5.0))
            .arrange(Arrange::stack(Axis::Vertical, 4.0)),
    );
    let a = ui.add(stack, block(30.0, 10.0));
    let b = ui.add(stack, block(40.0, 20.0));
    ui.layout(&fonts());
    assert_eq!(ui.rect(a), Rect::new(5.0, 5.0, 90.0, 10.0));
    assert_eq!(ui.rect(b), Rect::new(5.0, 19.0, 90.0, 20.0));
}

#[test]
fn a_horizontal_stack_aligns_its_run_and_its_children_across() {
    let mut ui = ui();
    let screen = ui.add_screen(ScreenSpec::default());
    let row = ui.add(
        ui.root(screen),
        Spec::group()
            .size(Length::Px(100.0), Length::Px(40.0))
            .arrange(Arrange::Stack {
                axis: Axis::Horizontal,
                spacing: 10.0,
                align: Align::End,
                cross: Cross::Center,
            }),
    );
    let a = ui.add(row, block(20.0, 10.0));
    let b = ui.add(row, block(30.0, 20.0));
    ui.layout(&fonts());
    // The run is 60 wide, so it starts 40 in; each child is centred across the 40.
    assert_eq!(ui.rect(a), Rect::new(40.0, 15.0, 20.0, 10.0));
    assert_eq!(ui.rect(b), Rect::new(70.0, 10.0, 30.0, 20.0));
}

#[test]
fn fill_children_share_what_a_stack_leaves() {
    let mut ui = ui();
    let screen = ui.add_screen(ScreenSpec::default());
    let row = ui.add(
        ui.root(screen),
        Spec::group()
            .size(Length::Px(100.0), Length::Px(10.0))
            .arrange(Arrange::stack(Axis::Horizontal, 0.0)),
    );
    let fixed = ui.add(row, block(40.0, 10.0));
    let a = ui.add(row, Spec::group().size(Length::Fill, Length::Px(10.0)));
    let b = ui.add(row, Spec::group().size(Length::Fill, Length::Px(10.0)));
    ui.layout(&fonts());
    assert_eq!(ui.rect(fixed).width, 40.0);
    assert_eq!(ui.rect(a), Rect::new(40.0, 0.0, 30.0, 10.0));
    assert_eq!(ui.rect(b), Rect::new(70.0, 0.0, 30.0, 10.0));
}

#[test]
fn a_grid_makes_equal_cells_in_rows_as_tall_as_their_tallest() {
    let mut ui = ui();
    let screen = ui.add_screen(ScreenSpec::default());
    let grid = ui.add(
        ui.root(screen),
        Spec::group()
            .size(Length::Px(110.0), Length::Fit)
            .arrange(Arrange::Grid {
                columns: 3,
                spacing: (10.0, 5.0),
            }),
    );
    let cells: Vec<_> = [10.0, 30.0, 20.0, 15.0]
        .iter()
        .map(|&h| ui.add(grid, Spec::group().size(Length::Fill, Length::Px(h))))
        .collect();
    ui.layout(&fonts());
    assert_eq!(ui.rect(cells[0]), Rect::new(0.0, 0.0, 30.0, 10.0));
    assert_eq!(ui.rect(cells[1]), Rect::new(40.0, 0.0, 30.0, 30.0));
    assert_eq!(ui.rect(cells[2]), Rect::new(80.0, 0.0, 30.0, 20.0));
    assert_eq!(ui.rect(cells[3]), Rect::new(0.0, 35.0, 30.0, 15.0));
    assert_eq!(ui.rect(grid).height, 50.0, "fits its rows");
}

#[test]
fn a_group_fits_its_stacked_children_and_padding() {
    let mut ui = ui();
    let screen = ui.add_screen(ScreenSpec::default());
    let stack = ui.add(
        ui.root(screen),
        Spec::group()
            .padding(Insets::all(3.0))
            .arrange(Arrange::stack(Axis::Vertical, 2.0)),
    );
    ui.add(stack, block(30.0, 10.0));
    ui.add(stack, block(50.0, 20.0));
    ui.layout(&fonts());
    assert_eq!(ui.rect(stack), Rect::new(0.0, 0.0, 56.0, 38.0));
}

#[test]
fn hidden_widgets_take_no_space() {
    let mut ui = ui();
    let screen = ui.add_screen(ScreenSpec::default());
    let stack = ui.add(
        ui.root(screen),
        Spec::group().arrange(Arrange::stack(Axis::Vertical, 0.0)),
    );
    let gone = ui.add(stack, block(10.0, 10.0).hidden());
    let shown = ui.add(stack, block(10.0, 10.0));
    ui.open(screen);
    ui.layout(&fonts());
    assert_eq!(ui.rect(shown).y, 0.0);
    assert!(!ui.is_shown(gone));
    assert!(ui.is_shown(shown));
}

#[test]
fn the_ui_scale_grows_every_length() {
    let mut ui = ui_with(UiSettings::new(1.5, 1.0));
    let screen = ui.add_screen(ScreenSpec::default());
    let stack = ui.add(
        ui.root(screen),
        Spec::group()
            .padding(Insets::all(2.0))
            .arrange(Arrange::stack(Axis::Vertical, 4.0))
            .at((0.0, 0.0), (10.0, 0.0)),
    );
    let a = ui.add(stack, block(20.0, 10.0));
    let b = ui.add(stack, block(20.0, 10.0));
    ui.layout(&fonts());
    assert_eq!(ui.rect(stack), Rect::new(15.0, 0.0, 36.0, 42.0));
    assert_eq!(ui.rect(a), Rect::new(18.0, 3.0, 30.0, 15.0));
    assert_eq!(ui.rect(b), Rect::new(18.0, 24.0, 30.0, 15.0));
}

#[test]
fn settings_are_clamped_to_their_ranges() {
    let s = UiSettings::new(9.0, 0.1);
    assert_eq!((s.ui_scale(), s.text_size()), (1.5, 0.75));
    let s = UiSettings::new(0.1, 9.0);
    assert_eq!((s.ui_scale(), s.text_size()), (0.75, 2.0));
    let s = UiSettings::new(f64::NAN, f64::INFINITY);
    assert_eq!((s.ui_scale(), s.text_size()), (1.0, 1.0));
    assert_eq!(UiSettings::default(), UiSettings::new(1.0, 1.0));
}

#[test]
fn settings_round_trip_through_the_bytes_a_game_saves() {
    let s = UiSettings::new(1.25, 1.75);
    assert_eq!(s.to_bytes(), b"1.25 1.75");
    assert_eq!(UiSettings::from_bytes(&s.to_bytes()), Some(s));
    assert_eq!(
        UiSettings::from_bytes(b"3 0.5"),
        Some(UiSettings::new(1.5, 0.75)),
        "clamped"
    );
    for bad in [&b""[..], b"1", b"1 x", b"1 1 1", b"NaN 1", b"\xff 1"] {
        assert_eq!(UiSettings::from_bytes(bad), None, "{bad:?}");
    }
}

// Text: measured with the renderer's own layout, reflowed with the text size.

fn menu(ui: &mut engine_ui::Ui) -> (engine_ui::ScreenId, Vec<engine_ui::WidgetId>) {
    let screen = ui.add_screen(ScreenSpec::default());
    let panel = ui.add(
        ui.root(screen),
        Spec::panel(panel_look())
            .at((0.5, 0.5), (0.0, 0.0))
            .size(Length::Px(200.0), Length::Fit)
            .padding(Insets::all(6.0))
            .arrange(Arrange::stack(Axis::Vertical, 4.0)),
    );
    let title = ui.add(
        panel,
        Spec::label("Harvest 1621").text_layout(TextAlign::Center, false),
    );
    let body = ui.add(
        panel,
        Spec::label("The settlers gather what the long summer gave them.")
            .text_layout(TextAlign::Left, true),
    );
    let play = ui.add(panel, Spec::button("Play"));
    let quit = ui.add(panel, Spec::button("Quit"));
    ui.open(screen);
    (screen, vec![panel, title, body, play, quit])
}

#[test]
fn a_label_is_as_big_as_its_measured_text() {
    let mut ui = ui();
    let screen = ui.add_screen(ScreenSpec::default());
    let label = ui.add(ui.root(screen), Spec::label("Play"));
    let fonts = fonts();
    ui.layout(&fonts);
    let spec = engine_ui::Fonts::spec(&text(12.0), "Play", 1.0, TextAlign::Left, None);
    let m = fonts.measure(&spec);
    assert!(m.width > 0.0 && m.height > 0.0);
    assert_eq!(ui.rect(label), Rect::new(0.0, 0.0, m.width, m.height));
}

#[test]
fn text_reflows_taller_as_the_text_size_grows() {
    let fonts = fonts();
    let mut heights = Vec::new();
    for size in [1.0, 1.5, 2.0] {
        let mut ui = ui_with(UiSettings::new(1.0, size));
        ui.set_area(
            Rect::new(0.0, 0.0, 640.0, 360.0),
            Rect::new(0.0, 0.0, 640.0, 360.0),
        );
        let (_, ids) = menu(&mut ui);
        ui.layout(&fonts);
        let body = ui.rect(ids[2]);
        assert_eq!(
            body.width, 188.0,
            "the panel's width, less padding, at text size {size}"
        );
        heights.push((ui.rect(ids[0]).height, body.height, ui.rect(ids[0]).height));
        assert!(
            ui.overflows(&fonts).is_empty(),
            "nothing overflows at text size {size}: {:?}",
            ui.overflows(&fonts)
        );
    }
    assert!(
        heights[0].0 < heights[1].0 && heights[1].0 < heights[2].0,
        "{heights:?}"
    );
    assert!(
        heights[2].1 > 2.0 * heights[0].1,
        "wrapping adds lines at 200%: {heights:?}"
    );
}

#[test]
fn nothing_overflows_at_200_percent_text_at_either_ui_scale_end() {
    let fonts = fonts();
    for ui_scale in [0.75, 1.5] {
        let mut ui = ui_with(UiSettings::new(ui_scale, 2.0));
        ui.set_area(
            Rect::new(0.0, 0.0, 800.0, 800.0),
            Rect::new(0.0, 0.0, 800.0, 800.0),
        );
        menu(&mut ui);
        ui.layout(&fonts);
        assert_eq!(ui.overflows(&fonts), [], "at UI scale {ui_scale}");
    }
}

#[test]
fn overflow_is_reported_for_text_that_doesnt_fit_its_fixed_box() {
    let fonts = fonts();
    let mut ui = ui_with(UiSettings::new(1.0, 2.0));
    let screen = ui.add_screen(ScreenSpec::default());
    let tight = ui.add(
        ui.root(screen),
        Spec::button("A long button label").size(Length::Px(40.0), Length::Px(12.0)),
    );
    let roomy = ui.add(
        ui.root(screen),
        Spec::label("ok").at((0.0, 1.0), (0.0, 0.0)),
    );
    ui.open(screen);
    ui.layout(&fonts);
    assert_eq!(ui.overflows(&fonts), [tight]);
    assert!(!ui.overflows(&fonts).contains(&roomy));
}

#[test]
fn a_child_outside_its_parent_counts_as_overflow() {
    let mut ui = ui();
    let screen = ui.add_screen(ScreenSpec::default());
    let parent = ui.add(ui.root(screen), block(20.0, 20.0));
    let child = ui.add(parent, block(30.0, 10.0));
    ui.open(screen);
    ui.layout(&fonts());
    assert_eq!(ui.overflows(&fonts()), [child]);
}

#[test]
fn a_list_scrolls_its_stacked_children_and_hides_those_outside() {
    let mut ui = ui();
    let screen = ui.add_screen(ScreenSpec::default());
    let list = ui.add(
        ui.root(screen),
        Spec::list(2.0).size(Length::Px(100.0), Length::Px(50.0)),
    );
    let items: Vec<_> = (0..5).map(|_| ui.add(list, block(10.0, 20.0))).collect();
    ui.open(screen);
    ui.layout(&fonts());
    assert_eq!(ui.rect(items[1]), Rect::new(0.0, 22.0, 100.0, 20.0));
    assert!(ui.is_shown(items[0]) && ui.is_shown(items[1]));
    assert!(!ui.is_shown(items[2]), "only partly inside");
    ui.set_list_scroll(list, 44.0);
    ui.layout(&fonts());
    assert_eq!(ui.rect(items[2]).y, 0.0);
    assert!(!ui.is_shown(items[1]) && ui.is_shown(items[2]) && ui.is_shown(items[3]));
    ui.set_list_scroll(list, 1000.0);
    ui.layout(&fonts());
    // 5 items of 20 with 4 gaps of 2 is 108 tall: at most 58 of scroll.
    assert_eq!(ui.list_scroll(list), Some(58.0));
    ui.set_list_scroll(list, -5.0);
    ui.layout(&fonts());
    assert_eq!(ui.list_scroll(list), Some(0.0));
}
