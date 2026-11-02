//! A stored (uncompressed) zip writer for the itch.io upload (`DECISIONS.md`, "3b-P gate, itch.io
//! packaging"): local file headers, the data, a central directory and its end record, as in
//! PKWARE's APPNOTE.TXT, with CRC-32 (the IEEE polynomial, reflected, 0xEDB88320).

/// CRC-32 of `bytes` (IEEE, as zip uses).
pub fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &byte in bytes {
        crc ^= byte as u32;
        for _ in 0..8 {
            crc = if crc & 1 == 1 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

/// itch.io's limits for an HTML5 upload: at most 1,000 files, names (with their path) at most 240
/// characters (its HTML5 docs).
const MAX_ENTRIES: usize = 1000;
const MAX_NAME: usize = 240;
/// Every entry's date: 1980-01-01 at midnight (DOS time), so the archive is the same every build.
const DOS_DATE: u16 = (1 << 5) | 1;

/// A zip of `entries` (name, bytes), stored without compression, in the order given. Names are
/// relative paths with `/` separators.
pub fn stored_zip(entries: &[(&str, &[u8])]) -> Result<Vec<u8>, String> {
    if entries.is_empty() || entries.len() > MAX_ENTRIES {
        return Err(format!(
            "a zip holds 1 to {MAX_ENTRIES} entries, not {}",
            entries.len()
        ));
    }
    let mut out = Vec::new();
    let mut central = Vec::new();
    for (name, data) in entries {
        let bad = name.is_empty()
            || name.len() > MAX_NAME
            || name.starts_with('/')
            || name.contains('\\')
            || name.split('/').any(|part| part == "..");
        if bad {
            return Err(format!(
                "`{name}` isn't a relative path of at most {MAX_NAME} characters"
            ));
        }
        let size = u32::try_from(data.len()).map_err(|_| format!("`{name}` is over 4 GiB"))?;
        let offset = u32::try_from(out.len()).map_err(|_| "the zip is over 4 GiB".to_string())?;
        let crc = crc32(data);
        let name_len = name.len() as u16;
        // Version 2.0, UTF-8 names (bit 11), stored (method 0), the fixed date.
        let common = |b: &mut Vec<u8>| {
            for v in [20u16, 0x0800, 0, 0, DOS_DATE] {
                b.extend(v.to_le_bytes());
            }
            for v in [crc, size, size] {
                b.extend(v.to_le_bytes());
            }
            b.extend(name_len.to_le_bytes());
        };
        out.extend(0x0403_4b50u32.to_le_bytes());
        common(&mut out);
        out.extend(0u16.to_le_bytes());
        out.extend(name.as_bytes());
        out.extend_from_slice(data);
        central.extend(0x0201_4b50u32.to_le_bytes());
        central.extend(20u16.to_le_bytes());
        common(&mut central);
        for v in [0u16, 0, 0, 0] {
            central.extend(v.to_le_bytes());
        }
        central.extend(0u32.to_le_bytes());
        central.extend(offset.to_le_bytes());
        central.extend(name.as_bytes());
    }
    let central_at = out.len() as u32;
    let central_size = central.len() as u32;
    out.extend(central);
    out.extend(0x0605_4b50u32.to_le_bytes());
    let count = entries.len() as u16;
    for v in [0u16, 0, count, count] {
        out.extend(v.to_le_bytes());
    }
    out.extend(central_size.to_le_bytes());
    out.extend(central_at.to_le_bytes());
    out.extend(0u16.to_le_bytes());
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc32_matches_the_standard_check_value() {
        // The CRC-32 check value: "123456789" gives 0xCBF43926.
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(crc32(b""), 0);
    }

    fn u16_at(b: &[u8], i: usize) -> u16 {
        u16::from_le_bytes([b[i], b[i + 1]])
    }

    fn u32_at(b: &[u8], i: usize) -> u32 {
        u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]])
    }

    /// Reads a stored zip back through its central directory: each entry's name and bytes.
    fn read(zip: &[u8]) -> Vec<(String, Vec<u8>)> {
        let end = zip.len() - 22;
        assert_eq!(u32_at(zip, end), 0x0605_4b50, "the end record's signature");
        let count = u16_at(zip, end + 10) as usize;
        let mut at = u32_at(zip, end + 16) as usize;
        let mut out = Vec::new();
        for _ in 0..count {
            assert_eq!(u32_at(zip, at), 0x0201_4b50, "a central entry's signature");
            assert_eq!(u16_at(zip, at + 10), 0, "stored, no compression");
            let crc = u32_at(zip, at + 16);
            let size = u32_at(zip, at + 20) as usize;
            assert_eq!(u32_at(zip, at + 24) as usize, size, "stored: sizes match");
            let name_len = u16_at(zip, at + 28) as usize;
            let local = u32_at(zip, at + 42) as usize;
            let name = String::from_utf8(zip[at + 46..at + 46 + name_len].to_vec()).unwrap();
            assert_eq!(
                u32_at(zip, local),
                0x0403_4b50,
                "a local header's signature"
            );
            let local_name = u16_at(zip, local + 26) as usize;
            let extra = u16_at(zip, local + 28) as usize;
            let data_at = local + 30 + local_name + extra;
            let data = zip[data_at..data_at + size].to_vec();
            assert_eq!(crc32(&data), crc, "{name}'s CRC");
            out.push((name, data));
            at += 46 + name_len;
        }
        out
    }

    #[test]
    fn a_stored_zip_reads_back_entry_for_entry() {
        let wasm: Vec<u8> = (0..70_000u32).map(|i| (i * 31 % 251) as u8).collect();
        let entries: [(&str, &[u8]); 3] = [
            ("index.html", b"<!doctype html>"),
            ("look_test.js", b"export default 1;"),
            ("look_test_bg.wasm", &wasm),
        ];
        let zip = stored_zip(&entries).unwrap();
        let back = read(&zip);
        assert_eq!(back.len(), 3);
        for ((name, data), (want_name, want)) in back.iter().zip(entries) {
            assert_eq!((name.as_str(), data.as_slice()), (want_name, want));
        }
    }

    #[test]
    fn names_must_be_relative_and_short_and_entries_few() {
        assert!(stored_zip(&[("/abs.html", b"x")]).is_err());
        assert!(stored_zip(&[("..\\up.html", b"x")]).is_err());
        let long = "a".repeat(241);
        assert!(stored_zip(&[(long.as_str(), b"x")]).is_err());
        assert!(stored_zip(&[]).is_err());
    }
}
