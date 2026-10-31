//! Images: straight-alpha sRGB RGBA8 input, PNG decoding, and premultiplying in linear light.

use engine_render::color::Color;
use engine_render::image::{Image, premultiply};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[test]
fn an_image_needs_four_bytes_per_pixel_and_a_nonzero_size() {
    let image = Image::new((2, 3), vec![7; 24]).unwrap();
    assert_eq!(image.size(), (2, 3));
    assert_eq!(image.rgba(), &[7; 24][..]);
    assert!(Image::new((2, 3), vec![7; 23]).unwrap_err().contains("24"));
    assert!(Image::new((0, 3), vec![]).is_err());
    assert!(Image::new((3, 0), vec![]).is_err());
}

#[test]
fn opaque_pixels_are_unchanged() {
    for v in 0..=255 {
        assert_eq!(
            premultiply([v, 255 - v, v / 2, 255]),
            [v, 255 - v, v / 2, 255]
        );
    }
}

#[test]
fn transparent_pixels_become_zero() {
    assert_eq!(premultiply([200, 100, 50, 0]), [0, 0, 0, 0]);
}

#[test]
fn premultiplying_happens_in_linear_light() {
    // White at alpha 128/255 is 0.502 in linear light, which sRGB stores as
    // 255 * (1.055 * 0.502^(1/2.4) - 0.055) = 187.9, so 188, not 128.
    let a = 128;
    assert_eq!(premultiply([255, 255, 255, a]), [188, 188, 188, a]);
    // Black stays black at any alpha.
    assert_eq!(premultiply([0, 0, 0, a]), [0, 0, 0, a]);
}

#[test]
fn colors_encode_premultiplied() {
    assert_eq!(Color::WHITE.to_srgb8_premultiplied(), [255, 255, 255, 255]);
    assert_eq!(Color::TRANSPARENT.to_srgb8_premultiplied(), [0, 0, 0, 0]);
    assert_eq!(
        Color::linear(1.0, 0.0, 1.0, 128.0 / 255.0).to_srgb8_premultiplied(),
        [188, 0, 188, 128]
    );
}

#[test]
fn premultiplying_matches_the_color_type_for_every_alpha() {
    for a in [1, 17, 64, 128, 200, 254] {
        for v in [0, 1, 10, 100, 128, 254, 255] {
            let c = Color::srgb8(v, v, v, a);
            let expected = c.to_srgb8_premultiplied();
            assert_eq!(premultiply([v, v, v, a]), expected, "v {v} a {a}");
        }
    }
}

fn encode_png(
    size: (u32, u32),
    color: png::ColorType,
    depth: png::BitDepth,
    palette: Option<(&[u8], &[u8])>,
    data: &[u8],
) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, size.0, size.1);
    encoder.set_color(color);
    encoder.set_depth(depth);
    if let Some((rgb, alpha)) = palette {
        encoder.set_palette(rgb.to_vec());
        encoder.set_trns(alpha.to_vec());
    }
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(data).unwrap();
    writer.finish().unwrap();
    bytes
}

fn decoded(bytes: &[u8]) -> Image {
    Image::decode_png(bytes).unwrap_or_else(|e| panic!("{e}"))
}

#[test]
fn png_rgba_decodes_as_is() {
    let data = [10, 20, 30, 40, 50, 60, 70, 80];
    let image = decoded(&encode_png(
        (2, 1),
        png::ColorType::Rgba,
        png::BitDepth::Eight,
        None,
        &data,
    ));
    assert_eq!(image.size(), (2, 1));
    assert_eq!(image.rgba(), &data[..]);
}

#[test]
fn png_rgb_gets_opaque_alpha() {
    let image = decoded(&encode_png(
        (1, 2),
        png::ColorType::Rgb,
        png::BitDepth::Eight,
        None,
        &[1, 2, 3, 4, 5, 6],
    ));
    assert_eq!(image.size(), (1, 2));
    assert_eq!(image.rgba(), &[1, 2, 3, 255, 4, 5, 6, 255][..]);
}

#[test]
fn png_grey_and_grey_alpha_expand_to_rgba() {
    let grey = decoded(&encode_png(
        (2, 1),
        png::ColorType::Grayscale,
        png::BitDepth::Eight,
        None,
        &[9, 200],
    ));
    assert_eq!(grey.rgba(), &[9, 9, 9, 255, 200, 200, 200, 255][..]);
    let grey_alpha = decoded(&encode_png(
        (1, 1),
        png::ColorType::GrayscaleAlpha,
        png::BitDepth::Eight,
        None,
        &[77, 33],
    ));
    assert_eq!(grey_alpha.rgba(), &[77, 77, 77, 33][..]);
}

#[test]
fn png_low_bit_grey_expands_to_full_range() {
    // Two 1-bit pixels: black, white.
    let image = decoded(&encode_png(
        (2, 1),
        png::ColorType::Grayscale,
        png::BitDepth::One,
        None,
        &[0b0100_0000],
    ));
    assert_eq!(image.rgba(), &[0, 0, 0, 255, 255, 255, 255, 255][..]);
}

#[test]
fn png_palettes_expand_with_their_transparency() {
    let image = decoded(&encode_png(
        (2, 1),
        png::ColorType::Indexed,
        png::BitDepth::Eight,
        Some((&[255, 0, 0, 0, 0, 255], &[128])),
        &[0, 1],
    ));
    assert_eq!(image.rgba(), &[255, 0, 0, 128, 0, 0, 255, 255][..]);
}

#[test]
fn png_16_bit_is_reduced_to_8_bit() {
    // One RGBA16 pixel, big-endian: the high byte of each channel is kept.
    let image = decoded(&encode_png(
        (1, 1),
        png::ColorType::Rgba,
        png::BitDepth::Sixteen,
        None,
        &[0x12, 0x34, 0xab, 0xcd, 0x00, 0xff, 0xff, 0x00],
    ));
    assert_eq!(image.rgba(), &[0x12, 0xab, 0x00, 0xff][..]);
}

#[test]
fn a_corrupt_png_is_an_error() {
    assert!(Image::decode_png(b"not a png").unwrap_err().contains("PNG"));
    let mut bytes = encode_png(
        (2, 2),
        png::ColorType::Rgba,
        png::BitDepth::Eight,
        None,
        &[1; 16],
    );
    bytes.truncate(bytes.len() - 20);
    assert!(Image::decode_png(&bytes).is_err());
}
