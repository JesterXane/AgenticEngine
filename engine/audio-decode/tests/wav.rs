//! M15 wave 2, reading WAV masters (`DECISIONS.md`, 2026-11-10, "Track G wave 2, M15 the asset
//! pipeline", Q22: audio recipes with WAV masters). Every file here is made in the test.

use engine_audio_decode::wav::{Sound, WavInfo, wav_info};

/// A WAV file: a `fmt ` chunk for `tag`, `channels`, `rate` and `bits`, then `data`.
fn wav(tag: u16, channels: u16, rate: u32, bits: u16, data: &[u8]) -> Vec<u8> {
    let block = channels * bits / 8;
    let mut fmt = Vec::new();
    fmt.extend(tag.to_le_bytes());
    fmt.extend(channels.to_le_bytes());
    fmt.extend(rate.to_le_bytes());
    fmt.extend((rate * u32::from(block)).to_le_bytes());
    fmt.extend(block.to_le_bytes());
    fmt.extend(bits.to_le_bytes());
    riff(&[(b"fmt ", fmt), (b"data", data.to_vec())])
}

fn riff(chunks: &[(&[u8; 4], Vec<u8>)]) -> Vec<u8> {
    let mut body = b"WAVE".to_vec();
    for (id, data) in chunks {
        body.extend(*id);
        body.extend((data.len() as u32).to_le_bytes());
        body.extend(data);
        if data.len() % 2 == 1 {
            body.push(0);
        }
    }
    let mut out = b"RIFF".to_vec();
    out.extend((body.len() as u32).to_le_bytes());
    out.extend(body);
    out
}

#[test]
fn sixteen_bit_stereo_reads_as_two_channels_from_minus_one_to_one() {
    // Three frames: full negative and full positive, half each way, and zero.
    let mut data = Vec::new();
    for (left, right) in [(i16::MIN, i16::MAX), (16384, -16384), (0, 0)] {
        data.extend(left.to_le_bytes());
        data.extend(right.to_le_bytes());
    }
    let bytes = wav(1, 2, 44_100, 16, &data);
    assert_eq!(
        wav_info(&bytes),
        Ok(WavInfo {
            rate: 44_100,
            channels: 2,
            bits: 16,
            float: false,
            frames: 3
        })
    );
    let sound = Sound::from_wav(&bytes).unwrap();
    assert_eq!(sound.rate(), 44_100);
    assert_eq!(sound.channels().len(), 2);
    assert_eq!(sound.channels()[0], [-1.0, 0.5, 0.0]);
    assert_eq!(sound.channels()[1], [32767.0 / 32768.0, -0.5, 0.0]);
    assert_eq!(sound.frames(), 3);
    assert_eq!(sound.seconds(), 3.0 / 44_100.0);
}

#[test]
fn other_sample_formats_read_to_the_same_scale() {
    // 24-bit: half scale is 0x400000.
    let data = [0x00, 0x00, 0x40, 0x00, 0x00, 0xc0];
    let sound = Sound::from_wav(&wav(1, 1, 48_000, 24, &data)).unwrap();
    assert_eq!(sound.channels()[0], [0.5, -0.5]);
    // 32-bit integers.
    let mut data = Vec::new();
    data.extend((1i32 << 30).to_le_bytes());
    data.extend(i32::MIN.to_le_bytes());
    let sound = Sound::from_wav(&wav(1, 1, 48_000, 32, &data)).unwrap();
    assert_eq!(sound.channels()[0], [0.5, -1.0]);
    // 32-bit floats are kept as they are, even past full scale.
    let mut data = Vec::new();
    data.extend(0.25f32.to_le_bytes());
    data.extend((-1.5f32).to_le_bytes());
    let bytes = wav(3, 1, 48_000, 32, &data);
    assert!(wav_info(&bytes).unwrap().float);
    assert_eq!(Sound::from_wav(&bytes).unwrap().channels()[0], [0.25, -1.5]);
    // 8-bit is unsigned, with silence at 128.
    let sound = Sound::from_wav(&wav(1, 1, 22_050, 8, &[128, 255, 0])).unwrap();
    assert_eq!(sound.channels()[0], [0.0, 127.0 / 128.0, -1.0]);
}

