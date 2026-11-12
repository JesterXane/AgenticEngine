//! The dialogue model's tokenizer (`DECISIONS.md`, "Living Minds dialogue spike, step 16"): byte-
//! pair encoding trained in Rust on the corpus, with tokens reserved above it for world entities.
//!
//! - **Tokens 0 to 255** are the bytes, so any text can be written.
//! - **Token 256** ([`END`]) ends a text.
//! - **Tokens 257 up to 8,191** are learned: each joins two earlier tokens.
//! - **Tokens 8,192 to 8,447** are world entities, one each, so a name is one token and never
//!   pieces a model could assemble into a name it was not given.
//!
//! No Burn here: the tokenizer is plain Rust, and builds wherever the crate does.
//!
//! **How text is cut into words** (my judgment; the spec says only "BPE"): a word is a run of
//! letters, digits and apostrophes, or a run of other marks, and carries the one space before it.
//! Every other space, tab or line end is a word of its own. Merges never join two words, so
//! `bread` and `bread,` share a token, and reading back what was written always gives the same
//! text.

use std::collections::HashMap;

/// A token's number.
pub type Token = u16;

/// How many tokens byte-pair encoding may use: the bytes, [`END`] and the learned ones.
pub const BPE_TOKENS: usize = 8_192;
/// How many tokens are reserved for world entities. A first size, for the spike.
pub const ENTITY_TOKENS: usize = 256;
/// Every token the dialogue model has.
pub const VOCABULARY: usize = BPE_TOKENS + ENTITY_TOKENS;
/// The token that ends a text.
pub const END: Token = 256;
/// The first learned token.
pub const FIRST_MERGE: Token = 257;

/// The first line of a saved tokenizer.
const HEADER: &str = "living-minds-bpe 1";

/// What kind of byte this is, for cutting text into words.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Class {
    /// A space, tab or line end.
    Space,
    /// A letter, a digit, an apostrophe, or a byte of a character past ASCII.
    Letter,
    /// Any other mark.
    Mark,
}

fn class(byte: u8) -> Class {
    match byte {
        b' ' | b'\t' | b'\n' | b'\r' => Class::Space,
        b'\'' => Class::Letter,
        byte if byte.is_ascii_alphanumeric() || byte >= 0x80 => Class::Letter,
        _ => Class::Mark,
    }
}

/// Cuts text into words, which together are the whole text.
fn words(text: &[u8]) -> impl Iterator<Item = &[u8]> {
    let mut at = 0;
    std::iter::from_fn(move || {
        let start = at;
        let first = *text.get(at)?;
        at += 1;
        // The one space before a word belongs to it.
        let body = match (first, text.get(at)) {
            (b' ', Some(&next)) if class(next) != Class::Space => {
                at += 1;
                class(next)
            }
            _ => class(first),
        };
        if body != Class::Space {
            while text.get(at).is_some_and(|&byte| class(byte) == body) {
                at += 1;
            }
        }
        Some(&text[start..at])
    })
}

/// A trained tokenizer: the pairs it joins, in the order it learned them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tokenizer {
    /// Learned token `FIRST_MERGE + n` joins `merges[n]`.
    merges: Vec<(Token, Token)>,
    /// Each learned token's bytes.
    spelled: Vec<Vec<u8>>,
    /// Each pair's learned token, for writing.
    joined: HashMap<(Token, Token), Token>,
}

impl Tokenizer {
    /// Adds a merge, giving its token. Nothing if either side isn't a byte or an earlier merge,
    /// or there is no room left.
    fn learn(&mut self, left: Token, right: Token) -> Option<Token> {
        let token = Token::try_from(self.len()).ok()?;
        if self.len() >= BPE_TOKENS {
            return None;
        }
        let mut bytes = self.bytes_of(left).filter(|_| left != END)?.to_vec();
        bytes.extend_from_slice(self.bytes_of(right).filter(|_| right != END)?);
        self.merges.push((left, right));
        self.spelled.push(bytes);
        self.joined.insert((left, right), token);
        Some(token)
    }

    /// How many tokens it has below the entities: the bytes, [`END`] and what it learned.
    pub fn len(&self) -> usize {
        usize::from(FIRST_MERGE) + self.merges.len()
    }

    /// Never: the bytes are always there.
    pub fn is_empty(&self) -> bool {
        false
    }

