//! M15 wave 2, reading FLAC (`DECISIONS.md`, 2026-11-11, "Track G, M15 generated sound arrives
//! as FLAC": a FLAC reader in the engine, from the published format, so ComfyUI's files can be
//! taken in, measured and kept byte for byte).
//!
//! The format is RFC 9639, "Free Lossless Audio Codec (FLAC)" (December 2024), read on
//! 2026-11-11. The three example files and their decoded samples below are the RFC's own, from
//! its Appendix D.

use engine_audio_decode::flac::{FlacInfo, decode, flac_info};
use engine_audio_decode::wav::Sound;

fn bytes(hex: &str) -> Vec<u8> {
    let digits: Vec<u8> = hex
        .bytes()
        .filter(u8::is_ascii_hexdigit)
        .map(|c| (c as char).to_digit(16).unwrap() as u8)
        .collect();
    digits
        .chunks(2)
        .map(|pair| pair[0] << 4 | pair[1])
        .collect()
}

/// RFC 9639, D.1.1: two channels of one sample each, in verbatim subframes with wasted bits.
const EXAMPLE_1: &str = "664c 6143 8000 0022 1000 1000 0000 0f00 000f 0ac4 42f0 0000 \
    0001 3e84 b418 07dc 6903 0758 6a3d ad1a 2e0f fff8 6918 0000 bf03 58fd 0312 8baa 9a";

/// RFC 9639, D.2.1: a seek table, a comment and padding, then a frame of 16 samples with a
/// fixed predictor, a coded residual and side-right stereo, and a verbatim frame of 3.
const EXAMPLE_2: &str = "664c 6143 0000 0022 0010 0010 0000 1700 0044 0ac4 42f0 0000 \
    0013 d5b0 5649 75e9 8b8d 8b93 0422 757b 8103 0300 0012 0000 \
    0000 0000 0000 0000 0000 0000 0000 0010 0400 003a 2000 0000 \
    7265 6665 7265 6e63 6520 6c69 6246 4c41 4320 312e 332e 3320 \
    3230 3139 3038 3034 0100 0000 0e00 0000 5449 544c 453d d7a9 \
    d79c d795 d79d 8100 0006 0000 0000 0000 fff8 6998 000f 9912 \
    0867 0162 3d14 4299 8f5d f70d 6fe0 0c17 caeb 2100 0ee7 a77a \
    24a1 590c 1217 b603 097b 784f aa9a 33d2 85e0 70ad 5b1b 4851 \
    b401 0d99 d2cd 1a68 f1e6 b810 fff8 6918 0102 a402 c382 c40b \
    c14a 03ee 48dd 03b6 7c13 30";

/// RFC 9639, D.2.9: example 2's samples, interleaved, as signed 16-bit little-endian.
const EXAMPLE_2_PCM: &str = "8428 B617 7946 3129 5E3A 2722 D445 D128 0B3D B723 EB45 DF28 \
    723f 1E25 9D46 4929 B841 7026 5747 B829 8F43 8127 AEC7 14DF \
    9FC4 41DD 54C7 E4DE A5C4 40DD 1EC6 33DE 82C3 90DC 0BC4 02DD 4AC1 3EDB";

/// RFC 9639, D.3.1: one channel of 24 samples at 8 bits, with a linear predictor and a residual
/// in more than one partition.
const EXAMPLE_3: &str = "664c 6143 8000 0022 1000 1000 0000 1f00 001f 07d0 0070 0000 \
    0018 f8f9 e396 f5cb cfc6 dc80 7f99 7790 6b32 fff8 6802 0017 \
    e944 004f 6f31 3d10 47d2 27cb 6d09 0831 452b dc28 2222 8057 a3";

/// RFC 9639, D.3.4, the end of its MD5 walk-through: example 3's samples, one byte each.
const EXAMPLE_3_PCM: &str = "004F 6F4E 08C3 A6BC F32A 4335 0DE5 D2DA F40E 1813 06FC FB00";

#[test]
fn the_rfcs_first_example_decodes_to_its_two_samples() {
    let file = bytes(EXAMPLE_1);
    assert_eq!(
        flac_info(&file),
        Ok(FlacInfo {
            rate: 44_100,
            channels: 2,
            bits: 16,
            frames: 1
        })
    );
    let (info, channels) = decode(&file).unwrap();
    assert_eq!(info.frames, 1);
    // "The value is then ... 25588" and "... 10416" (D.1.4).
    assert_eq!(channels, [vec![25588], vec![10416]]);
}

