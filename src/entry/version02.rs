use hpke::{
    Deserializable as _, Kem as _, OpModeR, OpModeS, PskBundle, Serializable as _,
    aead::ChaCha20Poly1305, kdf::KdfTurboShake128, kem::XWing, single_shot_open, single_shot_seal,
};
use std::io::Read;
use thiserror::Error;
use zeroize::Zeroizing;

use super::version01::SymmetricKey;

pub type PublicKey = <XWing as hpke::Kem>::PublicKey;
pub type PrivateKey = <XWing as hpke::Kem>::PrivateKey;

/// The version byte this module reads and writes. The envelope framing (magic
/// tag + version dispatch) lives in [`super`]; this module owns only the v2
/// body codec.
pub const VERSION: u8 = 2;

const INFO: &[u8] = b"diaria-entry-v2";
const AAD: &[u8] = b"DIARIA\x02";
const PSK_ID: &[u8] = b"diaria-key-sym-v2";

#[derive(Debug, Error)]
pub enum EntryError {
    #[error("Ciphertext too short")]
    CiphertextTooShort,
    #[error("Invalid public key")]
    InvalidPublicKey,
    #[error("Invalid private key")]
    InvalidPrivateKey,
    #[error("Invalid encapsulated key")]
    InvalidEncappedKey,
    #[error(transparent)]
    Hpke(#[from] hpke::HpkeError),
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
    #[error("UTF-8 error: {0}")]
    Utf8(#[from] std::string::FromUtf8Error),
}

pub fn generate_keypair() -> (PrivateKey, PublicKey) {
    let mut seed = Zeroizing::new([0u8; 32]);
    rand::fill(&mut *seed);
    XWing::derive_keypair(&*seed)
}

pub fn serialize_private_key(key: &PrivateKey) -> Zeroizing<Vec<u8>> {
    Zeroizing::new(key.to_bytes().to_vec())
}

pub fn serialize_public_key(key: &PublicKey) -> Vec<u8> {
    key.to_bytes().to_vec()
}

pub fn parse_private_key(bytes: &[u8]) -> Result<PrivateKey, EntryError> {
    PrivateKey::from_bytes(bytes).map_err(|_| EntryError::InvalidPrivateKey)
}

pub fn parse_public_key(bytes: &[u8]) -> Result<PublicKey, EntryError> {
    PublicKey::from_bytes(bytes).map_err(|_| EntryError::InvalidPublicKey)
}

fn compress(input: &[u8]) -> Result<Zeroizing<Vec<u8>>, EntryError> {
    let compress_reader = brotli::CompressorReader::new(input, 4096, 11, 22);
    let buf: Vec<u8> = std::io::BufReader::new(compress_reader)
        .bytes()
        .collect::<Result<Vec<u8>, _>>()
        .map_err(EntryError::Io)?;
    Ok(Zeroizing::new(buf))
}

fn decompress(compressed: &[u8]) -> Result<Zeroizing<Vec<u8>>, EntryError> {
    let mut decoder = brotli::Decompressor::new(compressed, 4096);
    let mut buf = Vec::new();
    decoder.read_to_end(&mut buf).map_err(EntryError::Io)?;
    Ok(Zeroizing::new(buf))
}

pub fn encode_body(
    public_key: &PublicKey,
    plaintext: &str,
    symmetric_key: &SymmetricKey,
) -> Result<Vec<u8>, EntryError> {
    let compressed = compress(plaintext.as_bytes())?;
    let psk = PskBundle::new(symmetric_key.as_slice(), PSK_ID)?;
    let mode = OpModeS::Psk(psk);
    let (encapped_key, ciphertext) = single_shot_seal::<ChaCha20Poly1305, KdfTurboShake128, XWing>(
        &mode,
        public_key,
        INFO,
        &compressed,
        AAD,
    )?;

    let encapped_bytes = encapped_key.to_bytes();
    let mut result = Vec::with_capacity(encapped_bytes.len() + ciphertext.len());
    result.extend_from_slice(&encapped_bytes);
    result.extend_from_slice(&ciphertext);
    Ok(result)
}

pub fn decode_body(
    private_key: &PrivateKey,
    body: &[u8],
    symmetric_key: &SymmetricKey,
) -> Result<Zeroizing<String>, EntryError> {
    let encapped_size = <<XWing as hpke::Kem>::EncappedKey as hpke::Serializable>::size();
    if body.len() < encapped_size {
        return Err(EntryError::CiphertextTooShort);
    }
    let (encapped_bytes, ciphertext) = body.split_at(encapped_size);
    let encapped_key = <XWing as hpke::Kem>::EncappedKey::from_bytes(encapped_bytes)
        .map_err(|_| EntryError::InvalidEncappedKey)?;

    let psk = PskBundle::new(symmetric_key.as_slice(), PSK_ID)?;
    let mode = OpModeR::Psk(psk);
    let plaintext = Zeroizing::new(
        single_shot_open::<ChaCha20Poly1305, KdfTurboShake128, XWing>(
            &mode,
            private_key,
            &encapped_key,
            INFO,
            ciphertext,
            AAD,
        )?,
    );

    let mut decompressed = decompress(&plaintext)?;
    let raw = std::mem::take(&mut *decompressed);
    Ok(Zeroizing::from(
        String::from_utf8(raw).map_err(EntryError::Utf8)?,
    ))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used, clippy::indexing_slicing)]

    use super::*;

    #[test]
    fn round_trips() {
        let (private_key, public_key) = generate_keypair();
        let symmetric_key = [7u8; 32];
        let message = "Hello, post-quantum diary!";
        let encoded = encode_body(&public_key, message, &symmetric_key).expect("encode");
        let decoded = decode_body(&private_key, &encoded, &symmetric_key).expect("decode");
        assert_eq!(decoded.as_str(), message);
    }

    #[test]
    fn rejects_tampered_ciphertext() {
        let (private_key, public_key) = generate_keypair();
        let symmetric_key = [7u8; 32];
        let mut encoded = encode_body(&public_key, "secret", &symmetric_key).expect("encode");
        let last = encoded.len() - 1;
        encoded[last] ^= 0x01;
        assert!(decode_body(&private_key, &encoded, &symmetric_key).is_err());
    }

    #[test]
    fn rejects_wrong_symmetric_key() {
        let (private_key, public_key) = generate_keypair();
        let encoded = encode_body(&public_key, "secret", &[7u8; 32]).expect("encode");
        assert!(decode_body(&private_key, &encoded, &[8u8; 32]).is_err());
    }

    #[test]
    fn rejects_wrong_private_key() {
        let (_, public_key) = generate_keypair();
        let (other_private_key, _) = generate_keypair();
        let encoded = encode_body(&public_key, "secret", &[7u8; 32]).expect("encode");
        assert!(decode_body(&other_private_key, &encoded, &[7u8; 32]).is_err());
    }

    #[test]
    fn rejects_short_body() {
        let (private_key, _) = generate_keypair();
        assert!(decode_body(&private_key, b"short", &[7u8; 32]).is_err());
    }

    #[test]
    fn key_serialization_round_trips() {
        let (private_key, public_key) = generate_keypair();
        let private_bytes = serialize_private_key(&private_key);
        let public_bytes = serialize_public_key(&public_key);
        let parsed_private = parse_private_key(&private_bytes).expect("parse private");
        let parsed_public = parse_public_key(&public_bytes).expect("parse public");
        let encoded = encode_body(&parsed_public, "hello", &[3u8; 32]).expect("encode");
        let decoded = decode_body(&parsed_private, &encoded, &[3u8; 32]).expect("decode");
        assert_eq!(decoded.as_str(), "hello");
    }
}
