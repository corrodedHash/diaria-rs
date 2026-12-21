use crate::{
    crypto::{PrivateKeyError, decrypt_private_key, encrypt_private_key},
    entry::{
        PrivateKeys, PublicKey, SymmetricKey, repository::DiariaMetaRepository, version01,
        version02,
    },
    manifest::{Manifest, ManifestError, VaultVersion},
    util::password::PasswordService,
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

pub struct FsKeyManager {
    repo: Box<dyn DiariaMetaRepository>,
    password: Box<dyn PasswordService>,
}

impl FsKeyManager {
    pub fn new(repo: Box<dyn DiariaMetaRepository>, password: Box<dyn PasswordService>) -> Self {
        Self { repo, password }
    }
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

impl DiariaKeyManager for FsKeyManager {
    fn load_symmetric_key(&self) -> Result<SymmetricKey, KeyError> {
        let key_bytes = self
            .repo
            .fetch_symmetric_key_raw()
            .map_err(|_| KeyError::Io)?;
        let mut symkey = [0u8; 32];
        let slice = key_bytes.get(..32).ok_or(KeyError::InvalidKeyData)?;
        symkey.copy_from_slice(slice);
        Ok(symkey)
    }

    fn load_public_key(&self, version: VaultVersion) -> Result<PublicKey, KeyError> {
        let key_bytes = self
            .repo
            .fetch_public_key_raw(version)
            .map_err(|_| KeyError::Io)?;
        match version {
            VaultVersion::V1 => {
                let key =
                    version01::parse_public_key(&key_bytes).ok_or(KeyError::InvalidKeyData)?;
                Ok(PublicKey::V1(key))
            }
            VaultVersion::V2 => {
                let key = version02::parse_public_key(&key_bytes)
                    .map_err(|_| KeyError::InvalidKeyData)?;
                Ok(PublicKey::V2(Box::new(key)))
            }
        }
    }

    fn load_manifest_version(&self) -> Result<VaultVersion, ManifestError> {
        let raw = self
            .repo
            .fetch_manifest_raw()
            .map_err(|_| ManifestError::Malformed)?
            .ok_or(ManifestError::LegacyUnversioned)?;
        Manifest::parse(&raw).map(|m| m.version)
    }

    fn load_private_keys(&self, version: VaultVersion) -> Result<PrivateKeys, KeyError> {
        let password = self.password.get_password();
        match version {
            VaultVersion::V1 => {
                let raw = self
                    .repo
                    .fetch_private_key_raw(version)
                    .map_err(|_| KeyError::Io)?;
                let key = decrypt_v1_private_key(password.as_str(), &raw)?;
                Ok(PrivateKeys::V1(key))
            }
            VaultVersion::V2 => {
                let raw = self
                    .repo
                    .fetch_private_key_raw(version)
                    .map_err(|_| KeyError::Io)?;
                let decrypted = decrypt_private_key(password.as_str(), &raw)?;
                let key = version02::parse_private_key(&decrypted)
                    .map_err(|_| KeyError::InvalidKeyData)?;

                let legacy = self
                    .repo
                    .fetch_legacy_private_key_raw()
                    .map_err(|_| KeyError::Io)?;
                let legacy_v1 = legacy
                    .map(|legacy_raw| decrypt_v1_private_key(password.as_str(), &legacy_raw))
                    .transpose()?;

                Ok(PrivateKeys::V2 {
                    v2: Box::new(key),
                    legacy_v1,
                })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used)]

    use super::*;
    use crate::entry::repository::MockDiariaMetaRepository;
    use crate::util::password::MockPasswordService;

    fn make_key_manager(repo: MockDiariaMetaRepository) -> FsKeyManager {
        FsKeyManager::new(Box::new(repo), Box::new(MockPasswordService::new()))
    }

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

    #[test]
    fn load_symmetric_key_returns_io_error_on_fetch_error() {
        let mut repo = MockDiariaMetaRepository::new();
        repo.expect_fetch_symmetric_key_raw().returning(|| {
            Err(Box::new(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "not found",
            )))
        });

        let km = make_key_manager(repo);
        assert!(matches!(km.load_symmetric_key(), Err(KeyError::Io)));
    }

    #[test]
    fn load_public_key_returns_io_error_on_fetch_error() {
        let mut repo = MockDiariaMetaRepository::new();
        repo.expect_fetch_public_key_raw().returning(|_| {
            Err(Box::new(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "not found",
            )))
        });

        let km = make_key_manager(repo);
        assert!(matches!(
            km.load_public_key(VaultVersion::V1),
            Err(KeyError::Io)
        ));
    }

    #[test]
    fn load_public_key_returns_invalid_key_data_on_bad_bytes() {
        let mut repo = MockDiariaMetaRepository::new();
        repo.expect_fetch_public_key_raw()
            .returning(|_| Ok(vec![0u8; 10]));

        let km = make_key_manager(repo);
        assert!(matches!(
            km.load_public_key(VaultVersion::V1),
            Err(KeyError::InvalidKeyData)
        ));
    }

    #[test]
    fn load_symmetric_key_returns_invalid_key_data_on_short_file() {
        let mut repo = MockDiariaMetaRepository::new();
        repo.expect_fetch_symmetric_key_raw()
            .returning(|| Ok(vec![0u8; 16]));

        let km = make_key_manager(repo);
        assert!(matches!(
            km.load_symmetric_key(),
            Err(KeyError::InvalidKeyData)
        ));
    }
}
