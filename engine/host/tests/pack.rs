//! The asset pack format (track G, M16 step 1): an index of names, sizes and hashes, then the
//! files. Round trips, and damaged, short and unknown packs rejected; natively and as Wasm.

use engine_core::xxh3::xxh3_64;
use engine_host::pack::{Pack, PackError, read_index, write_pack};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn sample() -> Vec<u8> {
    write_pack(&[
        ("title/logo.ktx2", &b"logo bytes"[..]),
        ("title/font.msdf.txt", b"agentic-msdf 1\n"),
        ("empty.bin", b""),
    ])
    .unwrap()
}

#[test]
fn a_written_pack_reads_back_every_file_by_name() {
    let pack = Pack::parse(sample()).unwrap();
    assert_eq!(
        pack.names(),
        ["empty.bin", "title/font.msdf.txt", "title/logo.ktx2"],
        "sorted"
    );
    assert_eq!(pack.get("title/logo.ktx2").unwrap(), b"logo bytes");
    assert_eq!(pack.get("empty.bin").unwrap(), b"");
    assert_eq!(
        pack.get("missing"),
        Err(PackError::Missing("missing".into()))
    );
}

#[test]
fn the_index_lists_sizes_and_xxh3_hashes() {
    let bytes = sample();
    let index = read_index(&bytes).unwrap();
    let logo = index
        .entries
        .iter()
        .find(|e| e.name == "title/logo.ktx2")
        .unwrap();
    assert_eq!(logo.size, 10);
    assert_eq!(logo.hash, xxh3_64(b"logo bytes"));
    assert_eq!(index.total, bytes.len() as u64);
    assert_eq!(
        &bytes[logo.offset as usize..(logo.offset + logo.size) as usize],
        b"logo bytes"
    );
}

#[test]
fn the_layout_is_magic_version_count_entries_checksum_then_data() {
    let bytes = write_pack(&[("a", &b"xyz"[..])]).unwrap();
    assert_eq!(&bytes[..8], b"AGNTPACK");
    assert_eq!(
        u32::from_le_bytes(bytes[8..12].try_into().unwrap()),
        1,
        "format"
    );
    assert_eq!(
        u32::from_le_bytes(bytes[12..16].try_into().unwrap()),
        1,
        "entries"
    );
    // One entry: a u16 name length, the name, a u64 size and a u64 hash.
    assert_eq!(u16::from_le_bytes(bytes[16..18].try_into().unwrap()), 1);
    assert_eq!(&bytes[18..19], b"a");
    assert_eq!(u64::from_le_bytes(bytes[19..27].try_into().unwrap()), 3);
    assert_eq!(
        u64::from_le_bytes(bytes[27..35].try_into().unwrap()),
        xxh3_64(b"xyz")
    );
    let checksum = u64::from_le_bytes(bytes[35..43].try_into().unwrap());
    assert_eq!(checksum, xxh3_64(&bytes[..35]));
    assert_eq!(&bytes[43..], b"xyz");
}

#[test]
fn the_index_can_be_read_from_the_start_of_a_download() {
    let bytes = sample();
    let index = read_index(&bytes).unwrap();
    let start = index.data_start as usize;
    assert_eq!(
        read_index(&bytes[..start]).unwrap(),
        index,
        "no data needed"
    );
    match read_index(&bytes[..start - 1]) {
        Err(PackError::Short { .. }) => {}
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_short_pack_is_rejected() {
    let bytes = sample();
    for cut in [0, 7, 15, bytes.len() - 1] {
        assert!(
            matches!(
                Pack::parse(bytes[..cut].to_vec()),
                Err(PackError::Short { .. })
            ),
            "cut at {cut}"
        );
    }
}

#[test]
fn a_pack_with_extra_bytes_is_rejected() {
    let mut bytes = sample();
    bytes.push(0);
    assert!(matches!(Pack::parse(bytes), Err(PackError::Length { .. })));
}

#[test]
fn something_else_is_not_a_pack() {
    assert_eq!(
        Pack::parse(b"<!doctype html><title>404</title>".to_vec()).err(),
        Some(PackError::NotAPack)
    );
}

#[test]
fn an_unknown_format_is_rejected() {
    let mut bytes = sample();
    bytes[8] = 2;
    assert_eq!(Pack::parse(bytes).err(), Some(PackError::UnknownFormat(2)));
}

#[test]
fn a_damaged_index_fails_its_checksum() {
    let mut bytes = sample();
    // A byte of the first name.
    bytes[18] ^= 1;
    assert!(matches!(Pack::parse(bytes), Err(PackError::BadIndex(_))));
}

#[test]
fn a_damaged_file_is_caught_when_read() {
    let bytes = sample();
    let index = read_index(&bytes).unwrap();
    let logo = index
        .entries
        .iter()
        .find(|e| e.name == "title/logo.ktx2")
        .unwrap()
        .clone();
    let mut damaged = bytes.clone();
    damaged[logo.offset as usize] ^= 0x40;
    let pack = Pack::parse(damaged).unwrap();
    assert_eq!(
        pack.get("title/logo.ktx2"),
        Err(PackError::Damaged("title/logo.ktx2".into()))
    );
    assert!(pack.get("empty.bin").is_ok(), "the others still read");
}

#[test]
fn names_must_be_relative_paths_without_dot_segments_and_unique() {
    for bad in ["", "/abs", "a//b", "a/../b", "./a", "a\\b", "a/"] {
        assert!(write_pack(&[(bad, &b""[..])]).is_err(), "{bad:?}");
    }
    assert!(
        write_pack(&[("a", &b"1"[..]), ("a", b"2")]).is_err(),
        "duplicate"
    );
}

#[test]
fn a_pack_lends_its_files_to_the_packed_atlas_loader() {
    let pack = Pack::parse(sample()).unwrap();
    let files = pack.lookup();
    assert_eq!(files("title/logo.ktx2"), Some(b"logo bytes".to_vec()));
    assert_eq!(files("missing"), None);
}
