//! Unwrapping Tidal's `keyId` security token and decrypting its AES-128-CTR streams.

use aes::cipher::{BlockDecrypt, KeyInit};
use aes::{Aes128, Aes256, Block};
use base64::Engine as _;
use base64::engine::general_purpose;
use ctr::cipher::{KeyIvInit, StreamCipher};

use crate::{Error, Result};

/// The fixed AES-256 key that wraps Tidal's per-stream security tokens.
const MASTER_KEY: [u8; 32] = [
    0x50, 0x89, 0x53, 0x4c, 0x43, 0x26, 0x98, 0xb7, 0x82, 0x8a, 0x2c, 0x6f, 0xd1, 0xb6, 0xa4, 0xc7,
    0x61, 0xf8, 0xe5, 0x6e, 0x8c, 0x74, 0x68, 0x13, 0x45, 0xfa, 0x3f, 0xba, 0x68, 0x38, 0xe7, 0xae,
];

type Aes128Ctr = ctr::Ctr64BE<Aes128>;

fn cbc256_decrypt(key: &[u8; 32], iv: &[u8; 16], data: &[u8]) -> Result<Vec<u8>> {
    if data.is_empty() || data.len() % 16 != 0 {
        return Err(Error::Data("Tidal key token is not block-aligned".into()));
    }
    let cipher =
        Aes256::new_from_slice(key).map_err(|_| Error::Data("Invalid Tidal key".into()))?;
    let mut out = Vec::with_capacity(data.len());
    let mut previous = *iv;
    for chunk in data.chunks_exact(16) {
        let mut block = Block::clone_from_slice(chunk);
        cipher.decrypt_block(&mut block);
        for i in 0..16 {
            out.push(block[i] ^ previous[i]);
        }
        previous.copy_from_slice(chunk);
    }
    Ok(out)
}

#[cfg(test)]
fn cbc256_encrypt(key: &[u8; 32], iv: &[u8; 16], data: &[u8]) -> Vec<u8> {
    use aes::cipher::BlockEncrypt as _;
    let cipher = Aes256::new_from_slice(key).unwrap();
    let mut padded = data.to_vec();
    let rem = padded.len() % 16;
    if rem != 0 {
        padded.resize(padded.len() + (16 - rem), 0);
    }
    let mut previous = *iv;
    let mut out = Vec::with_capacity(padded.len());
    for chunk in padded.chunks_exact(16) {
        let mut block = Block::clone_from_slice(chunk);
        for i in 0..16 {
            block[i] ^= previous[i];
        }
        cipher.encrypt_block(&mut block);
        previous.copy_from_slice(&block);
        out.extend_from_slice(&block);
    }
    out
}

/// Decrypts a track using a base64 `keyId` holding `16-byte IV || AES-256-CBC(security token)`.
/// The token's first 16 bytes are the AES-128 key and its next 8 bytes the big-endian CTR nonce prefix.
pub(super) fn decrypt_track(data: &[u8], key_id: &str) -> Result<Vec<u8>> {
    decrypt_track_with(data, key_id, &MASTER_KEY)
}

