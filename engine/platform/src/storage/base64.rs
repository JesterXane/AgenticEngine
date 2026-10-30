//! Base64 with RFC 4648's standard alphabet and padding (section 4,
//! https://www.rfc-editor.org/rfc/rfc4648.txt). Decoding is strict: the length must be a
//! multiple of 4, padding may only end the text, unused bits must be zero, and nothing outside
//! the alphabet is accepted.

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub fn encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            chunk.get(1).copied().unwrap_or(0),
            chunk.get(2).copied().unwrap_or(0),
        ];
        let n = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32;
        let symbols = chunk.len() + 1;
        for i in 0..4 {
            if i < symbols {
                out.push(ALPHABET[((n >> (18 - 6 * i)) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

fn value_of(symbol: u8) -> Option<u32> {
    ALPHABET.iter().position(|&a| a == symbol).map(|p| p as u32)
}

pub fn decode(text: &str) -> Result<Vec<u8>, String> {
    let bytes = text.as_bytes();
    if !bytes.len().is_multiple_of(4) {
        return Err(format!(
            "base64 length {} is not a multiple of 4",
            bytes.len()
        ));
    }
    let mut out = Vec::with_capacity(bytes.len() / 4 * 3);
    let quads = bytes.len() / 4;
    for (q, quad) in bytes.chunks(4).enumerate() {
        let padding = quad.iter().rev().take_while(|&&c| c == b'=').count();
        if padding > 2 || (padding > 0 && q + 1 != quads) {
            return Err("misplaced base64 padding".into());
        }
        let mut n = 0u32;
        for (i, &symbol) in quad[..4 - padding].iter().enumerate() {
            let v = value_of(symbol)
                .ok_or_else(|| format!("invalid base64 symbol {:?}", symbol as char))?;
            n |= v << (18 - 6 * i);
        }
        let kept = 3 - padding;
        let unused_bits = n & ((1 << (8 * padding)) - 1);
        if unused_bits != 0 {
            return Err("base64 has nonzero unused bits".into());
        }
        out.extend_from_slice(&n.to_be_bytes()[1..1 + kept]);
    }
    Ok(out)
}