#[test]
fn the_rfcs_second_example_decodes_to_its_nineteen_samples_a_channel() {
    let (info, channels) = decode(&bytes(EXAMPLE_2)).unwrap();
    assert_eq!(
        (info.rate, info.channels, info.bits, info.frames),
        (44_100, 2, 16, 19)
    );
    let pcm = bytes(EXAMPLE_2_PCM);
    let want: Vec<i32> = pcm
        .chunks(2)
        .map(|pair| i32::from(i16::from_le_bytes([pair[0], pair[1]])))
        .collect();
    let left: Vec<i32> = want.iter().copied().step_by(2).collect();
    let right: Vec<i32> = want.iter().copied().skip(1).step_by(2).collect();
    // The first rows of the RFC's Table 41, and the last sample of the verbatim frame.
    assert_eq!(&left[..3], [10372, 18041, 14942]);
    assert_eq!(&right[..3], [6070, 10545, 8743]);
    assert_eq!(
        right[16], -9072,
        "\"becomes -9072 after shifting left 1 bit\""
    );
    assert_eq!(channels, [left, right]);
}

#[test]
fn the_rfcs_third_example_decodes_through_its_linear_predictor() {
    let (info, channels) = decode(&bytes(EXAMPLE_3)).unwrap();
    assert_eq!(
        (info.rate, info.channels, info.bits, info.frames),
        (32_000, 1, 8, 24)
    );
    let want: Vec<i32> = bytes(EXAMPLE_3_PCM)
        .iter()
        .map(|byte| i32::from(*byte as i8))
        .collect();
    assert_eq!(
        &want[7..12],
        [-68, -13, 42, 67, 53],
        "as the RFC's Table 49 ends"
    );
    assert_eq!(channels, [want]);
}

#[test]
fn a_flac_file_becomes_sound_at_full_scale_from_minus_one_to_one() {
    let sound = Sound::from_flac(&bytes(EXAMPLE_1)).unwrap();
    assert_eq!(sound.rate(), 44_100);
    assert_eq!(sound.channels()[0], [25588.0 / 32768.0]);
    assert_eq!(sound.channels()[1], [10416.0 / 32768.0]);
    // Eight bits scale by 128.
    let mono = Sound::from_flac(&bytes(EXAMPLE_3)).unwrap();
    assert_eq!(mono.channels()[0][1], 79.0 / 128.0);
    assert_eq!(mono.frames(), 24);
}

#[test]
fn a_damaged_file_is_refused_in_words() {
    let error = |file: &[u8]| decode(file).unwrap_err();
    assert!(error(b"RIFF....WAVE").starts_with("not a FLAC the engine can read: "));
    // One bit wrong inside a frame's samples: the frame's check sum catches it.
    let mut flipped = bytes(EXAMPLE_2);
    flipped[0x9c] ^= 0x04;
    let said = error(&flipped);
    assert!(said.contains("check"), "{said}");
    // One bit wrong in a frame's header: its own check sum catches that.
    let mut header = bytes(EXAMPLE_1);
    header[0x2e] ^= 0x01;
    assert!(error(&header).contains("header"), "{}", error(&header));
    // Cut off mid-frame.
    let whole = bytes(EXAMPLE_3);
    assert!(error(&whole[..whole.len() - 5]).contains("cut short"));
    // The samples decode but aren't the ones the file's MD5 was made from.
    let mut wrong_md5 = bytes(EXAMPLE_1);
    wrong_md5[0x1a] ^= 0xff;
    assert!(error(&wrong_md5).contains("MD5"), "{}", error(&wrong_md5));
    // No stream information first.
    let mut no_info = bytes(EXAMPLE_1);
    no_info[4] = 0x81;
    assert!(
        error(&no_info).contains("stream information"),
        "{}",
        error(&no_info)
    );
}

#[test]
fn a_file_with_no_md5_recorded_is_still_read() {
    // "A value of 0 signifies that the value is not known" (RFC 9639, 8.2).
    let mut file = bytes(EXAMPLE_1);
    for byte in &mut file[0x1a..0x2a] {
        *byte = 0;
    }
    assert_eq!(decode(&file).unwrap().1, [vec![25588], vec![10416]]);
}

#[test]
fn a_flac_written_by_comfyui_decodes_to_the_wav_it_was_made_from() {
    // `fixtures/audio/tones.wav` was made in code on 2026-11-11: half a second of two channels
    // at 22.05 kHz, 16 bits. `tones.flac` is what the ComfyUI on the dev box (v0.44.0) wrote
    // when its Load Audio node read that WAV and its Save Audio node saved it. FLAC is
    // lossless, so every sample must come back exactly.
    let flac = include_bytes!("fixtures/audio/tones.flac");
    let wav = include_bytes!("fixtures/audio/tones.wav");
    assert_eq!(
        flac_info(flac),
        Ok(FlacInfo {
            rate: 22_050,
            channels: 2,
            bits: 16,
            frames: 11_025
        })
    );
    assert_eq!(
        Sound::from_flac(flac).unwrap(),
        Sound::from_wav(wav).unwrap()
    );
}
