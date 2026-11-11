//! Fitting the game's logical view into a window or canvas surface.

use engine_platform::viewport::{Fit, IntegerFill, Rect, Viewport, fit};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

/// Meat Grinder's settings (`src/config.js`: 960x540, `display.maxScale` 4).
const MEAT_GRINDER: Fit = Fit::Fixed {
    width: 960.0,
    height: 540.0,
    max_scale: 4.0,
};

const WIDE: Fit = Fit::FixedHeight {
    height: 540.0,
    min_aspect: 4.0 / 3.0,
    max_aspect: 21.0 / 9.0,
    max_scale: 4.0,
};

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9
}

// Meat Grinder's tests/display.test.js cases. Its canvas size times the pixel ratio is the
// surface size in device pixels here.

#[test]
fn the_render_size_matches_the_device_pixels_covered() {
    let v = fit(MEAT_GRINDER, 960, 540);
    assert_eq!(v.render_size(), (960, 540));
    assert_eq!(v.render_scale, 1.0);
    // A laptop at 125%: 1280x720 CSS pixels.
    let v = fit(MEAT_GRINDER, 1600, 900);
    assert_eq!(v.render_size(), (1600, 900));
    assert!(near(v.render_scale, 1600.0 / 960.0));
    // Retina: 1440x810 at 2x.
    assert_eq!(fit(MEAT_GRINDER, 2880, 1620).render_size(), (2880, 1620));
}

#[test]
fn fixed_keeps_the_aspect_scaling_both_ways_the_same() {
    for (w, dpr) in [(1366.0, 1.0), (1111.0, 1.5), (777.0, 3.0)] {
        let width = f64::round(w * dpr) as u32;
        let height = f64::round(w * 9.0 / 16.0 * dpr) as u32;
        let v = fit(MEAT_GRINDER, width, height);
        let (rw, rh) = v.render_size();
        assert_eq!(rw, f64::round(960.0 * v.render_scale) as u32);
        assert_eq!(rh, f64::round(540.0 * v.render_scale) as u32);
    }
}

#[test]
fn the_render_scale_is_capped_but_the_drawn_area_still_fills() {
    // A 4K screen at 2x: 7680x4320 device pixels.
    let v = fit(MEAT_GRINDER, 7680, 4320);
    assert_eq!(v.render_scale, 4.0);
    assert_eq!(v.render_size(), (3840, 2160));
    assert_eq!(
        v.rect,
        Rect {
            x: 0,
            y: 0,
            width: 7680,
            height: 4320
        }
    );
    assert_eq!(v.display_scale, 8.0);
}

#[test]
fn an_empty_surface_still_renders_something() {
    // Not laid out yet, or minimized.
    let v = fit(MEAT_GRINDER, 0, 0);
    let (w, h) = v.render_size();
    assert!(w >= 1 && h >= 1);
    assert!(v.render_scale > 0.0);
    assert_eq!(v.rect.width, 0);
    assert_eq!(v.to_logical(10.0, 10.0), (0.0, 0.0), "no NaN");
}

#[test]
fn fixed_adds_bars_on_the_sides_or_top_and_bottom() {
    // A 16:10 Steam Deck screen: bars above and below.
    let v = fit(MEAT_GRINDER, 1280, 800);
    assert_eq!(
        v.rect,
        Rect {
            x: 0,
            y: 40,
            width: 1280,
            height: 720
        }
    );
    assert_eq!((v.width, v.height), (960.0, 540.0));
    // A 4:3 window: bars above and below too; an ultrawide one: bars at the sides.
    assert_eq!(fit(MEAT_GRINDER, 1024, 768).rect.y, 96);
    let v = fit(MEAT_GRINDER, 3440, 1440);
    assert_eq!(
        v.rect,
        Rect {
            x: 440,
            y: 0,
            width: 2560,
            height: 1440
        }
    );
}

#[test]
fn odd_leftovers_put_the_extra_pixel_after_the_image() {
    let v = fit(MEAT_GRINDER, 961, 541);
    assert_eq!(v.rect.x, 0);
    assert_eq!(v.rect.width, 961);
    assert_eq!(v.rect.height, 541);
    let v = fit(MEAT_GRINDER, 963, 540);
    assert_eq!(v.rect.x, 1, "(963 - 960) / 2 rounds down");
    assert_eq!(v.rect.width, 960);
}

