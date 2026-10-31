//! 3D color look-up tables for grading (`DECISIONS.md`, "Final pass"), read from `.cube` files:
//! `LUT_3D_SIZE` (2 to 256), optional `DOMAIN_MIN` and `DOMAIN_MAX`, `TITLE`, `#` comments,
//! then one line of three numbers per entry with red changing fastest and blue slowest (as the
//! colour-science reader states Adobe's 2013 Cube LUT Specification). The renderer resamples a
//! table to 32³ over the unit domain, folding the file's domain in.

/// A LUT registered with the renderer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct LutId(pub u32);

/// The size the renderer's LUT textures are resampled to.
pub const LUT_SIZE: usize = 32;

#[derive(Clone, Debug, PartialEq)]
pub struct Lut {
    size: usize,
    title: String,
    domain: ([f32; 3], [f32; 3]),
    /// Red fastest, then green, then blue.
    data: Vec<[f32; 3]>,
}

fn numbers(words: &[&str], line: usize) -> Result<[f32; 3], String> {
    if words.len() != 3 {
        return Err(format!("line {line}: expected three numbers"));
    }
    let mut out = [0.0; 3];
    for (o, w) in out.iter_mut().zip(words) {
        *o = w
            .parse::<f32>()
            .ok()
            .filter(|v| v.is_finite())
            .ok_or_else(|| format!("line {line}: {w:?} is not a number"))?;
    }
    Ok(out)
}

impl Lut {
    /// The table mapping every color to itself, `size` entries a side.
    pub fn identity(size: usize) -> Lut {
        let step = |i: usize| i as f32 / (size - 1) as f32;
        let mut data = Vec::with_capacity(size * size * size);
        for b in 0..size {
            for g in 0..size {
                for r in 0..size {
                    data.push([step(r), step(g), step(b)]);
                }
            }
        }
        Lut {
            size,
            title: String::new(),
            domain: ([0.0; 3], [1.0; 3]),
            data,
        }
    }

    /// Reads a `.cube` file. Errors: a 1D table, a size outside 2 to 256 or missing, a wrong
    /// number of entries, values that aren't finite numbers, an empty domain, or an unknown
    /// keyword.
    pub fn parse_cube(text: &str) -> Result<Lut, String> {
        let mut size = None;
        let mut title = String::new();
        let mut domain = ([0.0; 3], [1.0; 3]);
        let mut data = Vec::new();
        for (index, raw) in text.lines().enumerate() {
            let line = index + 1;
            let trimmed = raw.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            let words: Vec<&str> = trimmed.split_whitespace().collect();
            match words[0] {
                "TITLE" => {
                    title = trimmed["TITLE".len()..]
                        .trim()
                        .trim_matches('"')
                        .to_string()
                }
                "LUT_1D_SIZE" => return Err(format!("line {line}: 1D LUTs aren't supported")),
                "LUT_3D_SIZE" => {
                    let n = words
                        .get(1)
                        .and_then(|w| w.parse::<usize>().ok())
                        .filter(|n| (2..=256).contains(n))
                        .ok_or_else(|| {
                            format!("line {line}: a LUT_3D_SIZE size must be 2 to 256")
                        })?;
                    size = Some(n);
                }
                "DOMAIN_MIN" => domain.0 = numbers(&words[1..], line)?,
                "DOMAIN_MAX" => domain.1 = numbers(&words[1..], line)?,
                word if word.starts_with(|c: char| c.is_ascii_alphabetic()) => {
                    return Err(format!("line {line}: unknown keyword {word}"));
                }
                _ => data.push(numbers(&words, line)?),
            }
        }
        let size = size.ok_or("a .cube file needs LUT_3D_SIZE")?;
        if (0..3).any(|i| domain.1[i] <= domain.0[i]) {
            return Err(format!("an empty domain: {:?} to {:?}", domain.0, domain.1));
        }
        if data.len() != size * size * size {
            return Err(format!(
                "LUT_3D_SIZE {size} needs {} entries, not {}",
                size * size * size,
                data.len()
            ));
        }
        Ok(Lut {
            size,
            title,
            domain,
            data,
        })
    }

    /// The table as a `.cube` file titled `title`, over the unit domain.
    pub fn to_cube(&self, title: &str) -> String {
        let mut out = format!("TITLE \"{title}\"\nLUT_3D_SIZE {}\n", self.size);
        for [r, g, b] in &self.data {
            out += &format!("{r:.6} {g:.6} {b:.6}\n");
        }
        out
    }

    pub fn size(&self) -> usize {
        self.size
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    /// The entry at red index `r`, green `g`, blue `b`.
    pub fn entry(&self, r: usize, g: usize, b: usize) -> [f32; 3] {
        self.data[(b * self.size + g) * self.size + r]
    }

    /// The table at `color` (in its domain), trilinearly between entries.
    pub fn sample(&self, color: [f32; 3]) -> [f32; 3] {
        let last = (self.size - 1) as f32;
        let mut index = [0usize; 3];
        let mut frac = [0.0f32; 3];
        for i in 0..3 {
            let (lo, hi) = (self.domain.0[i], self.domain.1[i]);
            let at = ((color[i] - lo) / (hi - lo)).clamp(0.0, 1.0) * last;
            let base = (at.floor() as usize).min(self.size - 2);
            index[i] = base;
            frac[i] = at - base as f32;
        }
        let mut out = [0.0; 3];
        for corner in 0..8 {
            let pick = |axis: usize| (corner >> axis) & 1;
            let weight: f32 = (0..3)
                .map(|a| if pick(a) == 1 { frac[a] } else { 1.0 - frac[a] })
                .product();
            let e = self.entry(index[0] + pick(0), index[1] + pick(1), index[2] + pick(2));
            for c in 0..3 {
                out[c] += e[c] * weight;
            }
        }
        out
    }

    /// The table resampled to `size` entries a side over the unit domain.
    pub fn resample(&self, size: usize) -> Lut {
        let step = |i: usize| i as f32 / (size - 1) as f32;
        let mut data = Vec::with_capacity(size * size * size);
        for b in 0..size {
            for g in 0..size {
                for r in 0..size {
                    data.push(self.sample([step(r), step(g), step(b)]));
                }
            }
        }
        Lut {
            size,
            title: self.title.clone(),
            domain: ([0.0; 3], [1.0; 3]),
            data,
        }
    }

    /// Every entry, red fastest.
    pub fn entries(&self) -> &[[f32; 3]] {
        &self.data
    }
}
