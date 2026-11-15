//! The engine's baked default font, for a game to use instead of reading the engine's files by
//! a path of its own (track G, packaging a game outside the engine, Q5 (a), decided Nov 15: "the
//! engine exposes its font"). A game that names the engine by a pinned git dependency then gets
//! the font of that same commit, since the font comes through Cargo with the crate.
//!
//! It is Noto Sans (SIL Open Font License 1.1, `assets/fonts/OFL.txt`), baked by
//! `cargo xtask bake-font` into `assets/fonts/` (`DECISIONS.md`, "Text, part a"); xtask's
//! stale-bake test keeps those files equal to a fresh bake. The bytes are included at compile
//! time, so a game that never names them carries none of them.
//!
//! The files sit outside this crate's folder. That a Cargo git dependency's checkout holds the
//! whole repository, so the relative path still finds them, is my reading of Cargo's git
//! sources; it is not confirmed until the first pinned build.

use crate::image::Image;
use crate::text::Font;

/// The baked metrics file, `noto-sans.msdf.txt`.
pub const METRICS: &str = include_str!("../../../assets/fonts/noto-sans.msdf.txt");

/// Each page the metrics name, by its file name, as PNG bytes.
pub const PAGES: [(&str, &[u8]); 1] = [(
    "noto-sans-0.msdf.png",
    include_bytes!("../../../assets/fonts/noto-sans-0.msdf.png"),
)];

/// The font's metrics, parsed.
pub fn font() -> Result<Font, String> {
    Font::parse(METRICS)
}

/// The font's pages, decoded, in the order the metrics name them: what
/// `Renderer::add_font` takes beside [`font`].
pub fn pages() -> Result<Vec<Image>, String> {
    let font = font()?;
    font.pages
        .iter()
        .map(|(name, _, _)| {
            let (_, bytes) = PAGES
                .iter()
                .find(|(file, _)| file == name)
                .ok_or_else(|| format!("the default font has no page {name}"))?;
            Image::decode_png(bytes)
        })
        .collect()
}