#[test]
fn fixed_height_widens_the_view_with_the_window() {
    // 16:10: the view is 864 logical pixels wide, with no bars.
    let v = fit(WIDE, 1280, 800);
    assert!(near(v.width, 864.0));
    assert_eq!(v.height, 540.0);
    assert_eq!(
        v.rect,
        Rect {
            x: 0,
            y: 0,
            width: 1280,
            height: 800
        }
    );
    assert!(near(v.display_scale, 800.0 / 540.0));
    // 16:9.
    assert!(near(fit(WIDE, 1920, 1080).width, 960.0));
}

#[test]
fn fixed_height_bars_appear_past_the_aspect_limits() {
    // 32:9 is wider than 21:9: bars at the sides.
    let v = fit(WIDE, 3840, 1080);
    assert!(near(v.width, 1260.0));
    assert_eq!(v.rect.width, 2520);
    assert_eq!(v.rect.x, 660);
    // 1:1 is narrower than 4:3: bars above and below.
    let v = fit(WIDE, 1000, 1000);
    assert!(near(v.width, 720.0));
    assert_eq!(v.rect.height, 750);
    assert_eq!(v.rect.y, 125);
    // Empty: the narrowest view.
    let v = fit(WIDE, 0, 0);
    assert!(near(v.width, 720.0));
    assert!(v.render_size().0 >= 1);
}

#[test]
fn fixed_height_caps_the_render_scale_too() {
    let v = fit(WIDE, 7680, 4320);
    assert_eq!(v.render_scale, 4.0);
    assert_eq!(v.render_size(), (3840, 2160));
}