#[test]
fn the_extensible_format_and_other_chunks_are_read_through() {
    // WAVE_FORMAT_EXTENSIBLE: the real format tag is the start of the sub-format.
    let mut fmt = Vec::new();
    fmt.extend(0xfffeu16.to_le_bytes());
    fmt.extend(1u16.to_le_bytes());
    fmt.extend(48_000u32.to_le_bytes());
    fmt.extend((48_000u32 * 2).to_le_bytes());
    fmt.extend(2u16.to_le_bytes());
    fmt.extend(16u16.to_le_bytes());
    fmt.extend(22u16.to_le_bytes());
    fmt.extend(16u16.to_le_bytes());
    fmt.extend(4u32.to_le_bytes());
    fmt.extend(1u16.to_le_bytes());
    fmt.extend([0, 0, 0, 0, 0x10, 0, 0x80, 0, 0, 0xaa, 0, 0x38, 0x9b, 0x71]);
    // A chunk of odd length before the data is padded and passed over.
    let bytes = riff(&[
        (b"fmt ", fmt),
        (b"LIST", vec![1, 2, 3]),
        (b"data", 16384i16.to_le_bytes().to_vec()),
    ]);
    let sound = Sound::from_wav(&bytes).unwrap();
    assert_eq!(
        (sound.rate(), sound.channels()[0].clone()),
        (48_000, vec![0.5])
    );
}

#[test]
fn what_is_not_a_wav_the_engine_reads_is_refused_in_words() {
    let error = |bytes: &[u8]| Sound::from_wav(bytes).unwrap_err();
    assert!(error(b"not a wav at all").starts_with("not a WAV the engine can read: "));
    assert!(error(&wav(1, 2, 44_100, 16, &[0, 0, 0])).contains("whole number of frames"));
    assert!(
        error(&wav(85, 2, 44_100, 16, &[0; 4])).contains("format 85"),
        "MP3 in a WAV"
    );
    assert!(error(&wav(1, 0, 44_100, 16, &[])).contains("no channels"));
    assert!(error(&wav(1, 1, 0, 16, &[])).contains("sampling rate"));
    assert!(error(&wav(1, 1, 44_100, 12, &[0; 4])).contains("12-bit"));
    assert!(error(&riff(&[(b"data", vec![0; 4])])).contains("no `fmt ` chunk"));
    let no_data = riff(&[(b"fmt ", wav(1, 1, 44_100, 16, &[])[20..36].to_vec())]);
    assert!(error(&no_data).contains("no `data` chunk"));
    // A chunk that says it is longer than the file.
    let mut cut = wav(1, 1, 44_100, 16, &[0; 8]);
    cut.truncate(cut.len() - 4);
    assert!(error(&cut).contains("cut short"));
}

#[test]
fn a_sound_is_channels_of_one_length_at_one_rate() {
    assert!(Sound::new(48_000, vec![vec![0.0; 3], vec![0.0; 3]]).is_ok());
    assert!(Sound::new(48_000, vec![vec![0.0; 3], vec![0.0; 2]]).is_err());
    assert!(Sound::new(48_000, Vec::new()).is_err());
    assert!(Sound::new(0, vec![vec![0.0]]).is_err());
}

#[test]
fn a_sounds_peaks_are_the_lowest_and_highest_sample_in_each_column() {
    // For the contact sheet's picture of a sound (`DECISIONS.md`, 2026-11-11, "Track G, M15
    // sound on the contact sheet").
    let wave = vec![0.0, 0.5, 1.0, 0.5, 0.0, -0.5, -1.0, -0.5];
    let mono = Sound::new(8_000, vec![wave.clone()]).unwrap();
    assert_eq!(
        mono.peaks(4),
        [(0.0, 0.5), (0.5, 1.0), (-0.5, 0.0), (-1.0, -0.5)]
    );
    assert_eq!(mono.peaks(1), [(-1.0, 1.0)]);
    // Every channel counts: a column's peaks are over all of them.
    let other: Vec<f64> = wave.iter().map(|s| -s / 2.0).collect();
    let stereo = Sound::new(8_000, vec![wave, other]).unwrap();
    assert_eq!(
        stereo.peaks(4),
        [(-0.25, 0.5), (-0.5, 1.0), (-0.5, 0.25), (-1.0, 0.5)]
    );
    // More columns than samples: each column takes the sample it falls on.
    let short = Sound::new(8_000, vec![vec![0.25, -0.75]]).unwrap();
    assert_eq!(
        short.peaks(4),
        [(0.25, 0.25), (0.25, 0.25), (-0.75, -0.75), (-0.75, -0.75)]
    );
    // No samples, or no columns.
    let empty = Sound::new(8_000, vec![Vec::new()]).unwrap();
    assert_eq!(empty.peaks(3), [(0.0, 0.0); 3]);
    assert_eq!(mono.peaks(0), []);
}
