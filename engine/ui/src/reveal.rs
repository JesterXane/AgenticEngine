//! A line of dialogue revealed letter by letter, with a syllable event wherever a syllable
//! starts (3d part D, step 5; `DECISIONS.md`, "3d's remaining parts, the design questions",
//! Q6: a text reveal in engine-ui drives the voice; design `docs/design/3d-audio-rest.md`).
//!
//! Letters appear at a steady rate with pauses after punctuation. A syllable starts at the
//! first letter of each vowel group in a word, so the voice speaks as the text is drawn (the
//! checklist's trait 28, "a dialogue line emits syllables matching the text draw"); a word
//! with no vowels ("hmm") is one syllable at its first letter. Skipping shows the whole line
//! at once, and no syllable comes after the skip; the game hushes the voice then.
//!
//! The rules are English's, simply: `y` is a vowel except at a word's start, and a lone `e`
//! ending a word that has another vowel group ("make") is silent. Times are in simulation
//! seconds, so a line reveals the same way on every run.

/// How a line reveals.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RevealStyle {
    /// Letters (and spaces) a second.
    pub letters_per_second: f64,
    /// The pause after `,`, `;` or `:`, in seconds.
    pub comma_pause: f64,
    /// The pause after `.`, `!`, `?` or `…`, in seconds.
    pub stop_pause: f64,
}

impl Default for RevealStyle {
    /// 30 letters a second, 0.15 s after a comma and 0.35 s after a full stop.
    fn default() -> RevealStyle {
        RevealStyle {
            letters_per_second: 30.0,
            comma_pause: 0.15,
            stop_pause: 0.35,
        }
    }
}

/// Where a syllable starts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SyllableMark {
    /// Counted from the line's first syllable, 0.
    pub index: u32,
    /// The letter it starts on, as a char index into the line.
    pub letter: usize,
    /// When that letter appears, in simulation seconds.
    pub at: f64,
    /// The word it is in, counted from 0.
    pub word: u32,
    /// Whether it is its word's first syllable.
    pub first_in_word: bool,
    /// Whether it is the last syllable before a pause or the line's end (for intonation: the
    /// voice may fall, or rise before a `?`).
    pub before_pause: bool,
    /// Whether the line's next pause is a question mark.
    pub question: bool,
}

/// One revealing line (see the module's notes).
#[derive(Clone, Debug)]
pub struct Reveal {
    text: String,
    /// Each char's byte offset, and one past the end.
    bytes: Vec<usize>,
    /// When each char appears.
    times: Vec<f64>,
    syllables: Vec<SyllableMark>,
    /// When the line was skipped, if it was.
    skipped: Option<f64>,
}

fn is_vowel(c: char, first_in_word: bool) -> bool {
    match c.to_ascii_lowercase() {
        'a' | 'e' | 'i' | 'o' | 'u' => true,
        'y' => !first_in_word,
        _ => matches!(
            c,
            'à' | 'á'
                | 'â'
                | 'ä'
                | 'è'
                | 'é'
                | 'ê'
                | 'ë'
                | 'ì'
                | 'í'
                | 'î'
                | 'ï'
                | 'ò'
                | 'ó'
                | 'ô'
                | 'ö'
                | 'ù'
                | 'ú'
                | 'û'
                | 'ü'
                | 'À'
                | 'Á'
                | 'É'
                | 'È'
                | 'Í'
                | 'Ó'
                | 'Ú'
        ),
    }
}

/// Whether a pause follows `c`.
fn is_pause_mark(c: char) -> bool {
    matches!(c, ',' | ';' | ':' | '.' | '!' | '?' | '…')
}

fn pause_after(c: char, style: &RevealStyle) -> f64 {
    match c {
        ',' | ';' | ':' => style.comma_pause,
        '.' | '!' | '?' | '…' => style.stop_pause,
        _ => 0.0,
    }
}

impl Reveal {
    /// `text` revealed from `start` so that its last char appears `seconds` later: `style`'s
    /// letter rate and pauses all stretched by one factor, so a line paced to its recording keeps
    /// its pauses where the speaker breathes (`DECISIONS.md`, 2026-11-13, "3d part D redesigned:
    /// natural voiced lines", point 2). A line of one char, or `seconds` that isn't finite and
    /// above 0, shows whole at `start`.
    pub fn fitted(text: &str, style: RevealStyle, start: f64, seconds: f64) -> Reveal {
        let natural = Reveal::new(text, style, 0.0).ends_at();
        if !(seconds.is_finite() && seconds > 0.0 && natural > 0.0) {
            let whole = RevealStyle {
                letters_per_second: f64::INFINITY,
                ..style
            };
            return Reveal::new(text, whole, start);
        }
        let k = seconds / natural;
        let stretched = RevealStyle {
            letters_per_second: style.letters_per_second / k,
            comma_pause: style.comma_pause * k,
            stop_pause: style.stop_pause * k,
        };
        Reveal::new(text, stretched, start)
    }

