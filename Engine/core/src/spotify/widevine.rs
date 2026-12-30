//! A Widevine device file (`.wvd`) and the license exchange a Spotify AAC file is opened with.
//!
//! Written from the public shape of those formats: the `.wvd` container is `WVD`, a version, a device
//! type and a security level, then the RSA key and the client identification, each with its length.
//! The exchange follows the license protocol's own field layout — a request that names the content by
//! its `pssh`, signed by the device key with PSS/SHA‑1, and an answer whose session key comes back
//! RSA‑encrypted to that same key, from which the encryption and authentication keys are derived with
//! CMAC over a context built from the request, and the content keys arrive AES‑CBC encrypted. The
//! derivation was checked here against the published CMAC and HMAC test vectors, and the whole
//! exchange against a license answer built the same way a server builds it; `Documentation/MediaHarbor.md`
//! keeps the comparison that led here. No other app's code is in this file.

use aes::Aes128;
use rsa::PrivateKey as RsaPrivateKey;
use rsa::pkcs1::DecodeRsaPrivateKey;
use rsa::pkcs8::DecodePrivateKey;
use rsa::pss::SigningKey;
use rsa::signature::{RandomizedSigner, SignatureEncoding};
use rsa::Oaep;
use sha1r::Sha1;
use sha2::{Digest, Sha256};

use crate::{Error, Result};

fn err_data(message: impl Into<String>) -> Error {
    Error::Data(message.into())
}

/// A provisioned Widevine device, as a `.wvd` file holds it. The key is a secret: it is never logged.
pub struct Device {
    /// `1` for a Chrome device, `2` for an Android one.
    device_type: u8,
    key: RsaPrivateKey,
    client_id: Vec<u8>,
}

impl Device {
    /// Parses versions 1 and 2 of the container. A version 1 file may carry a trailing blob after the
    /// client identification, which is not ours to read and is ignored.
    pub fn from_wvd(bytes: &[u8]) -> Result<Self> {
        if bytes.get(..3) != Some(b"WVD") {
            return Err(err_data("not a Widevine device file (bad magic)"));
        }
        let version = *bytes.get(3).ok_or_else(|| err_data("Widevine device file is truncated"))?;
        if version != 1 && version != 2 {
            return Err(err_data(format!("unsupported Widevine device version {version}")));
        }
        let device_type = *bytes.get(4).ok_or_else(|| err_data("Widevine device file is truncated"))?;
        // Byte 5 is the security level and byte 6 the flags; the two blobs follow.
        let mut at = 7;
        let take = |bytes: &[u8], at: &mut usize| -> Result<Vec<u8>> {
            let len = bytes.get(*at..*at + 2)
                .map(|pair| u16::from_be_bytes([pair[0], pair[1]]) as usize)
                .ok_or_else(|| err_data("Widevine device file is truncated"))?;
            *at += 2;
            let blob = bytes.get(*at..*at + len).ok_or_else(|| err_data("Widevine device file is truncated"))?.to_vec();
            *at += len;
            Ok(blob)
        };
        let der = take(bytes, &mut at)?;
        let client_id = take(bytes, &mut at)?;
        if der.is_empty() || client_id.is_empty() {
            return Err(err_data("Widevine device file holds an empty key or client identification"));
        }
        let key = RsaPrivateKey::from_pkcs1_der(&der)
            .or_else(|_| RsaPrivateKey::from_pkcs8_der(&der))
            .map_err(|error| err_data(format!("Widevine device key does not parse: {error}")))?;
        Ok(Self { device_type, key, client_id })
    }

    pub fn is_android(&self) -> bool {
        self.device_type == 2
    }
}

/// What a license answer held: a content key and the id of the samples it opens.
pub struct ContentKey {
    pub id: Vec<u8>,
    pub key: Vec<u8>,
    /// `2` is a streaming key, the kind an audio file takes.
    pub key_type: i64,
}

/// A challenge that has been built, with the request it was built from — the answer is bound to that
/// exact request when its keys are derived.
pub struct Challenge {
    request: Vec<u8>,
}

fn random(count: usize) -> Vec<u8> {
    let mut out = vec![0u8; count];
    getrandom::fill(&mut out).expect("the operating system gives random bytes");
    out
}

