//! The pixel-camera scene's layout: its art's sizes, and that the backdrop and the wall cover the
//! view all along the pan. Its pixels are checked by `pixel-camera-shots`.

use engine_render::image::Image;
use pixel_camera::{
    BACKDROP, BACKDROP_BASE, GROUND, LAMPLIGHTER, LANTERN, PARALLAX, PERIOD, REACH, VIEW, WALL,
    WALL_FROM, WALL_TILES, camera_at, palette,
};

#[test]
fn the_constants_match_the_art() {
    let size = |bytes: &[u8]| {
        let s = Image::decode_png(bytes).unwrap().size();
        (s.0 as f64, s.1 as f64)
    };
    assert_eq!(size(include_bytes!("../assets/night-town.png")), BACKDROP.1);
    assert_eq!(size(include_bytes!("../assets/stone-wall.png")), WALL.1);
    assert_eq!(
        size(include_bytes!("../assets/street-lantern.png")),
        LANTERN.1
    );
    assert_eq!(
        size(include_bytes!("../assets/lamplighter.png")),
        LAMPLIGHTER.1
    );
    let palette = palette().unwrap();
    assert!((16..=32).contains(&palette.len()));
}

#[test]
fn the_backdrop_and_the_wall_cover_the_view_all_along_the_pan() {
    let mut t = 0.0;
    while t < PERIOD {
        let camera = camera_at(t);
        assert!(camera.abs() <= REACH + 1e-9);
        let (left, right) = (camera - VIEW.0 / 2.0, camera + VIEW.0 / 2.0);
        let half = BACKDROP.1.0 / 2.0;
        assert!(
            camera * PARALLAX - half <= left && right <= camera * PARALLAX + half,
            "at {t}"
        );
        let wall_to = WALL_FROM + WALL_TILES as f64 * WALL.1.0;
        assert!(WALL_FROM <= left && right <= wall_to, "at {t}");
        t += 0.05;
    }
    // Down: the backdrop's top clears the view's, and the wall reaches past its bottom.
    assert!(BACKDROP_BASE - BACKDROP.1.1 <= -VIEW.1 / 2.0);
    // The backdrop's bottom is behind the wall.
    const { assert!(BACKDROP_BASE >= GROUND) };
    assert!(GROUND + WALL.1.1 >= VIEW.1 / 2.0);
}
