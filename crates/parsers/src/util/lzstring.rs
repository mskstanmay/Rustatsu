//! `LZString.decompressFromBase64` (pieroxy/lz-string), used by a few sites to pack
//! page lists.

const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/=";

struct Bits<'a> {
    input: &'a [u8],
    /// Next bit, counted from the start of the input (6 bits per character).
    pos: usize,
}

impl Bits<'_> {
    /// Reads `n` bits, least significant first. `None` past the end of the input.
    fn read(&mut self, n: u32) -> Option<u32> {
        let mut value = 0;
        for i in 0..n {
            let c = *self.input.get(self.pos / 6)?;
            let digit = ALPHABET.iter().position(|a| *a == c)?;
            let bit = (digit >> (5 - self.pos % 6)) & 1;
            value |= (bit as u32) << i;
            self.pos += 1;
        }
        Some(value)
    }
}

/// `None` when the input is not a valid LZString stream.
pub fn decompress_from_base64(input: &str) -> Option<String> {
    let mut bits = Bits {
        input: input.trim().as_bytes(),
        pos: 0,
    };
    // Codes 0 and 1 announce a new 8/16-bit character, 2 ends the stream.
    let mut dictionary: Vec<Vec<u16>> = vec![Vec::new(); 3];
    let mut width = 2;
    let mut out: Vec<u16> = Vec::new();
    let mut previous: Vec<u16> = Vec::new();
    loop {
        let mut code = bits.read(width)? as usize;
        if code < 2 {
            let c = bits.read(if code == 0 { 8 } else { 16 })? as u16;
            dictionary.push(vec![c]);
            code = dictionary.len() - 1;
        } else if code == 2 {
            return String::from_utf16(&out).ok();
        }
        let entry = match dictionary.get(code) {
            Some(e) => e.clone(),
            None if code == dictionary.len() && !previous.is_empty() => {
                let mut e = previous.clone();
                e.push(previous[0]);
                e
            }
            None => return None,
        };
        out.extend_from_slice(&entry);
        if previous.is_empty() {
            // The first character does not create a dictionary entry.
            width = 3;
        } else {
            previous.push(entry[0]);
            dictionary.push(std::mem::take(&mut previous));
        }
        previous = entry;
        // The encoder counts the entry it adds after this code, one ahead of us.
        while dictionary.len() + 1 > 1 << width {
            width += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Strings from lz-string's own documentation and test-suite inputs.
    #[test]
    fn decompresses() {
        assert_eq!(decompress_from_base64("BYUwNmD2Q===").as_deref(), Some("hello"));
        assert_eq!(decompress_from_base64("Q===").as_deref(), Some(""));
        assert_eq!(decompress_from_base64("!!"), None);
    }
}
