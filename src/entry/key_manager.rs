use crate::{
    crypto::{PrivateKeyError, decrypt_private_key, encrypt_private_key},
    entry::{PrivateKeys, PublicKey, SymmetricKey, version01, version02},
    manifest::{ManifestError, VaultVersion},
};
use thiserror::Error;
use zeroize::Zeroizing;

pub struct GeneratedKeyMaterial {
    pub encrypted_private: Vec<u8>,
    pub public: Vec<u8>,
}

pub fn create_key_material(password: &str, version: VaultVersion) -> GeneratedKeyMaterial {
    match version {
        VaultVersion::V1 => {
            let (private_key, public_key) = version01::generate_keypair();
            GeneratedKeyMaterial {
                encrypted_private: encrypt_private_key(password, private_key.as_bytes())
                    .serialize(),
                public: public_key.as_bytes().to_vec(),
            }
        }
        VaultVersion::V2 => {
            let (private_key, public_key) = version02::generate_keypair();
            let private_key_bytes = version02::serialize_private_key(&private_key);
            GeneratedKeyMaterial {
                encrypted_private: encrypt_private_key(password, &private_key_bytes).serialize(),
                public: version02::serialize_public_key(&public_key),
            }
        }
    }
}

pub fn decrypt_v1_private_key(password: &str, raw: &[u8]) -> Result<Zeroizing<[u8; 56]>, KeyError> {
    let decrypted = decrypt_private_key(password, raw)?;
    version01::parse_private_key(&decrypted).ok_or(KeyError::InvalidKeyData)
}

/// Errors surfaced while loading key material from the vault.
#[derive(Debug, Error)]
pub enum KeyError {
    /// The private key could not be decrypted or parsed.
    #[error(transparent)]
    PrivateKey(#[from] PrivateKeyError),
    /// A key file could not be read from the vault.
    #[error("failed to read key material from the vault")]
    Io,
    /// Key data has an unexpected format or length.
    #[error("invalid key data")]
    InvalidKeyData,
    /// The manifest could not be read or names an unsupported version.
    #[error(transparent)]
    Manifest(#[from] ManifestError),
}

#[mockall::automock]
pub trait DiariaKeyManager {
    fn load_private_keys(&self, version: VaultVersion) -> Result<PrivateKeys, KeyError>;
    fn load_public_key(&self, version: VaultVersion) -> Result<PublicKey, KeyError>;
    fn load_symmetric_key(&self) -> Result<SymmetricKey, KeyError>;
    /// Read and validate the vault's format version from its manifest.
    ///
    /// Fails with [`ManifestError::LegacyUnversioned`] for a pre-versioning
    /// vault and [`ManifestError::UnknownVersion`] for one written by a newer
    /// binary, so callers can refuse to operate on a format they don't fully
    /// understand.
    fn load_manifest_version(&self) -> Result<VaultVersion, ManifestError>;
}

#[cfg(test)]
#[allow(clippy::expect_used, reason = "test assertions may unwrap/expect")]
mod tests {
    use super::*;

    #[test]
    fn generated_material_matches_requested_version() {
        for version in [VaultVersion::V1, VaultVersion::V2] {
            let material = create_key_material("pw", version);
            let private = decrypt_private_key("pw", &material.encrypted_private)
                .expect("decrypt generated private key");
            match version {
                VaultVersion::V1 => {
                    version01::parse_private_key(&private).expect("valid v1 private key");
                    version01::parse_public_key(&material.public).expect("valid v1 public key");
                }
                VaultVersion::V2 => {
                    version02::parse_private_key(&private).expect("valid v2 private key");
                    version02::parse_public_key(&material.public).expect("valid v2 public key");
                }
            }
        }
    }
}