/// The bytes a license request names its content with, from what a seek table or a file gives: a whole
/// `pssh` box loses its header, version, system id and key count; a bare key id is wrapped as one.
pub fn pssh_init_data(raw: &[u8]) -> Vec<u8> {
    if raw.len() > 30 {
        if raw.len() > 32 && raw.get(4..8) == Some(b"pssh") {
            return raw[32..].to_vec();
        }
        return raw.to_vec();
    }
    let mut out = Vec::new();
    varint_field(1, 1, &mut out);
    bytes_field(2, raw, &mut out);
    out
}

/// The request id a device is known by: for Android, a random part, zeroes and the time, written as
/// hexadecimal text; for anything else, sixteen random bytes.
pub fn make_request_id(android: bool, counter: u64) -> Vec<u8> {
    if !android {
        return random(16);
    }
    let mut raw = random(4);
    raw.extend_from_slice(&[0u8; 4]);
    raw.extend_from_slice(&counter.to_le_bytes());
    raw.iter().map(|byte| format!("{byte:02X}")).collect::<String>().into_bytes()
}

/// Builds the signed license request for a `pssh` init data at a given time, and returns it ready to
/// post with the request it must be answered against.
pub fn build_challenge(device: &Device, init_data: &[u8], request_id: &[u8], unix_secs: u64) -> Result<(Vec<u8>, Challenge)> {
    let mut named = Vec::new();
    bytes_field(1, init_data, &mut named);
    varint_field(2, 1, &mut named);
    bytes_field(3, request_id, &mut named);
    let mut content = Vec::new();
    bytes_field(1, &named, &mut content);

    let mut request = Vec::new();
    bytes_field(1, &device.client_id, &mut request);
    bytes_field(2, &content, &mut request);
    varint_field(3, 1, &mut request);
    varint_field(4, unix_secs, &mut request);
    varint_field(6, 21, &mut request);
    varint_field(7, unix_secs & 0x7fff_ffff, &mut request);

    let signing = SigningKey::<Sha1>::new(device.key.clone());
    let mut rng = rsa::rand_core::UnwrapErr(getrandom::SysRng);
    let signature = signing.sign_with_rng(&mut rng, &request).to_vec();

    let mut signed = Vec::new();
    varint_field(1, 1, &mut signed);
    bytes_field(2, &request, &mut signed);
    bytes_field(3, &signature, &mut signed);
    Ok((signed, Challenge { request }))
}

fn context(label: &[u8], request: &[u8], bits: u32) -> Vec<u8> {
    let mut out = Vec::with_capacity(label.len() + 1 + request.len() + 4);
    out.extend_from_slice(label);
    out.push(0);
    out.extend_from_slice(request);
    out.extend_from_slice(&bits.to_be_bytes());
    out
}

/// CMAC over AES-128 (RFC 4493), written out because no crate for it is at hand.
fn aes_block(key: &[u8; 16], block: &[u8; 16], encrypt: bool) -> [u8; 16] {
    use aes::cipher::{BlockDecrypt, BlockEncrypt, KeyInit};
    use aes::cipher::generic_array::GenericArray;
    let cipher = Aes128::new(GenericArray::from_slice(key));
    let mut out = GenericArray::clone_from_slice(block);
    if encrypt {
        cipher.encrypt_block(&mut out);
    } else {
        cipher.decrypt_block(&mut out);
    }
    out.into()
}

fn aes_cbc_decrypt_pkcs7(key: &[u8; 16], iv: &[u8], data: &[u8]) -> Result<Vec<u8>> {
    if iv.len() != 16 || data.is_empty() || data.len() % 16 != 0 {
        return Err(err_data("the license key does not open"));
    }
    let mut previous: [u8; 16] = iv.try_into().unwrap();
    let mut out = Vec::with_capacity(data.len());
    for chunk in data.chunks_exact(16) {
        let block: [u8; 16] = chunk.try_into().unwrap();
        let decrypted = aes_block(key, &block, false);
        out.extend(decrypted.iter().zip(previous).map(|(byte, iv)| byte ^ iv));
        previous = block;
    }
    let pad = *out.last().ok_or_else(|| err_data("the license key does not open"))? as usize;
    if pad == 0 || pad > 16 || pad > out.len() || out[out.len() - pad..].iter().any(|byte| *byte as usize != pad) {
        return Err(err_data("the license key does not open"));
    }
    out.truncate(out.len() - pad);
    Ok(out)
}