fn decrypt_track_with(data: &[u8], key_id: &str, master: &[u8; 32]) -> Result<Vec<u8>> {
    let wrapped = general_purpose::STANDARD
        .decode(key_id.trim())
        .or_else(|_| general_purpose::URL_SAFE_NO_PAD.decode(key_id.trim()))
        .map_err(|_| Error::Data("Invalid base64 in Tidal keyId".into()))?;
    if wrapped.len() < 32 {
        return Err(Error::Data("Tidal keyId is too short".into()));
    }
    let iv: [u8; 16] = wrapped[..16]
        .try_into()
        .map_err(|_| Error::Data("Invalid Tidal key IV".into()))?;
    let mut encrypted = wrapped[16..].to_vec();
    if encrypted.len() % 16 != 0 {
        encrypted.resize(encrypted.len() + (16 - encrypted.len() % 16), 0);
    }
    let token = cbc256_decrypt(master, &iv, &encrypted)?;
    if token.len() < 24 {
        return Err(Error::Data("Tidal security token is too short".into()));
    }
    let mut counter_iv = [0u8; 16];
    counter_iv[..8].copy_from_slice(&token[16..24]);
    let mut out = data.to_vec();
    Aes128Ctr::new_from_slices(&token[..16], &counter_iv)
        .map_err(|_| Error::Data("Invalid Tidal stream key".into()))?
        .apply_keystream(&mut out);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(text: &str) -> Vec<u8> {
        (0..text.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
            .collect()
    }

    #[test]
    fn aes256_cbc_matches_nist_sp800_38a_vector() {
        let key: [u8; 32] = hex("603deb1015ca71be2b73aef0857d77811f352c073b6108d72d9810a30914dff4")
            .try_into()
            .unwrap();
        let iv: [u8; 16] = hex("000102030405060708090a0b0c0d0e0f").try_into().unwrap();
        let plain = hex("6bc1bee22e409f96e93d7e117393172aae2d8a571e03ac9c9eb76fac45af8e51");
        let expected = hex("f58c4c04d6e5f1ba779eabfb5f7bfbd69cfc4e967edb808d679f777bc6702c7d");
        let encrypted = cbc256_encrypt(&key, &iv, &plain);
        assert_eq!(encrypted, expected[..encrypted.len()]);
        assert_eq!(cbc256_decrypt(&key, &iv, &encrypted).unwrap(), plain);
    }

    #[test]
    fn track_key_id_and_ctr_stream_round_trip() {
        let master = [0x37u8; 32];
        let iv = [0x42u8; 16];
        let mut token = [0u8; 32];
        token[..16].copy_from_slice(&[0x19u8; 16]);
        token[16..24].copy_from_slice(&[0x01, 0x23, 0x45, 0x67, 0x89, 0xab, 0xcd, 0xef]);
        let mut wrapped = iv.to_vec();
        wrapped.extend(cbc256_encrypt(&master, &iv, &token));
        let key_id = general_purpose::STANDARD.encode(wrapped);

        let plain: Vec<u8> = (0..4097).map(|i| (i * 7 % 251) as u8).collect();
        let mut encrypted = plain.clone();
        let mut ctr_iv = [0u8; 16];
        ctr_iv[..8].copy_from_slice(&token[16..24]);
        Aes128Ctr::new_from_slices(&token[..16], &ctr_iv)
            .unwrap()
            .apply_keystream(&mut encrypted);

        assert_eq!(
            decrypt_track_with(&encrypted, &key_id, &master).unwrap(),
            plain
        );

        let mut wrong_iv = [0u8; 16];
        wrong_iv[8..].copy_from_slice(&token[16..24]);
        let mut wrong = encrypted.clone();
        Aes128Ctr::new_from_slices(&token[..16], &wrong_iv)
            .unwrap()
            .apply_keystream(&mut wrong);
        assert_ne!(wrong, plain);
    }

    #[test]
    fn production_master_key_round_trips() {
        let iv = [0x55u8; 16];
        let token: Vec<u8> = (0..24).map(|i| (i * 3 + 1) as u8).collect();
        let mut wrapped = iv.to_vec();
        wrapped.extend(cbc256_encrypt(&MASTER_KEY, &iv, &token));
        let key_id = general_purpose::STANDARD.encode(wrapped);
        let plain = b"fLaC native flac frames".to_vec();
        let mut encrypted = plain.clone();
        let mut ctr_iv = [0u8; 16];
        ctr_iv[..8].copy_from_slice(&token[16..24]);
        Aes128Ctr::new_from_slices(&token[..16], &ctr_iv)
            .unwrap()
            .apply_keystream(&mut encrypted);
        assert_eq!(decrypt_track(&encrypted, &key_id).unwrap(), plain);
        assert!(decrypt_track(&encrypted, "not base64!!!").is_err());
    }
}
