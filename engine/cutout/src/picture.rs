//! A part's picture at the master's scale, built at load from what M15 kept: the cut part or its
//! fill, and the cutter's mask (`docs/spec/agent.md`, "The part cutter").

use crate::Part;
use engine_render::image::Image;

/// The grey the parts were cut onto (the cutter's `GROUND`).
const GROUND: [f64; 3] = [128.0, 128.0, 128.0];

/// `a` with the painted ground keyed out: a neutral mid grey (little chroma, lightness near the
/// ground's), or bare cream paper, goes clear, fading back in as the colour leaves it.
fn keyed(rgb: [u8; 3], a: u8) -> u8 {
    let [r, g, b] = rgb.map(f64::from);
    let chroma = r.max(g).max(b) - r.min(g).min(b);
    let mean = (r + g + b) / 3.0;
    // The cutter's ground grey, near exactly: the ink-and-watercolour washes have grey-teal tones
    // a wider key would eat.
    let grey = (1.0 - (chroma - 6.0) / 6.0).clamp(0.0, 1.0)
        * (1.0 - ((mean - 128.0).abs() - 12.0) / 10.0).clamp(0.0, 1.0);
    // Bare paper (DECISIONS.md, 2026-11-15, "everything repainted in ink and watercolour"): light,
    // warm and nearly colourless, as the style's cream paper is; the washes' pale highlights are
    // cool and stay.
    let paper = ((mean - 150.0) / 25.0).clamp(0.0, 1.0)
        * (1.0 - (chroma - 45.0) / 25.0).clamp(0.0, 1.0)
        * if r >= b { 1.0 } else { 0.0 };
    (f64::from(a) * (1.0 - grey.max(paper))).round() as u8
}

/// A part's picture at the master's scale: each pixel the mean of its `scale`-square block in
/// the kept picture; its alpha the silhouette mask's where the kept picture has the pixel (a hole
/// left unpainted stays clear); a soft edge's colour unmixed from the grey it was cut onto; and
/// that alpha scaled by the mask's grey, the part's feather along its inner seams.
pub fn picture(part: &Part) -> Result<Image, String> {
    let kept = Image::decode_png(&part.picture).map_err(|e| format!("{}: {e}", part.id))?;
    let mask = Image::decode_png(&part.mask).map_err(|e| format!("{} mask: {e}", part.id))?;
    let (x0, y0, w, h) = part.crop;
    let k = part.scale;
    let (kw, kh) = kept.size();
    if kw < w * k || kh < h * k {
        return Err(format!(
            "{}: the kept picture is {kw}x{kh}, smaller than its crop scaled",
            part.id
        ));
    }
    let (mw, _) = mask.size();
    let (src, m) = (kept.rgba(), mask.rgba());
    let mut out = Vec::with_capacity((w * h * 4) as usize);
    // Each pixel's silhouette alpha, the alpha keyed, and its feather.
    let mut silhouette = vec![0u8; (w * h) as usize];
    let mut drawn = vec![0u8; (w * h) as usize];
    let mut feathers = vec![0u32; (w * h) as usize];
    for y in 0..h {
        for x in 0..w {
            let mut sum = [0u32; 4];
            for dy in 0..k {
                for dx in 0..k {
                    let i = (((y * k + dy) * kw + x * k + dx) * 4) as usize;
                    for c in 0..4 {
                        sum[c] += u32::from(src[i + c]);
                    }
                }
            }
            let n = k * k;
            let a = m[(((y0 + y) * mw + x0 + x) * 4 + 3) as usize];
            if sum[3] == 0 || a == 0 {
                out.extend([0, 0, 0]);
                continue;
            }
            let af = f64::from(a) / 255.0;
            let mut rgb = [0u8; 3];
            for c in 0..3 {
                let v = f64::from(sum[c]) / f64::from(n);
                // Composited as v = s·a + g·(1 − a) when cut; solve for s.
                let s = (v - GROUND[c] * (1.0 - af)) / af;
                rgb[c] = s.round().clamp(0.0, 255.0) as u8;
            }
            out.extend(rgb);
            let i = (y * w + x) as usize;
            silhouette[i] = a;
            drawn[i] = if part.key_ground { keyed(rgb, a) } else { a };
            // The mask's grey is the part's feather (white for none), applied after the colour
            // is un-mixed by the silhouette's alpha (`DECISIONS.md`, 2026-11-16, "Track G,
            // M15's feather: the details").
            feathers[i] = u32::from(m[(((y0 + y) * mw + x0 + x) * 4) as usize]);
        }
    }
    if part.key_ground {
        keep_specks(&silhouette, &mut drawn, (w as usize, h as usize));
    }
    // The colours were pushed three to a pixel; each pixel's alpha goes in after its three.
    let rgba = out
        .chunks(3)
        .zip(drawn.iter().zip(&feathers))
        .flat_map(|(rgb, (&a, &feather))| {
            [
                rgb[0],
                rgb[1],
                rgb[2],
                ((u32::from(a) * feather + 127) / 255) as u8,
            ]
        })
        .collect();
    Image::new((w, h), rgba)
}