#[cfg(test)]
fn aes_cbc_encrypt_pkcs7(key: &[u8; 16], iv: &[u8; 16], data: &[u8]) -> Vec<u8> {
    let pad = 16 - data.len() % 16;
    let mut padded = data.to_vec();
    padded.extend(std::iter::repeat_n(pad as u8, pad));
    let mut previous = *iv;
    let mut out = Vec::with_capacity(padded.len());
    for chunk in padded.chunks_exact(16) {
        let mut block: [u8; 16] = chunk.try_into().unwrap();
        for i in 0..16 { block[i] ^= previous[i]; }
        previous = aes_block(key, &block, true);
        out.extend_from_slice(&previous);
    }
    out
}

fn cmac_aes128(key: &[u8; 16], message: &[u8]) -> [u8; 16] {
    fn encrypt_block(key: &[u8; 16], block: &[u8; 16]) -> [u8; 16] {
        aes_block(key, block, true)
    }
    fn doubled(block: [u8; 16]) -> [u8; 16] {
        let overflow = block[0] & 0x80 != 0;
        let mut out = [0u8; 16];
        for i in 0..16 {
            out[i] = (block[i] << 1) | if i + 1 < 16 && block[i + 1] & 0x80 != 0 { 1 } else { 0 };
        }
        if overflow {
            out[15] ^= 0x87;
        }
        out
    }
    let l = encrypt_block(key, &[0u8; 16]);
    let k1 = doubled(l);
    let k2 = doubled(k1);
    let complete = !message.is_empty() && message.len() % 16 == 0;
    let mut blocks: Vec<[u8; 16]> = message.chunks(16).map(|chunk| {
        let mut block = [0u8; 16];
        block[..chunk.len()].copy_from_slice(chunk);
        block
    }).collect();
    if blocks.is_empty() {
        blocks.push([0u8; 16]);
    }
    let last = blocks.len() - 1;
    if complete {
        for i in 0..16 { blocks[last][i] ^= k1[i]; }
    } else {
        blocks[last][message.len() % 16] ^= 0x80;
        for i in 0..16 { blocks[last][i] ^= k2[i]; }
    }
    let mut state = [0u8; 16];
    for block in &blocks {
        for i in 0..16 { state[i] ^= block[i]; }
        state = encrypt_block(key, &state);
    }
    state
}

fn cmac_derive(session_key: &[u8], context: &[u8], counter: u8) -> Result<[u8; 16]> {
    let key: [u8; 16] = session_key.get(..16).ok_or_else(|| err_data("the license session key is short"))?.try_into()
        .map_err(|_| err_data("the license session key is short"))?;
    let mut message = vec![counter];
    message.extend_from_slice(context);
    Ok(cmac_aes128(&key, &message))
}

/// HMAC with SHA‑256, over as many pieces as the signature is made of.
fn hmac_sha256(key: &[u8], pieces: &[&[u8]]) -> [u8; 32] {
    let mut block = [0u8; 64];
    if key.len() > 64 {
        block[..32].copy_from_slice(&Sha256::digest(key));
    } else {
        block[..key.len()].copy_from_slice(key);
    }
    let mut inner = Sha256::new();
    inner.update(block.map(|byte| byte ^ 0x36));
    for piece in pieces {
        inner.update(piece);
    }
    let mut outer = Sha256::new();
    outer.update(block.map(|byte| byte ^ 0x5c));
    outer.update(inner.finalize());
    outer.finalize().into()
}

fn open_key(enc_key: &[u8; 16], id: Vec<u8>, iv: &[u8], encrypted: &[u8], key_type: i64) -> Result<Option<ContentKey>> {
    if iv.len() != 16 || encrypted.is_empty() {
        return Ok(None);
    }
    let key = aes_cbc_decrypt_pkcs7(enc_key, iv, encrypted)?;
    Ok(Some(ContentKey { id, key, key_type }))
}