    /// `text` revealed from `start` seconds with `style`. A rate that isn't finite and above 0
    /// shows the whole line at `start`.
    pub fn new(text: &str, style: RevealStyle, start: f64) -> Reveal {
        let chars: Vec<(usize, char)> = text.char_indices().collect();
        let mut bytes: Vec<usize> = chars.iter().map(|&(b, _)| b).collect();
        bytes.push(text.len());
        let rate = style.letters_per_second;
        let per_letter = if rate.is_finite() && rate > 0.0 {
            1.0 / rate
        } else {
            0.0
        };

        // Each char's time: a steady rate, plus the pauses after punctuation before it (a
        // pause only counts if more text follows).
        let mut times = Vec::with_capacity(chars.len());
        let mut paused = 0.0;
        for (i, &(_, c)) in chars.iter().enumerate() {
            times.push(start + i as f64 * per_letter + paused);
            if per_letter > 0.0 {
                paused += pause_after(c, &style);
            }
        }

        // Words are runs of letters (with apostrophes inside them).
        let letters: Vec<char> = chars.iter().map(|&(_, c)| c).collect();
        let in_word = |i: usize| {
            let c = letters[i];
            c.is_alphabetic()
                || ((c == '\'' || c == '’')
                    && i > 0
                    && i + 1 < letters.len()
                    && letters[i - 1].is_alphabetic()
                    && letters[i + 1].is_alphabetic())
        };
        let mut starts: Vec<(usize, u32, bool)> = Vec::new(); // (letter, word, first in word)
        let mut word = 0u32;
        let mut i = 0;
        while i < letters.len() {
            if !in_word(i) {
                i += 1;
                continue;
            }
            let begin = i;
            while i < letters.len() && in_word(i) {
                i += 1;
            }
            let end = i;
            // The vowel groups' first letters.
            let mut groups = Vec::new();
            let mut j = begin;
            while j < end {
                if is_vowel(letters[j], j == begin) {
                    groups.push(j);
                    while j < end && is_vowel(letters[j], j == begin) {
                        j += 1;
                    }
                } else {
                    j += 1;
                }
            }
            // A silent final `e`: a lone `e` ending the word, after a consonant, with another
            // group before it ("make", but not "the" or "be": those have no other group).
            if groups.len() > 1 {
                let last = *groups.last().unwrap();
                let lone_e = last == end - 1
                    && letters[last].eq_ignore_ascii_case(&'e')
                    && !is_vowel(letters[last - 1], last - 1 == begin);
                if lone_e {
                    groups.pop();
                }
            }
            if groups.is_empty() {
                groups.push(begin);
            }
            for (k, &g) in groups.iter().enumerate() {
                starts.push((g, word, k == 0));
            }
            word += 1;
        }

        // Each syllable's pause and question flags: the next pause after it in the line.
        let next_pause = |from: usize| {
            letters[from..]
                .iter()
                .enumerate()
                .find(|&(_, &c)| is_pause_mark(c))
                .map(|(k, &c)| (from + k, c))
        };
        let syllables = starts
            .iter()
            .enumerate()
            .map(|(n, &(letter, word, first_in_word))| {
                let pause = next_pause(letter);
                let next_start = starts.get(n + 1).map(|s| s.0);
                let before_pause = match (pause, next_start) {
                    (_, None) => true,
                    (Some((p, _)), Some(next)) => p < next,
                    (None, Some(_)) => false,
                };
                SyllableMark {
                    index: n as u32,
                    letter,
                    at: times[letter],
                    word,
                    first_in_word,
                    before_pause,
                    question: pause.is_some_and(|(_, c)| c == '?'),
                }
            })
            .collect();

        Reveal {
            text: text.to_string(),
            bytes,
            times,
            syllables,
            skipped: None,
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    /// Every syllable of the line, skipped or not.
    pub fn syllables(&self) -> &[SyllableMark] {
        &self.syllables
    }

    /// When the line's last char appears (its start, for an empty line); the skip, if
    /// earlier.
    pub fn ends_at(&self) -> f64 {
        let end = self.times.last().copied().unwrap_or(0.0);
        match self.skipped {
            Some(t) => t.min(end),
            None => end,
        }
    }

    /// How many chars show at `t`.
    pub fn shown(&self, t: f64) -> usize {
        if self.skipped.is_some_and(|s| t >= s) {
            return self.times.len();
        }
        self.times.partition_point(|&at| at <= t)
    }

    /// The text showing at `t`.
    pub fn shown_text(&self, t: f64) -> &str {
        &self.text[..self.bytes[self.shown(t)]]
    }

    /// Whether every char shows at `t`.
    pub fn done(&self, t: f64) -> bool {
        self.shown(t) == self.times.len()
    }

    /// Shows the whole line from `t` on: no syllable at or after `t` fires. A second skip
    /// keeps the first.
    pub fn skip(&mut self, t: f64) {
        if self.skipped.is_none() {
            self.skipped = Some(t);
        }
    }

    /// The syllables that start in `[from, to)`, in order (none at or after a skip).
    pub fn between(&self, from: f64, to: f64) -> impl Iterator<Item = SyllableMark> + '_ {
        let stop = self.skipped.map_or(to, |s| s.min(to));
        self.syllables
            .iter()
            .copied()
            .filter(move |s| s.at >= from && s.at < stop)
    }

    /// The syllables that start in fixed step `step` of `dt` seconds.
    pub fn in_step(&self, step: u64, dt: f64) -> impl Iterator<Item = SyllableMark> + '_ {
        self.between(step as f64 * dt, (step + 1) as f64 * dt)
    }
}
