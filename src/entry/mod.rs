pub mod key_manager;
pub mod payload;
pub mod repository;

pub mod version01;
pub mod version02;

pub use payload::SymmetricKey;

use thiserror::Error;
use x448::PublicKey as X448PublicKey;
use zeroize::Zeroizing;

/// Every entry file begins with this tag, so an entry is self-identifying even
/// when handled outside a vault.
const MAGIC_TAG: &[u8; 6] = b"DIARIA";

/// The long-term encryption public key active for a vault's format version.
pub enum PublicKey {
    V1(X448PublicKey),
    V2(Box<version02::PublicKey>),
}

/// The decryption keys available to a vault. A migrated v2 vault carries the
/// old v1 key alongside its v2 key so earlier entries remain readable.
#[derive(Clone)]
pub enum PrivateKeys {
    V1(Zeroizing<[u8; 56]>),
    V2 {
        v2: Box<version02::PrivateKey>,
        legacy_v1: Option<Zeroizing<[u8; 56]>>,
    },
}

impl PrivateKeys {
    const fn v1(&self) -> Option<&Zeroizing<[u8; 56]>> {
        match self {
            Self::V1(key) => Some(key),
            Self::V2 { legacy_v1, .. } => legacy_v1.as_ref(),
        }
    }

    fn v2(&self) -> Option<&version02::PrivateKey> {
        match self {
            Self::V1(_) => None,
            Self::V2 { v2, .. } => Some(v2.as_ref()),
        }
    }
}

pub fn create_v2_key_material(password: &str) -> (Vec<u8>, Vec<u8>) {
    let (private_key, public_key) = version02::generate_keypair();
    let private_key_bytes = version02::serialize_private_key(&private_key);
    let public_key_bytes = version02::serialize_public_key(&public_key);
    let cipher_key = crate::crypto::encrypt_private_key(password, &private_key_bytes);
    (cipher_key.serialize(), public_key_bytes)
}

/// Envelope-level errors: the framing around a versioned entry body. Errors
/// from decoding the body itself surface through [`EntryError::V1`] or
/// [`EntryError::V2`].
#[derive(Debug, Error)]
pub enum EntryError {
    #[error("Data too short for magic tag and version")]
    DataTooShort,
    #[error("Invalid magic tag")]
    InvalidMagicTag,
    #[error("Unsupported entry version: {0}")]
    UnsupportedVersion(u8),
    #[error("No key available to decrypt version {0} entries")]
    MissingKey(u8),
    #[error(transparent)]
    V1(#[from] version01::EntryError),
    #[error(transparent)]
    V2(#[from] version02::EntryError),
}

/// Encode an entry using the current format version, prepending the envelope
/// header (`MAGIC_TAG || version`) to the versioned body.
pub fn encode(
    public_key: &PublicKey,
    plaintext: &str,
    symmetric_key: &SymmetricKey,
) -> Result<Vec<u8>, EntryError> {
    let (version, body) = match public_key {
        PublicKey::V1(key) => (
            version01::VERSION,
            version01::encode_body(key, plaintext, symmetric_key)?,
        ),
        PublicKey::V2(key) => (
            version02::VERSION,
            version02::encode_body(key, plaintext, symmetric_key)?,
        ),
    };

    let mut result = Vec::with_capacity(MAGIC_TAG.len() + 1 + body.len());
    result.extend_from_slice(MAGIC_TAG);
    result.push(version);
    result.extend_from_slice(&body);
    Ok(result)
}

/// Decode an entry: validate the magic tag, then dispatch on the version byte
/// to the matching body codec.
pub fn decode(
    private_keys: &PrivateKeys,
    data: &[u8],
    symmetric_key: &SymmetricKey,
) -> Result<Zeroizing<String>, EntryError> {
    let magic = data
        .get(..MAGIC_TAG.len())
        .ok_or(EntryError::DataTooShort)?;
    if magic != MAGIC_TAG {
        return Err(EntryError::InvalidMagicTag);
    }

    let version = data
        .get(MAGIC_TAG.len())
        .copied()
        .ok_or(EntryError::DataTooShort)?;
    let body = data
        .get(MAGIC_TAG.len() + 1..)
        .ok_or(EntryError::DataTooShort)?;

    match version {
        version01::VERSION => {
            let key = private_keys.v1().ok_or(EntryError::MissingKey(1))?;
            Ok(version01::decode_body(key, body, symmetric_key)?)
        }
        version02::VERSION => {
            let key = private_keys.v2().ok_or(EntryError::MissingKey(2))?;
            Ok(version02::decode_body(key, body, symmetric_key)?)
        }
        other => Err(EntryError::UnsupportedVersion(other)),
    }
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::expect_used,
        clippy::indexing_slicing,
        reason = "tests may unwrap and index fixed entry bytes"
    )]

    use super::*;

    #[test]
    fn encode_decode_round_trips_v1() {
        let (private_key, public_key) = version01::generate_keypair();
        let symmetric_key = [0u8; 32];
        let message = "Hello, this is a secret message!";
        let encoded =
            encode(&PublicKey::V1(public_key), message, &symmetric_key).expect("Encoding failed");
        let keys = PrivateKeys::V1(Zeroizing::new(*private_key.as_bytes()));
        let decoded = decode(&keys, &encoded, &symmetric_key).expect("Decoding failed");
        assert_eq!(message, decoded.as_str());
    }