/// Opens a license answer against the challenge it answers: the session key is RSA‑decrypted with the
/// device key, the encryption and authentication keys are derived from it over the request, the
/// answer's signature is checked, and each content key is AES‑decrypted with the derived key.
pub fn parse_license(device: &Device, challenge: &Challenge, message: &[u8]) -> Result<Vec<ContentKey>> {
    let (mut license, mut signature, mut session_key, mut oemcrypto) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let mut reader = Reader::new(message);
    while let Some((field, value)) = reader.next() {
        if let Field::Bytes(bytes) = value {
            match field {
                2 => license = bytes.to_vec(),
                3 => signature = bytes.to_vec(),
                4 => session_key = bytes.to_vec(),
                6 => oemcrypto = bytes.to_vec(),
                _ => {}
            }
        }
    }
    if license.is_empty() || session_key.is_empty() {
        return Err(err_data("the license answer holds no license or session key"));
    }
    let derived = device.key.decrypt(Oaep::<Sha1>::new(), &session_key)
        .map_err(|_| err_data("the license session key does not open with this device"))?;
    let enc_context = context(b"ENCRYPTION", &challenge.request, 128);
    let mac_context = context(b"AUTHENTICATION", &challenge.request, 512);
    let enc_key = cmac_derive(&derived, &enc_context, 1)?;
    let mut mac_key = cmac_derive(&derived, &mac_context, 1)?.to_vec();
    mac_key.extend_from_slice(&cmac_derive(&derived, &mac_context, 2)?);
    if hmac_sha256(&mac_key, &[&oemcrypto, &license]).as_slice() != signature.as_slice() {
        return Err(err_data("the license answer's signature does not match"));
    }
    let mut keys = Vec::new();
    let mut reader = Reader::new(&license);
    while let Some((field, value)) = reader.next() {
        if field != 3 {
            continue;
        }
        let Field::Bytes(container) = value else { continue };
        let (mut id, mut iv, mut encrypted, mut key_type) = (Vec::new(), Vec::new(), Vec::new(), 0i64);
        let mut inner = Reader::new(container);
        while let Some((field, value)) = inner.next() {
            match (field, value) {
                (1, Field::Bytes(bytes)) => id = bytes.to_vec(),
                (2, Field::Bytes(bytes)) => iv = bytes.to_vec(),
                (3, Field::Bytes(bytes)) => encrypted = bytes.to_vec(),
                (4, Field::Varint(value)) => key_type = value as i64,
                _ => {}
            }
        }
        if let Some(key) = open_key(&enc_key, id, &iv, &encrypted, key_type)? {
            keys.push(key);
        }
    }
    if keys.is_empty() {
        return Err(err_data("the license answer held no content keys"));
    }
    Ok(keys)
}

/// Appends a protobuf varint: seven bits at a time, least significant first.
pub fn varint(mut value: u64, out: &mut Vec<u8>) {
    loop {
        let byte = (value & 0x7f) as u8;
        value >>= 7;
        if value == 0 {
            out.push(byte);
            return;
        }
        out.push(byte | 0x80);
    }
}

fn tag(field: u32, wire: u8, out: &mut Vec<u8>) {
    varint(u64::from(field) << 3 | u64::from(wire), out);
}

/// Appends a length-delimited field.
pub fn bytes_field(field: u32, value: &[u8], out: &mut Vec<u8>) {
    tag(field, 2, out);
    varint(value.len() as u64, out);
    out.extend_from_slice(value);
}

/// Appends a varint field.
pub fn varint_field(field: u32, value: u64, out: &mut Vec<u8>) {
    tag(field, 0, out);
    varint(value, out);
}

/// Reads protobuf fields one at a time, the way the license messages arrive.
pub struct Reader<'a> {
    data: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Self { data, at: 0 }
    }

    fn read_varint(&mut self) -> Option<u64> {
        let mut value = 0u64;
        let mut shift = 0u32;
        loop {
            let byte = *self.data.get(self.at)?;
            self.at += 1;
            if shift < 64 {
                value |= u64::from(byte & 0x7f) << shift;
            }
            if byte & 0x80 == 0 {
                return Some(value);
            }
            shift += 7;
            if shift > 70 {
                return None;
            }
        }
    }

    /// The next field and its bytes where it is length-delimited, its value where it is a varint.
    pub fn next(&mut self) -> Option<(u32, Field<'a>)> {
        let tag = self.read_varint()?;
        let field = (tag >> 3) as u32;
        match tag & 7 {
            0 => self.read_varint().map(|value| (field, Field::Varint(value))),
            2 => {
                let len = self.read_varint()? as usize;
                let value = self.data.get(self.at..self.at + len)?;
                self.at += len;
                Some((field, Field::Bytes(value)))
            }
            1 => {
                self.at += 8;
                self.next()
            }
            5 => {
                self.at += 4;
                self.next()
            }
            _ => None,
        }
    }
}

