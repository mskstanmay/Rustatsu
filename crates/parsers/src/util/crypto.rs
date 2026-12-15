//! Port of `CryptoAES`: OpenSSL-compatible AES-256-CBC (CryptoJS `AES.encrypt`).
//!
//! Input is base64 of `"Salted__" + salt(8) + ciphertext`; key and IV come from
//! `EVP_BytesToKey(MD5, password, salt, 1 iteration)`.

use aes::cipher::{BlockDecryptMut, KeyIvInit, block_padding::Pkcs7};
use base64::Engine;
use md5::{Digest, Md5};

use crate::{Error, Result};

type Aes256CbcDec = cbc::Decryptor<aes::Aes256>;

pub fn base64_decode(s: &str) -> Result<Vec<u8>> {
    base64::engine::general_purpose::STANDARD
        .decode(s.trim())
        .map_err(|e| Error::Unsupported(format!("invalid base64: {e}")))
}

pub fn base64_encode(data: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(data)
}

/// Decrypts an OpenSSL "Salted__" payload with a password.
pub fn decrypt_salted(cipher_text_b64: &str, password: &str) -> Result<String> {
    let bytes = base64_decode(cipher_text_b64)?;
    if bytes.len() < 16 {
        return Err(Error::Unsupported("ciphertext too short".into()));
    }
    let (key, iv) = evp_bytes_to_key(password.as_bytes(), &bytes[8..16]);
    decrypt(&bytes[16..], &key, &iv)
}

/// AES-256-CBC with PKCS#7 padding, output decoded as UTF-8.
pub fn decrypt(cipher_text: &[u8], key: &[u8; 32], iv: &[u8; 16]) -> Result<String> {
    let plain = Aes256CbcDec::new(key.into(), iv.into())
        .decrypt_padded_vec_mut::<Pkcs7>(cipher_text)
        .map_err(|_| Error::Unsupported("AES decryption failed (wrong key or padding)".into()))?;
    Ok(String::from_utf8_lossy(&plain).into_owned())
}

fn evp_bytes_to_key(password: &[u8], salt: &[u8]) -> ([u8; 32], [u8; 16]) {
    let mut data = Vec::with_capacity(48);
    let mut prev: Vec<u8> = Vec::new();
    while data.len() < 48 {
        let mut md = Md5::new();
        md.update(&prev);
        md.update(password);
        md.update(salt);
        prev = md.finalize().to_vec();
        data.extend_from_slice(&prev);
    }
    let mut key = [0u8; 32];
    let mut iv = [0u8; 16];
    key.copy_from_slice(&data[..32]);
    iv.copy_from_slice(&data[32..48]);
    (key, iv)
}

/// Hex string to bytes (Madara's `decodeHex`).
pub fn decode_hex(s: &str) -> Result<Vec<u8>> {
    if !s.len().is_multiple_of(2) {
        return Err(Error::Unsupported("hex string must have an even length".into()));
    }
    (0..s.len())
        .step_by(2)
        .map(|i| {
            u8::from_str_radix(&s[i..i + 2], 16).map_err(|e| Error::Unsupported(format!("invalid hex: {e}")))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Ciphertext produced by OpenSSL 3 (OpenSSL omits the `Salted__` header when
    /// `-S` is given, so the test prepends it, as Madara's chapter protector does):
    /// `printf '%s' '["https://x/1.jpg","https://x/2.jpg"]' | openssl enc -aes-256-cbc
    ///  -md md5 -S 0102030405060708 -pass pass:secret -base64 -A`
    const OPENSSL_CT: &str = "G97JTJZifFdvMPn1rJQ4Wls+jLjREqG7i3ZE+RLaH2iXp3RgH6VGufiwqP6JxgyH";

    #[test]
    fn decrypts_openssl_output() {
        let mut salted = b"Salted__".to_vec();
        salted.extend_from_slice(&decode_hex("0102030405060708").unwrap());
        salted.extend_from_slice(&base64_decode(OPENSSL_CT).unwrap());
        let b64 = base64_encode(&salted);
        assert_eq!(
            decrypt_salted(&b64, "secret").unwrap(),
            r#"["https://x/1.jpg","https://x/2.jpg"]"#
        );
        assert!(
            decrypt_salted(&b64, "wrong").is_err(),
            "bad key must fail the padding check"
        );
        assert_eq!(decode_hex("0a10ff").unwrap(), [10, 16, 255]);
    }
}