#[test]
fn device_pixels_map_to_logical_coordinates() {
    let v = fit(MEAT_GRINDER, 1280, 800); // drawn at (0, 40), 4/3 scale
    assert_eq!(v.to_logical(0.0, 40.0), (0.0, 0.0));
    let (x, y) = v.to_logical(640.0, 400.0);
    assert!(near(x, 480.0) && near(y, 270.0));
    // On a bar: outside the view, not clamped.
    let (_, y) = v.to_logical(0.0, 0.0);
    assert!(near(y, -30.0));
    // Lengths (wheel deltas) scale without the offset.
    assert!(near(v.length_to_logical(4.0), 3.0));
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
#[should_panic(expected = "aspect")]
fn bad_aspect_limits_are_rejected() {
    fit(
        Fit::FixedHeight {
            height: 540.0,
            min_aspect: 2.0,
            max_aspect: 1.0,
            max_scale: 4.0,
        },
        100,
        100,
    );
}

#[test]
fn viewports_compare_by_value() {
    let a: Viewport = fit(MEAT_GRINDER, 1280, 800);
    assert_eq!(a, fit(MEAT_GRINDER, 1280, 800));
    assert_ne!(a, fit(MEAT_GRINDER, 1290, 800));
}

// The safe area (track G, M1: insets from the host, the page at `viewport-fit=cover`).

use engine_platform::viewport::{Insets, SafeArea};

#[test]
fn a_fitted_view_starts_with_no_safe_insets() {
    let v = fit(MEAT_GRINDER, 1280, 800);
    assert_eq!(v.safe, Insets::ZERO);
    assert_eq!(v.safe_rect(), (0.0, 0.0, 960.0, 540.0));
}

#[test]
fn insets_inside_the_view_become_logical_pixels() {
    // A 960x540 view filling a 1920x1080 surface: 2 device pixels per logical pixel. A notch
    // on the left of a landscape phone, and a home bar at the bottom.
    let v = fit(MEAT_GRINDER, 1920, 1080).with_safe_area(
        (1920, 1080),
        SafeArea {
            top: 0,
            right: 0,
            bottom: 42,
            left: 120,
        },
    );
    assert_eq!(
        v.safe,
        Insets {
            top: 0.0,
            right: 0.0,
            bottom: 21.0,
            left: 60.0,
        }
    );
    assert_eq!(v.safe_rect(), (60.0, 0.0, 900.0, 519.0));
}

#[test]
fn insets_covered_by_bars_leave_the_view_alone() {
    // 1280x800 shows the 960x540 view at (0, 40), 4/3 device pixels per logical pixel: a top
    // inset of 30 device pixels lies inside the top bar, and one of 60 reaches 20 into the view.
    let surface = (1280, 800);
    let v = fit(MEAT_GRINDER, 1280, 800);
    let within_bar = v.with_safe_area(
        surface,
        SafeArea {
            top: 30,
            ..SafeArea::ZERO
        },
    );
    assert_eq!(within_bar.safe, Insets::ZERO);
    let past_bar = v.with_safe_area(
        surface,
        SafeArea {
            top: 60,
            ..SafeArea::ZERO
        },
    );
    assert!(
        (past_bar.safe.top - 15.0).abs() < 1e-9,
        "{:?}",
        past_bar.safe
    );
    let right = v.with_safe_area(
        surface,
        SafeArea {
            right: 100,
            ..SafeArea::ZERO
        },
    );
    assert_eq!(right.safe.right, 75.0, "no bar at the sides");
}

#[test]
fn insets_never_cover_more_than_the_view() {
    let v = fit(MEAT_GRINDER, 1920, 1080).with_safe_area(
        (1920, 1080),
        SafeArea {
            top: 5000,
            right: 0,
            bottom: 5000,
            left: 0,
        },
    );
    let (_, _, w, h) = v.safe_rect();
    assert!(h >= 0.0 && w == 960.0, "{:?}", v.safe_rect());
    assert!(v.safe.top + v.safe.bottom <= 540.0);
}

#[test]
fn an_empty_surface_has_no_insets() {
    let v = fit(MEAT_GRINDER, 0, 0).with_safe_area(
        (0, 0),
        SafeArea {
            top: 10,
            right: 10,
            bottom: 10,
            left: 10,
        },
    );
    assert_eq!(v.safe, Insets::ZERO);
}

// The integer fit for pixel art (`DECISIONS.md`, "3b-C step 1").

const CELESTE: (f64, f64) = (320.0, 180.0);

fn integer(fill: IntegerFill) -> Fit {
    Fit::Integer {
        width: CELESTE.0,
        height: CELESTE.1,
        fill,
    }
}

#[test]
fn an_integer_fit_uses_the_largest_whole_scale_with_bars() {
    // 1920x1200: 6x fits (1920x1080), 7x doesn't; 60 px bars top and bottom.
    let v = fit(integer(IntegerFill::Bars), 1920, 1200);
    assert_eq!(v.display_scale, 6.0);
    assert_eq!(v.render_scale, 6.0);
    assert_eq!((v.width, v.height), CELESTE);
    assert_eq!(
        v.rect,
        Rect {
            x: 0,
            y: 60,
            width: 1920,
            height: 1080,
        }
    );
    assert_eq!(v.render_size(), (1920, 1080));
    // Just short of the next step stays at the lower one.
    let v = fit(integer(IntegerFill::Bars), 2239, 1259);
    assert_eq!(v.display_scale, 6.0);
    // Exactly 7x.
    assert_eq!(
        fit(integer(IntegerFill::Bars), 2240, 1260).display_scale,
        7.0
    );
}

#[test]
fn an_integer_fit_never_scales_by_a_fraction_however_the_surface_is_shaped() {
    for (w, h) in [
        (1366, 768),
        (2560, 1440),
        (1280, 1024),
        (3440, 1440),
        (800, 1280),
    ] {
        for fill in [IntegerFill::Bars, IntegerFill::Expand] {
            let v = fit(integer(fill), w, h);
            assert_eq!(v.display_scale.fract(), 0.0, "{w}x{h} {fill:?}");
            assert_eq!(v.render_scale, v.display_scale);
            // The drawn area is whole logical pixels, each a whole block, inside the surface.
            assert_eq!(v.rect.width as f64, v.width * v.display_scale);
            assert_eq!(v.rect.height as f64, v.height * v.display_scale);
            assert!(v.rect.x + v.rect.width <= w && v.rect.y + v.rect.height <= h);
        }
    }
}

#[test]
fn expand_grows_the_view_by_whole_logical_pixels_instead_of_bars() {
    // 1920x1200 at 6x: 320x200 logical pixels, filling it exactly.
    let v = fit(integer(IntegerFill::Expand), 1920, 1200);
    assert_eq!(v.display_scale, 6.0);
    assert_eq!((v.width, v.height), (320.0, 200.0));
    assert_eq!(
        v.rect,
        Rect {
            x: 0,
            y: 0,
            width: 1920,
            height: 1200,
        }
    );
    // 1366x768 at 4x: 341x192, with 1 px of bar left over across (1366 - 1364) and none down.
    let v = fit(integer(IntegerFill::Expand), 1366, 768);
    assert_eq!(v.display_scale, 4.0);
    assert_eq!((v.width, v.height), (341.0, 192.0));
    assert_eq!(
        (v.rect.x, v.rect.y, v.rect.width, v.rect.height),
        (1, 0, 1364, 768)
    );
    // Never smaller than the logical size.
    for (w, h) in [(1366, 768), (3440, 1440), (800, 1280)] {
        let v = fit(integer(IntegerFill::Expand), w, h);
        assert!(v.width >= CELESTE.0 && v.height >= CELESTE.1, "{w}x{h}");
    }
}

#[test]
fn a_surface_smaller_than_the_logical_size_falls_back_to_a_plain_fit() {
    let v = fit(integer(IntegerFill::Bars), 300, 150);
    assert!(v.display_scale < 1.0);
    assert_eq!((v.width, v.height), CELESTE);
    assert_eq!(v.render_scale, v.display_scale);
    assert!(v.rect.width <= 300 && v.rect.height <= 150);
    // An empty surface too.
    let v = fit(integer(IntegerFill::Expand), 0, 0);
    assert_eq!(v.display_scale, 0.0);
    assert_eq!(v.render_size(), (320, 180));
}

// Points (track G, M2 step 5; `DECISIONS.md`, "Track G wave 2: M2 ...": sizes in points). A
// point is a CSS pixel on the web: the window's scale factor is its size in device pixels.

#[test]
fn a_point_is_one_logical_pixel_until_the_host_gives_a_scale_factor() {
    assert_eq!(fit(MEAT_GRINDER, 1920, 1080).point, 1.0);
    assert_eq!(fit(WIDE, 2556, 1179).point, 1.0);
}

#[test]
fn a_points_size_is_the_scale_factor_over_the_display_scale() {
    // 960x540 filling 1920x1080: 2 device pixels per logical pixel.
    let v = fit(MEAT_GRINDER, 1920, 1080);
    assert_eq!(v.with_scale_factor(1.0).point, 0.5);
    assert_eq!(v.with_scale_factor(2.0).point, 1.0);
    assert_eq!(v.with_scale_factor(3.0).point, 1.5);
    // A phone held sideways: 2556x1179 device pixels at 3 to the point, a 540-row view.
    let phone = fit(WIDE, 2556, 1179).with_scale_factor(3.0);
    assert!(near(phone.point, 3.0 / (1179.0 / 540.0)), "{}", phone.point);
    // So 44 points are 132 device pixels there, whatever the game's logical size.
    assert!(near(44.0 * phone.point * phone.display_scale, 132.0));
}

#[test]
fn a_bad_scale_factor_or_an_empty_surface_leaves_a_point_at_one() {
    let v = fit(MEAT_GRINDER, 1920, 1080);
    for bad in [0.0, -2.0, f64::NAN, f64::INFINITY] {
        assert_eq!(v.with_scale_factor(bad).point, 1.0, "{bad}");
    }
    assert_eq!(fit(MEAT_GRINDER, 0, 0).with_scale_factor(2.0).point, 1.0);
}

#[test]
fn the_safe_area_and_the_point_keep_each_other() {
    let area = SafeArea {
        top: 0,
        right: 0,
        bottom: 42,
        left: 120,
    };
    let v = fit(MEAT_GRINDER, 1920, 1080)
        .with_scale_factor(3.0)
        .with_safe_area((1920, 1080), area);
    assert_eq!(v.point, 1.5);
    let w = fit(MEAT_GRINDER, 1920, 1080)
        .with_safe_area((1920, 1080), area)
        .with_scale_factor(3.0);
    assert_eq!(v, w);
    assert_eq!(w.safe.left, 60.0);
}