pub enum Field<'a> {
    Varint(u64),
    Bytes(&'a [u8]),
}

#[cfg(test)]
mod tests {
    use super::*;
    use rsa::pkcs1::EncodeRsaPrivateKey;
    use rsa::signature::Verifier;

    fn test_device() -> (Device, RsaPrivateKey) {
        let mut rng = rsa::rand_core::UnwrapErr(getrandom::SysRng);
        let key = RsaPrivateKey::new(&mut rng, 2048).unwrap();
        let der = key.to_pkcs1_der().unwrap();
        let mut wvd = b"WVD\x02\x02\x03\x00".to_vec();
        wvd.extend_from_slice(&(der.as_bytes().len() as u16).to_be_bytes());
        wvd.extend_from_slice(der.as_bytes());
        wvd.extend_from_slice(&3u16.to_be_bytes());
        wvd.extend_from_slice(b"cid");
        (Device::from_wvd(&wvd).unwrap(), key)
    }

    #[test]
    fn a_wvd_file_gives_up_its_key_and_client() {
        let (device, _) = test_device();
        assert!(device.is_android());
        // A version 1 file with something trailing it still parses.
        let (device, key) = test_device();
        let _ = key;
        let der = device.key.to_pkcs1_der().unwrap();
        let mut v1 = b"WVD\x01\x01\x03\x00".to_vec();
        v1.extend_from_slice(&(der.as_bytes().len() as u16).to_be_bytes());
        v1.extend_from_slice(der.as_bytes());
        v1.extend_from_slice(&1u16.to_be_bytes());
        v1.extend(b"c");
        v1.extend_from_slice(b"trailing");
        let device = Device::from_wvd(&v1).unwrap();
        assert!(!device.is_android());
    }

    #[test]
    fn a_wvd_file_that_is_not_one_is_refused() {
        assert!(Device::from_wvd(b"nope").is_err());
        let mut bad_version = b"WVD\x09\x02\x03\x00".to_vec();
        bad_version.extend_from_slice(&2u16.to_be_bytes());
        assert!(Device::from_wvd(&bad_version).is_err());
        let (device, _) = test_device();
        let der = device.key.to_pkcs1_der().unwrap();
        let mut short = b"WVD\x02\x02\x03\x00".to_vec();
        short.extend_from_slice(&(der.as_bytes().len() as u16).to_be_bytes());
        short.extend_from_slice(der.as_bytes());
        short.extend_from_slice(&9u16.to_be_bytes());
        short.extend(b"ab");
        assert!(Device::from_wvd(&short).is_err());
    }

    #[test]
    fn protobuf_fields_round_trip() {
        let mut out = Vec::new();
        varint_field(1, 300, &mut out);
        bytes_field(2, b"four", &mut out);
        varint_field(7, 1, &mut out);
        let mut reader = Reader::new(&out);
        let mut seen = Vec::new();
        while let Some((field, value)) = reader.next() {
            seen.push(field);
            match (field, value) {
                (2, Field::Bytes(bytes)) => assert_eq!(bytes, b"four"),
                (_, Field::Varint(_)) => {}
                _ => panic!("unexpected field"),
            }
        }
        assert_eq!(seen, [1, 2, 7]);
    }

    #[test]
    fn cmac_matches_the_published_vectors() {
        // RFC 4493, example 1 is an empty message; example 2 is one full block.
        let key: [u8; 16] = [0x2b, 0x7e, 0x15, 0x16, 0x28, 0xae, 0xd2, 0xa6, 0xab, 0xf7, 0x15, 0x88, 0x09, 0xcf, 0x4f, 0x3c];
        assert_eq!(cmac_aes128(&key, &[]), [0xbb, 0x1d, 0x69, 0x29, 0xe9, 0x59, 0x37, 0x28, 0x7f, 0xa3, 0x7d, 0x12, 0x9b, 0x75, 0x67, 0x46]);
        assert_eq!(
            cmac_aes128(&key, &[0x6b, 0xc1, 0xbe, 0xe2, 0x2e, 0x40, 0x9f, 0x96, 0xe9, 0x3d, 0x7e, 0x11, 0x73, 0x93, 0x17, 0x2a]),
            [0x07, 0x0a, 0x16, 0xb4, 0x6b, 0x4d, 0x41, 0x44, 0xf7, 0x9b, 0xdd, 0x9d, 0xd0, 0x4a, 0x28, 0x7c]
        );
    }

