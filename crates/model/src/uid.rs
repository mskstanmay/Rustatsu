//! Stable identifiers, bit-for-bit compatible with Kotatsu.
//!
//! Kotatsu stores manga/chapter/page ids in its database and backups, so these must
//! produce exactly the same values as `MangaParser.generateUid` in kotatsu-parsers.
//! Kotlin hashes UTF-16 code units (`Char.code`) with wrapping 64-bit arithmetic.

const LONG_HASH_SEED: i64 = 1_125_899_906_842_597;

#[inline]
fn mix_str(mut h: i64, s: &str) -> i64 {
    for unit in s.encode_utf16() {
        h = h.wrapping_mul(31).wrapping_add(i64::from(unit));
    }
    h
}

/// Port of `String.longHashCode()`.
pub fn long_hash_code(s: &str) -> i64 {
    mix_str(LONG_HASH_SEED, s)
}

/// Port of `MangaParser.generateUid(url: String)`.
pub fn generate_uid(source_name: &str, url: &str) -> i64 {
    mix_str(mix_str(LONG_HASH_SEED, source_name), url)
}

/// Port of `MangaParser.generateUid(id: Long)`.
pub fn generate_uid_from_id(source_name: &str, id: i64) -> i64 {
    mix_str(LONG_HASH_SEED, source_name)
        .wrapping_mul(31)
        .wrapping_add(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    // Reference values computed on the JVM with Kotatsu's algorithm.
    #[test]
    fn matches_kotlin_reference_values() {
        assert_eq!(
            generate_uid("MANGADEX", "a1c7c817-4e59-43b7-9365-09675a149a6f"),
            6262604706699969374
        );
        assert_eq!(
            generate_uid("MANGAPILL", "/manga/2/one-piece"),
            -9015398304376019064
        );
        assert_eq!(generate_uid("MANGAPILL", ""), -4289199082711651192);
        assert_eq!(generate_uid("READMANGA_RU", "/ванпис"), -1159190745707476113);
        // Non-BMP characters hash as two UTF-16 surrogate units, like on the JVM.
        assert_eq!(generate_uid("X", "emoji-😀-é"), -8286394732206545543);
        assert_eq!(generate_uid_from_id("MANGADEX", 123456789), -4289199082588555443);
    }
}
