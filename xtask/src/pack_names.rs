//! Pack manifests by name (track P step 2; `DECISIONS.md`, 2026-11-18, "Track P, the asset
//! registry by name" and "Track P's registry steps"). A manifest's `image` and `lit` lines may name
//! their images `kind/name` instead of numbering them; [`number`] gives each name its id from the
//! texture registry (sorted name order, so the same names always give the same ids) and rewrites
//! the lines with the ids, for the pack tool's own reader. A duplicate name is an error naming both
//! lines; a manifest numbers its images or names them, not both. Kept apart from `pack.rs`, which
//! only calls it (`DECISIONS.md`, same row: another session had that file open).

use engine_assets::{RegistryBuilder, Texture};

/// `text` with its named images numbered, and each id's name, in id order. A numbered manifest
/// comes back as it was, with no names.
pub fn number(text: &str) -> Result<(String, Vec<(u32, String)>), String> {
    let image = |line: &str| -> Option<(usize, String)> {
        let body = line.split('#').next().unwrap_or("");
        let words: Vec<&str> = body.split_whitespace().collect();
        match words.as_slice() {
            ["image", key, _] | ["lit", key, _, _, _] => {
                let start = body.find(key).expect("the word is in the line");
                Some((start, key.to_string()))
            }
            _ => None,
        }
    };
    let keys: Vec<(usize, Option<(usize, String)>)> = text
        .lines()
        .enumerate()
        .map(|(i, line)| (i + 1, image(line)))
        .collect();
    let named: Vec<&(usize, Option<(usize, String)>)> = keys
        .iter()
        .filter(|(_, k)| k.as_ref().is_some_and(|(_, w)| w.parse::<u32>().is_err()))
        .collect();
    if named.is_empty() {
        return Ok((text.to_string(), Vec::new()));
    }
    if let Some((line, _)) = keys
        .iter()
        .find(|(_, k)| k.as_ref().is_some_and(|(_, w)| w.parse::<u32>().is_ok()))
    {
        return Err(format!(
            "line {line}: a manifest names its images or numbers them, not both"
        ));
    }
    let mut builder = RegistryBuilder::<Texture>::new();
    for (line, key) in &named {
        let (_, word) = key.as_ref().expect("filtered to images");
        builder
            .add(word, &format!("line {line}"))
            .map_err(|e| e.to_string())?;
    }
    let registry = builder.finish();
    let mut out = String::new();
    for ((_, key), line) in keys.iter().zip(text.lines()) {
        match key {
            Some((start, word)) => {
                let id = registry.get(word).expect("just added").id();
                out += &line[..*start];
                out += &id.to_string();
                out += &line[start + word.len()..];
            }
            None => out += line,
        }
        out.push('\n');
    }
    let names = registry
        .iter()
        .map(|(h, n)| (h.id(), n.as_str().to_string()))
        .collect();
    Ok((out, names))
}

#[cfg(test)]
mod tests {
    use super::number;

    #[test]
    fn named_images_get_ids_in_sorted_name_order() {
        let text = "mip_levels 2\nimage ui/lantern a.png\n# a comment\nlit prop/bridge b.png n.png h.png # lit\nimage prop/arch c.png\n";
        let (out, names) = number(text).unwrap();
        assert_eq!(
            out,
            "mip_levels 2\nimage 2 a.png\n# a comment\nlit 1 b.png n.png h.png # lit\nimage 0 c.png\n"
        );
        assert_eq!(
            names,
            [
                (0, "prop/arch".to_string()),
                (1, "prop/bridge".to_string()),
                (2, "ui/lantern".to_string())
            ]
        );
    }

    #[test]
    fn a_named_manifest_packs_with_its_names_in_the_layout() {
        let fixture = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../engine/render/tests/data/packed"
        );
        let dir = std::env::temp_dir().join("xtask-pack-names");
        std::fs::create_dir_all(&dir).unwrap();
        let manifest = dir.join("named.manifest");
        std::fs::write(
            &manifest,
            format!(
                "raw
image ui/disc {fixture}/disc.png
image prop/gradient {fixture}/gradient.png
"
            ),
        )
        .unwrap();
        crate::pack::run(&manifest, &dir.join("out")).unwrap();
        let text = std::fs::read_to_string(dir.join("out/named.layout")).unwrap();
        let layout = engine_render::packed::AtlasLayout::parse(&text).unwrap();
        let names: Vec<(u32, &str)> = layout
            .names
            .iter()
            .map(|(id, n)| (id.0, n.as_str()))
            .collect();
        assert_eq!(names, [(0, "prop/gradient"), (1, "ui/disc")]);
        let mut placed: Vec<u32> = layout.places.iter().map(|p| p.id.0).collect();
        placed.sort();
        assert_eq!(placed, [0, 1]);
    }

    #[test]
    fn a_numbered_manifest_is_unchanged() {
        let text = "raw\nimage 41 gradient.png\nimage 42 disc.png\n";
        assert_eq!(number(text).unwrap(), (text.to_string(), Vec::new()));
    }

    #[test]
    fn a_duplicate_names_both_lines_and_bad_or_mixed_manifests_are_refused() {
        let dup = number("image prop/a a.png\n\nimage prop/a b.png\n").unwrap_err();
        assert!(
            dup.contains("prop/a") && dup.contains("line 1") && dup.contains("line 3"),
            "{dup}"
        );
        let bad = number("image Prop/A a.png\n").unwrap_err();
        assert!(bad.contains("line 1") && bad.contains("a-z"), "{bad}");
        let mixed = number("image prop/a a.png\nimage 7 b.png\n").unwrap_err();
        assert!(
            mixed.contains("line 2") && mixed.contains("not both"),
            "{mixed}"
        );
    }
}