    #[test]
    fn hmac_matches_the_published_vector() {
        // RFC 4231, test case 1.
        let key = [0x0bu8; 20];
        assert_eq!(
            hmac_sha256(&key, &[b"Hi There"]),
            [0xb0, 0x34, 0x4c, 0x61, 0xd8, 0xdb, 0x38, 0x53, 0x5c, 0xa8, 0xaf, 0xce, 0xaf, 0x0b, 0xf1, 0x2b,
             0x88, 0x1d, 0xc2, 0x00, 0xc9, 0x83, 0x3d, 0xa7, 0x26, 0xe9, 0x37, 0x6c, 0x2e, 0x32, 0xcf, 0xf7]
        );
    }

    #[test]
    fn a_challenge_is_signed_and_a_license_answer_opens() {

        let (device, key) = test_device();
        let (signed, challenge) = build_challenge(&device, &pssh_init_data(b"pssh"), &make_request_id(true, 1_700_000_000), 1_700_000_000).unwrap();
        let mut reader = Reader::new(&signed);
        let (mut message_type, mut signature) = (0u64, Vec::new());
        while let Some((field, value)) = reader.next() {
            match (field, value) {
                (1, Field::Varint(value)) => message_type = value,
                (3, Field::Bytes(bytes)) => signature = bytes.to_vec(),
                _ => {}
            }
        }
        assert_eq!(message_type, 1);
        let signature = rsa::pss::Signature::try_from(signature.as_slice()).unwrap();
        rsa::pss::VerifyingKey::<Sha1>::new(key.to_public_key()).verify(&challenge.request, &signature).unwrap();

        // The answer, built the way a server builds it.
        let derived = [5u8; 16];
        let enc_key = cmac_derive(&derived, &context(b"ENCRYPTION", &challenge.request, 128), 1).unwrap();
        let mac_context = context(b"AUTHENTICATION", &challenge.request, 512);
        let mut mac_key = cmac_derive(&derived, &mac_context, 1).unwrap().to_vec();
        mac_key.extend_from_slice(&cmac_derive(&derived, &mac_context, 2).unwrap());

        let kid = [8u8; 16];
        let content = [11u8; 16];
        let iv = [3u8; 16];
        let encrypted = aes_cbc_encrypt_pkcs7(&enc_key, &iv, &content);
        let mut container = Vec::new();
        bytes_field(1, &kid, &mut container);
        bytes_field(2, &iv, &mut container);
        bytes_field(3, &encrypted, &mut container);
        varint_field(4, 2, &mut container);
        let mut license = Vec::new();
        bytes_field(3, &container, &mut license);

        let oemcrypto = b"oemcrypto token".to_vec();
        let mac = hmac_sha256(&mac_key, &[&oemcrypto, &license]);
        let mut rng = rsa::rand_core::UnwrapErr(getrandom::SysRng);
        let session_key = key.to_public_key().encrypt(&mut rng, Oaep::<Sha1>::new(), &derived).unwrap();
        let mut answer = Vec::new();
        varint_field(1, 2, &mut answer);
        bytes_field(2, &license, &mut answer);
        bytes_field(3, &mac, &mut answer);
        bytes_field(4, &session_key, &mut answer);
        bytes_field(6, &oemcrypto, &mut answer);

        let keys = parse_license(&device, &challenge, &answer).unwrap();
        assert_eq!(keys.len(), 1);
        assert_eq!(keys[0].id, kid);
        assert_eq!(keys[0].key, content);
        assert_eq!(keys[0].key_type, 2);

        // A tampered answer does not open.
        let mut tampered = answer.clone();
        *tampered.last_mut().unwrap() ^= 1;
        assert!(parse_license(&device, &challenge, &tampered).is_err());
    }
}