    #[test]
    fn encode_decode_round_trips_v2() {
        let (private_key, public_key) = version02::generate_keypair();
        let symmetric_key = [4u8; 32];
        let message = "Hello, this is a post-quantum secret message!";
        let encoded = encode(
            &PublicKey::V2(Box::new(public_key)),
            message,
            &symmetric_key,
        )
        .expect("Encoding failed");
        let keys = PrivateKeys::V2 {
            v2: Box::new(private_key),
            legacy_v1: None,
        };
        let decoded = decode(&keys, &encoded, &symmetric_key).expect("Decoding failed");
        assert_eq!(message, decoded.as_str());
    }

    #[test]
    fn encode_stamps_magic_and_version() {
        let (_, public_key) = version01::generate_keypair();
        let symmetric_key = [0u8; 32];
        let encoded =
            encode(&PublicKey::V1(public_key), "hi", &symmetric_key).expect("Encoding failed");
        assert_eq!(&encoded[..MAGIC_TAG.len()], MAGIC_TAG);
        assert_eq!(encoded[MAGIC_TAG.len()], version01::VERSION);

        let (_, v2_public_key) = version02::generate_keypair();
        let encoded_v2 = encode(
            &PublicKey::V2(Box::new(v2_public_key)),
            "hi",
            &symmetric_key,
        )
        .expect("Encoding failed");
        assert_eq!(&encoded_v2[..MAGIC_TAG.len()], MAGIC_TAG);
        assert_eq!(encoded_v2[MAGIC_TAG.len()], version02::VERSION);
    }

    #[test]
    fn decode_rejects_bad_magic() {
        let (private_key, public_key) = version01::generate_keypair();
        let symmetric_key = [0u8; 32];
        let mut encoded =
            encode(&PublicKey::V1(public_key), "hi", &symmetric_key).expect("Encoding failed");
        encoded[0] = 0x00;
        let keys = PrivateKeys::V1(Zeroizing::new(*private_key.as_bytes()));
        let decoded = decode(&keys, &encoded, &symmetric_key);
        std::assert_matches!(decoded, Err(EntryError::InvalidMagicTag));
    }

    #[test]
    fn decode_rejects_unknown_version() {
        let (private_key, public_key) = version01::generate_keypair();
        let symmetric_key = [0u8; 32];
        let mut encoded =
            encode(&PublicKey::V1(public_key), "hi", &symmetric_key).expect("Encoding failed");
        encoded[MAGIC_TAG.len()] = 0xFF;
        let keys = PrivateKeys::V1(Zeroizing::new(*private_key.as_bytes()));
        let decoded = decode(&keys, &encoded, &symmetric_key);
        std::assert_matches!(decoded, Err(EntryError::UnsupportedVersion(0xFF)));
    }

    #[test]
    fn decode_reports_missing_key_for_version() {
        let (_, public_key) = version02::generate_keypair();
        let symmetric_key = [0u8; 32];
        let encoded = encode(&PublicKey::V2(Box::new(public_key)), "hi", &symmetric_key)
            .expect("Encoding failed");
        let keys = PrivateKeys::V1(Zeroizing::new([0u8; 56]));
        let decoded = decode(&keys, &encoded, &symmetric_key);
        std::assert_matches!(decoded, Err(EntryError::MissingKey(2)));

        let (_, v1_public_key) = version01::generate_keypair();
        let v1_encoded =
            encode(&PublicKey::V1(v1_public_key), "old", &symmetric_key).expect("Encoding failed");
        let (v2_private, _) = version02::generate_keypair();
        let v2_only = PrivateKeys::V2 {
            v2: Box::new(v2_private),
            legacy_v1: None,
        };
        let decoded_v1 = decode(&v2_only, &v1_encoded, &symmetric_key);
        std::assert_matches!(decoded_v1, Err(EntryError::MissingKey(1)));
    }

    #[test]
    fn migrated_keys_decode_v1_and_v2_entries() {
        let (v1_private, v1_public) = version01::generate_keypair();
        let (v2_private, v2_public) = version02::generate_keypair();
        let symmetric_key = [9u8; 32];
        let keys = PrivateKeys::V2 {
            v2: Box::new(v2_private),
            legacy_v1: Some(Zeroizing::new(*v1_private.as_bytes())),
        };

        let v1_entry = encode(&PublicKey::V1(v1_public), "old", &symmetric_key).expect("encode v1");
        let decoded_v1 = decode(&keys, &v1_entry, &symmetric_key).expect("decode v1");
        assert_eq!(decoded_v1.as_str(), "old");

        let v2_entry =
            encode(&PublicKey::V2(Box::new(v2_public)), "new", &symmetric_key).expect("encode v2");
        let decoded_v2 = decode(&keys, &v2_entry, &symmetric_key).expect("decode v2");
        assert_eq!(decoded_v2.as_str(), "new");
    }
}