    /// A token's bytes. Nothing for [`END`], an entity, or a number nothing was learned for.
    pub fn bytes_of(&self, token: Token) -> Option<&[u8]> {
        /// Each byte, so a byte's token can lend a slice of one.
        static BYTES: [u8; 256] = {
            let mut bytes = [0; 256];
            let mut at = 0;
            while at < 256 {
                bytes[at] = at as u8;
                at += 1;
            }
            bytes
        };
        match token {
            0..=255 => Some(&BYTES[usize::from(token)..=usize::from(token)]),
            END => None,
            _ => self
                .spelled
                .get(usize::from(token - FIRST_MERGE))
                .map(Vec::as_slice),
        }
    }

    /// The token for world entity `entity`, counted from 0. Nothing past the reserved ones.
    pub fn entity(entity: usize) -> Option<Token> {
        (entity < ENTITY_TOKENS).then(|| (BPE_TOKENS + entity) as Token)
    }

    /// Which world entity a token stands for, if it is an entity's.
    pub fn entity_of(token: Token) -> Option<usize> {
        usize::from(token)
            .checked_sub(BPE_TOKENS)
            .filter(|&entity| entity < ENTITY_TOKENS)
    }

    pub fn is_entity(token: Token) -> bool {
        Tokenizer::entity_of(token).is_some()
    }

    /// One word as tokens: its bytes, joined pair by pair in the order the pairs were learned.
    fn encode_word(&self, word: &[u8], out: &mut Vec<Token>) {
        let mut tokens: Vec<Token> = word.iter().map(|&byte| Token::from(byte)).collect();
        loop {
            // The earliest-learned pair among the neighbours.
            let best = tokens
                .windows(2)
                .filter_map(|pair| self.joined.get(&(pair[0], pair[1])).copied())
                .min();
            let Some(token) = best else {
                break;
            };
            let (left, right) = self.merges[usize::from(token - FIRST_MERGE)];
            let mut joined = Vec::with_capacity(tokens.len());
            let mut at = 0;
            while at < tokens.len() {
                if at + 1 < tokens.len() && tokens[at] == left && tokens[at + 1] == right {
                    joined.push(token);
                    at += 2;
                } else {
                    joined.push(tokens[at]);
                    at += 1;
                }
            }
            tokens = joined;
        }
        out.extend(tokens);
    }

    /// Text as tokens. It never writes [`END`] or an entity: those are put in by whoever builds
    /// a line.
    pub fn encode(&self, text: &str) -> Vec<Token> {
        let mut out = Vec::new();
        // A corpus says the same words over and over, so each is worked out once.
        let mut seen: HashMap<&[u8], (usize, usize)> = HashMap::new();
        for word in words(text.as_bytes()) {
            match seen.get(word) {
                Some(&(start, end)) => out.extend_from_within(start..end),
                None => {
                    let start = out.len();
                    self.encode_word(word, &mut out);
                    seen.insert(word, (start, out.len()));
                }
            }
        }
        out
    }

    /// Tokens as text, up to the first [`END`]. An entity reads as `<entity n>`.
    pub fn decode(&self, tokens: &[Token]) -> String {
        self.decode_with(tokens, |_| None)
    }

    /// Tokens as text, up to the first [`END`], with each entity read as the name `name_of`
    /// gives it, or `<entity n>` if it gives none. A number nothing was learned for reads as
    /// nothing, and bytes that don't make whole characters as the replacement character.
    pub fn decode_with(
        &self,
        tokens: &[Token],
        name_of: impl Fn(usize) -> Option<String>,
    ) -> String {
        let mut bytes = Vec::new();
        for &token in tokens {
            if token == END {
                break;
            }
            match Tokenizer::entity_of(token) {
                Some(entity) => {
                    let name = name_of(entity).unwrap_or_else(|| format!("<entity {entity}>"));
                    bytes.extend_from_slice(name.as_bytes());
                }
                None => bytes.extend_from_slice(self.bytes_of(token).unwrap_or_default()),
            }
        }
        String::from_utf8_lossy(&bytes).into_owned()
    }

    /// The tokenizer as text: a header line, then a line a merge, the two tokens it joins.
    pub fn to_text(&self) -> String {
        let mut text = format!("{HEADER}\n");
        for (left, right) in &self.merges {
            text.push_str(&format!("{left} {right}\n"));
        }
        text
    }