/// The most pixels a keyed-out patch inside a part may have and still be paint that happens to
/// be grey (a wash's neutral fleck), kept, rather than the ground the fill left round it.
const SPECK: usize = 400;

/// Puts back every patch of `drawn` keyed out (to under half its `silhouette` alpha) that is
/// smaller than [`SPECK`]: keying a part's ground otherwise pierces pinholes in its paint.
fn keep_specks(silhouette: &[u8], drawn: &mut [u8], (w, h): (usize, usize)) {
    let gone: Vec<bool> = silhouette
        .iter()
        .zip(drawn.iter())
        .map(|(&a, &d)| a > 0 && u16::from(d) * 2 < u16::from(a))
        .collect();
    let mut seen = vec![false; w * h];
    let (mut stack, mut patch) = (Vec::new(), Vec::new());
    for start in 0..w * h {
        if seen[start] || !gone[start] {
            continue;
        }
        seen[start] = true;
        stack.push(start);
        patch.clear();
        while let Some(i) = stack.pop() {
            patch.push(i);
            let (x, y) = (i % w, i / w);
            let next = [
                (x > 0).then(|| i - 1),
                (x + 1 < w).then(|| i + 1),
                (y > 0).then(|| i - w),
                (y + 1 < h).then(|| i + w),
            ];
            for j in next.into_iter().flatten() {
                if !seen[j] && gone[j] {
                    seen[j] = true;
                    stack.push(j);
                }
            }
        }
        if patch.len() < SPECK {
            for &i in &patch {
                drawn[i] = silhouette[i];
            }
        }
    }
}

/// [`picture`] built at `scale` of the master's (above 0, at most 1): the master-scale picture
/// shrunk to its size times `scale` (rounded, at least a pixel), each pixel the area-weighted mean
/// of those it covers, its colour weighted by their alpha.
pub fn picture_at(part: &Part, scale: f64) -> Result<Image, String> {
    let full = picture(part)?;
    if scale == 1.0 {
        return Ok(full);
    }
    let (w, h) = full.size();
    let (tw, th) = scaled((w, h), scale);
    let (fx, fy) = (f64::from(w) / f64::from(tw), f64::from(h) / f64::from(th));
    let src = full.rgba();
    let mut out = Vec::with_capacity((tw * th * 4) as usize);
    for ty in 0..th {
        let (y0, y1) = (f64::from(ty) * fy, f64::from(ty + 1) * fy);
        for tx in 0..tw {
            let (x0, x1) = (f64::from(tx) * fx, f64::from(tx + 1) * fx);
            let (mut area, mut alpha, mut colour) = (0.0, 0.0, [0.0; 3]);
            for sy in (y0.floor() as u32)..(y1.ceil() as u32).min(h) {
                let cover_y = y1.min(f64::from(sy + 1)) - y0.max(f64::from(sy));
                for sx in (x0.floor() as u32)..(x1.ceil() as u32).min(w) {
                    let cover = cover_y * (x1.min(f64::from(sx + 1)) - x0.max(f64::from(sx)));
                    let i = ((sy * w + sx) * 4) as usize;
                    let a = f64::from(src[i + 3]) / 255.0;
                    area += cover;
                    alpha += cover * a;
                    for c in 0..3 {
                        colour[c] += cover * a * f64::from(src[i + c]);
                    }
                }
            }
            for c in colour {
                let v = if alpha > 0.0 { c / alpha } else { 0.0 };
                out.push(v.round().clamp(0.0, 255.0) as u8);
            }
            out.push((alpha / area * 255.0).round().clamp(0.0, 255.0) as u8);
        }
    }
    Image::new((tw, th), out)
}

/// `size` times `scale`, rounded, at least a pixel each way.
pub(crate) fn scaled((w, h): (u32, u32), scale: f64) -> (u32, u32) {
    let one = |v: u32| ((f64::from(v) * scale).round() as u32).max(1);
    (one(w), one(h))
}
