//! Pixel goldens: hashing rendered images and leaving a PNG behind when one doesn't match.

use engine_testkit::pixels::{Rasterizer, check_pixels, pixel_hash};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn image() -> Vec<u8> {
    (0..4 * 3 * 4).map(|i| (i * 7) as u8).collect()
}

#[test]
fn the_triangle_check_rejects_blank_and_spilled_images() {
    use engine_testkit::pixels::check_test_triangle;
    let size = (8, 6);
    let mut rgba: Vec<u8> = [0, 0, 0, 255].repeat(8 * 6);
    assert!(
        check_test_triangle(size, &rgba)
            .unwrap_err()
            .contains("middle")
    );
    let middle = ((3 * 8 + 4) * 4) as usize;
    rgba[middle] = 200;
    assert_eq!(check_test_triangle(size, &rgba), Ok(()));
    rgba[1] = 9;
    assert!(
        check_test_triangle(size, &rgba)
            .unwrap_err()
            .contains("corner")
    );
}

#[test]
fn the_hash_covers_size_and_every_byte() {
    let rgba = image();
    let h = pixel_hash((4, 3), &rgba);
    assert_eq!(h, pixel_hash((4, 3), &rgba));
    assert_ne!(h, pixel_hash((3, 4), &rgba), "same bytes, other shape");
    let mut changed = rgba.clone();
    changed[17] ^= 1;
    assert_ne!(h, pixel_hash((4, 3), &changed));
}

#[test]
fn a_matching_golden_passes() {
    let rgba = image();
    let golden = pixel_hash((4, 3), &rgba);
    assert_eq!(
        check_pixels(
            "matching",
            Rasterizer::Warp,
            (4, 3),
            &rgba,
            &[(Rasterizer::Lavapipe, 1), (Rasterizer::Warp, golden)]
        ),
        Ok(())
    );
}

#[test]
fn a_missing_or_wrong_golden_fails_and_names_the_actual_hash() {
    let rgba = image();
    let actual = format!("{:#018x}", pixel_hash((4, 3), &rgba));
    let missing = check_pixels("missing", Rasterizer::Warp, (4, 3), &rgba, &[]).unwrap_err();
    assert!(
        missing.contains("no golden") && missing.contains(&actual),
        "{missing}"
    );
    let wrong = check_pixels(
        "wrong",
        Rasterizer::Lavapipe,
        (4, 3),
        &rgba,
        &[(Rasterizer::Lavapipe, 5)],
    )
    .unwrap_err();
    assert!(
        wrong.contains(&actual) && wrong.contains("0x0000000000000005"),
        "{wrong}"
    );
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn a_failure_writes_the_image_as_a_png() {
    let rgba = image();
    let error = check_pixels("png-written", Rasterizer::Warp, (4, 3), &rgba, &[]).unwrap_err();
    let path = engine_testkit::pixels::failure_path("png-written", Rasterizer::Warp);
    assert!(error.contains(&path.display().to_string()), "{error}");
    let decoder = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(&path).unwrap()));
    let mut reader = decoder.read_info().unwrap();
    let mut buffer = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut buffer).unwrap();
    assert_eq!((info.width, info.height), (4, 3));
    assert_eq!(&buffer[..info.buffer_size()], &rgba[..]);
    std::fs::remove_file(path).unwrap();
}
