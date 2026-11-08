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

#[test]
fn webgpu_goldens_are_pinned_to_the_development_gpus_vendor_and_architecture() {
    use engine_testkit::pixels::{WEBGPU_PIN, webgpu_rasterizer};
    assert_eq!(WEBGPU_PIN, ("intel", "xe-lpg"));
    assert_eq!(webgpu_rasterizer("intel", "xe-lpg"), Rasterizer::WebGpu);
    assert_eq!(
        webgpu_rasterizer("intel", "gen-12lp"),
        Rasterizer::WebGpuUnpinned
    );
    assert_eq!(
        webgpu_rasterizer("nvidia", "xe-lpg"),
        Rasterizer::WebGpuUnpinned
    );
    assert_eq!(webgpu_rasterizer("", ""), Rasterizer::WebGpuUnpinned);
}

#[test]
fn an_unpinned_webgpu_adapter_skips_its_goldens() {
    let rgba = image();
    let goldens = [(Rasterizer::Warp, 1)];
    assert_eq!(
        check_pixels(
            "unpinned",
            Rasterizer::WebGpuUnpinned,
            (4, 3),
            &rgba,
            &goldens
        ),
        Ok(())
    );
    // The pinned one still needs its golden.
    let error = check_pixels("pinned", Rasterizer::WebGpu, (4, 3), &rgba, &goldens).unwrap_err();
    assert!(error.contains("no golden"), "{error}");
}

#[test]
fn browser_tests_run_on_swiftshader_unless_built_for_webgpu() {
    // `cargo test` sets no ENGINE_BROWSER_GPU; `cargo xtask check`'s WebGPU step sets "webgpu".
    assert_eq!(
        engine_testkit::pixels::browser_webgpu(),
        option_env!("ENGINE_BROWSER_GPU") == Some("webgpu")
    );
}

#[test]
fn base64_matches_rfc_4648s_examples() {
    use engine_testkit::pixels::base64;
    // RFC 4648 section 10's test vectors.
    let cases = [
        ("", ""),
        ("f", "Zg=="),
        ("fo", "Zm8="),
        ("foo", "Zm9v"),
        ("foob", "Zm9vYg=="),
        ("fooba", "Zm9vYmE="),
        ("foobar", "Zm9vYmFy"),
    ];
    for (plain, encoded) in cases {
        assert_eq!(base64(plain.as_bytes()), encoded, "{plain:?}");
    }
}

/// In the browser a failure can't write a file, so it carries the image as a PNG data URL.
#[cfg(target_arch = "wasm32")]
#[test]
fn a_browser_failure_carries_the_image_as_a_data_url() {
    let rgba = image();
    let error = check_pixels("data-url", Rasterizer::SwiftShader, (4, 3), &rgba, &[]).unwrap_err();
    assert!(
        error.contains("data:image/png;base64,iVBORw0KGgo"),
        "{error}"
    );
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn float_pixels_hash_their_bytes_and_fail_with_an_8_bit_preview() {
    use engine_testkit::pixels::check_preview;
    // 4×3 pixels of 8 bytes each (as an Rgba16Float target reads back), and their preview.
    let bytes: Vec<u8> = (0..4 * 3 * 8).map(|i| (i * 5) as u8).collect();
    let preview = image();
    let hash = pixel_hash((4, 3), &bytes);
    let goldens = [(Rasterizer::Warp, hash)];
    assert_eq!(
        check_preview(
            "float",
            Rasterizer::Warp,
            (4, 3),
            &bytes,
            &preview,
            &goldens
        ),
        Ok(())
    );
    // The preview isn't what's hashed.
    let wrong = [(Rasterizer::Warp, pixel_hash((4, 3), &preview))];
    let error = check_preview(
        "float-png",
        Rasterizer::Warp,
        (4, 3),
        &bytes,
        &preview,
        &wrong,
    )
    .unwrap_err();
    assert!(error.contains(&format!("{hash:#018x}")), "{error}");
    let path = engine_testkit::pixels::failure_path("float-png", Rasterizer::Warp);
    let decoder = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(&path).unwrap()));
    let mut reader = decoder.read_info().unwrap();
    let mut buffer = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut buffer).unwrap();
    assert_eq!(&buffer[..info.buffer_size()], &preview[..]);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn native_tests_run_on_the_rasterizers_the_runner_names() {
    // `DECISIONS.md`, "Test speed": `cargo xtask test` runs each native GPU test once per
    // rasterizer through `ENGINE_RASTERIZERS`; unset, a test runs on both.
    use engine_testkit::pixels::rasterizers_named;
    let both = vec![Rasterizer::Warp, Rasterizer::Lavapipe];
    assert_eq!(rasterizers_named(None), Ok(both.clone()));
    assert_eq!(rasterizers_named(Some("")), Ok(both.clone()));
    assert_eq!(rasterizers_named(Some("warp")), Ok(vec![Rasterizer::Warp]));
    assert_eq!(
        rasterizers_named(Some("lavapipe")),
        Ok(vec![Rasterizer::Lavapipe])
    );
    assert_eq!(
        rasterizers_named(Some("lavapipe,warp")),
        Ok(vec![Rasterizer::Lavapipe, Rasterizer::Warp])
    );
    let e = rasterizers_named(Some("swiftshader")).unwrap_err();
    assert!(e.contains("swiftshader") && e.contains("warp"), "{e}");
}