    /// Reads [`to_text`](Tokenizer::to_text)'s form. An error says what is wrong and on which
    /// line.
    pub fn from_text(text: &str) -> Result<Tokenizer, String> {
        let mut lines = text.lines();
        if lines.next() != Some(HEADER) {
            return Err(format!("not a tokenizer: the first line isn't `{HEADER}`"));
        }
        let mut tokenizer = Tokenizer::default();
        for (at, line) in lines.enumerate() {
            let number = at + 2;
            let pair = line.split_once(' ').and_then(|(left, right)| {
                Some((left.parse::<Token>().ok()?, right.parse::<Token>().ok()?))
            });
            let Some((left, right)) = pair else {
                return Err(format!("line {number} isn't two token numbers: {line:?}"));
            };
            if tokenizer.learn(left, right).is_none() {
                return Err(format!(
                    "line {number} joins a token that doesn't exist by then, or is one too many: {line:?}"
                ));
            }
        }
        Ok(tokenizer)
    }
}

/// Learns a tokenizer from a corpus fed a text at a time.
#[derive(Clone, Debug, Default)]
pub struct BpeTrainer {
    /// Each different word and how often it was fed.
    counts: HashMap<Vec<u8>, u64>,
}

impl BpeTrainer {
    /// Adds a text to the corpus. Texts fed one after another train as if joined, as long as
    /// each ends at the end of a word, as a file does.
    pub fn feed(&mut self, text: &str) {
        for word in words(text.as_bytes()) {
            match self.counts.get_mut(word) {
                Some(count) => *count += 1,
                None => {
                    self.counts.insert(word.to_vec(), 1);
                }
            }
        }
    }

    /// How many different words the corpus has so far.
    pub fn words(&self) -> usize {
        self.counts.len()
    }

    /// Learns merges until the tokenizer has `tokens` tokens ([`BPE_TOKENS`] at most), or no
    /// pair of neighbours occurs twice. Each merge joins the commonest pair; among pairs as
    /// common as each other, the one with the lower tokens, so a corpus always gives the same
    /// tokenizer.
    pub fn finish(self, tokens: usize) -> Tokenizer {
        let tokens = tokens.min(BPE_TOKENS);
        // The words in a fixed order, each as its tokens.
        let mut corpus: Vec<(Vec<Token>, u64)> = self
            .counts
            .into_iter()
            .map(|(word, count)| (word.into_iter().map(Token::from).collect(), count))
            .collect();
        corpus.sort_unstable();

        // How often each pair occurs, and which words hold it.
        let mut pairs: HashMap<(Token, Token), (u64, Vec<u32>)> = HashMap::new();
        for (index, (word, count)) in corpus.iter().enumerate() {
            for pair in word.windows(2) {
                let entry = pairs.entry((pair[0], pair[1])).or_default();
                entry.0 += count;
                if entry.1.last() != Some(&(index as u32)) {
                    entry.1.push(index as u32);
                }
            }
        }

        let mut tokenizer = Tokenizer::default();
        while tokenizer.len() < tokens {
            let best = pairs
                .iter()
                .filter(|(_, (count, _))| *count >= 2)
                .map(|(&pair, &(count, _))| (count, std::cmp::Reverse(pair)))
                .max();
            let Some((_, std::cmp::Reverse((left, right)))) = best else {
                break;
            };
            let Some(token) = tokenizer.learn(left, right) else {
                break;
            };
            let (_, holders) = pairs.remove(&(left, right)).unwrap_or_default();
            for index in holders {
                let (word, count) = &mut corpus[index as usize];
                if !word
                    .windows(2)
                    .any(|pair| pair[0] == left && pair[1] == right)
                {
                    continue;
                }
                // Take this word's pairs out, join it, and put its new pairs in.
                for pair in word.windows(2) {
                    if let Some(entry) = pairs.get_mut(&(pair[0], pair[1])) {
                        entry.0 = entry.0.saturating_sub(*count);
                    }
                }
                let mut joined = Vec::with_capacity(word.len());
                let mut at = 0;
                while at < word.len() {
                    if at + 1 < word.len() && word[at] == left && word[at + 1] == right {
                        joined.push(token);
                        at += 2;
                    } else {
                        joined.push(word[at]);
                        at += 1;
                    }
                }
                *word = joined;
                for pair in word.windows(2) {
                    let entry = pairs.entry((pair[0], pair[1])).or_default();
                    entry.0 += *count;
                    if entry.1.last() != Some(&index) {
                        entry.1.push(index);
                    }
                }
            }
        }
        tokenizer
    }
}
