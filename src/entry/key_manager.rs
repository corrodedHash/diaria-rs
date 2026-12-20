use crate::{
    crypto::{PrivateKeyError, decrypt_private_key},
    entry::{
        PrivateKeys, PublicKey,
        repository::DiariaMetaRepository,
        version01::{self, SymmetricKey},
        version02,
    },
    manifest::{Manifest, ManifestError},
    util::password::PasswordService,
};
use thiserror::Error;
use zeroize::Zeroizing;

/// Errors surfaced while loading key material from the vault.
#[derive(Debug, Error)]
pub enum KeyError {
    /// The private key could not be decrypted — almost always a wrong password.
    #[error("failed to decrypt the private key (wrong password?)")]
    Decryption,
    /// A key file could not be read from the vault.
    #[error("failed to read key material from the vault")]
    Io,
    /// Key data has an unexpected format or length.
    #[error("invalid key data")]
    InvalidKeyData,
    /// The AEAD cipher could not be initialised (should not happen).
    #[error("failed to initialise cipher")]
    CipherInit,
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

    fn decrypt_key(password: &str, raw: &[u8]) -> Result<Zeroizing<Vec<u8>>, KeyError> {
        decrypt_private_key(password, raw).map_err(|e| match e {
            PrivateKeyError::Decryption => KeyError::Decryption,
            PrivateKeyError::CipherInit => KeyError::CipherInit,
        })
    }

    fn load_v1_private_key(password: &str, raw: &[u8]) -> Result<Zeroizing<[u8; 56]>, KeyError> {
        let decrypted = Self::decrypt_key(password, raw)?;
        let mut private_key = Zeroizing::new([0u8; 56]);
        let slice = decrypted.get(..56).ok_or(KeyError::InvalidKeyData)?;
        private_key.copy_from_slice(slice);
        Ok(private_key)
    }
}

#[mockall::automock]
pub trait DiariaKeyManager {
    fn load_private_keys(&self) -> Result<PrivateKeys, KeyError>;
    fn load_public_key(&self) -> Result<PublicKey, KeyError>;
    fn load_symmetric_key(&self) -> Result<SymmetricKey, KeyError>;
    /// Read and validate the vault's format version from its manifest.
    ///
    /// Fails with [`ManifestError::LegacyUnversioned`] for a pre-versioning
    /// vault and [`ManifestError::UnknownVersion`] for one written by a newer
    /// binary, so callers can refuse to operate on a format they don't fully
    /// understand.
    fn load_manifest_version(&self) -> Result<u32, ManifestError>;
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

    fn load_public_key(&self) -> Result<PublicKey, KeyError> {
        match self.load_manifest_version()? {
            v if v == u32::from(version01::VERSION) => {
                let key_bytes = self.repo.fetch_public_key_raw().map_err(|_| KeyError::Io)?;
                let key =
                    x448::PublicKey::from_bytes(&key_bytes).ok_or(KeyError::InvalidKeyData)?;
                Ok(PublicKey::V1(key))
            }
            v if v == u32::from(version02::VERSION) => {
                let key_bytes = self.repo.fetch_public_key_raw().map_err(|_| KeyError::Io)?;
                let key = version02::parse_public_key(&key_bytes)
                    .map_err(|_| KeyError::InvalidKeyData)?;
                Ok(PublicKey::V2(Box::new(key)))
            }
            _ => Err(KeyError::InvalidKeyData),
        }
    }

    fn load_manifest_version(&self) -> Result<u32, ManifestError> {
        let raw = self
            .repo
            .fetch_manifest_raw()
            .map_err(|_| ManifestError::Malformed)?
            .ok_or(ManifestError::LegacyUnversioned)?;
        Manifest::parse(&raw).map(|m| m.version)
    }

    fn load_private_keys(&self) -> Result<PrivateKeys, KeyError> {
        let password = self.password.get_password();
        match self.load_manifest_version()? {
            v if v == u32::from(version01::VERSION) => {
                let raw = self
                    .repo
                    .fetch_private_key_raw()
                    .map_err(|_| KeyError::Io)?;
                let key = Self::load_v1_private_key(password.as_str(), &raw)?;
                Ok(PrivateKeys {
                    v1: Some(key),
                    v2: None,
                })
            }
            v if v == u32::from(version02::VERSION) => {
                let raw = self
                    .repo
                    .fetch_private_key_raw()
                    .map_err(|_| KeyError::Io)?;
                let decrypted = Self::decrypt_key(password.as_str(), &raw)?;
                let key = version02::parse_private_key(&decrypted)
                    .map_err(|_| KeyError::InvalidKeyData)?;

                let legacy = self
                    .repo
                    .fetch_legacy_private_key_raw()
                    .map_err(|_| KeyError::Io)?;
                let v1 = match legacy {
                    Some(legacy_raw) => {
                        Some(Self::load_v1_private_key(password.as_str(), &legacy_raw)?)
                    }
                    None => None,
                };

                Ok(PrivateKeys { v1, v2: Some(key) })
            }
            _ => Err(KeyError::InvalidKeyData),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entry::repository::MockDiariaMetaRepository;
    use crate::util::password::MockPasswordService;

    /// Helper: build an `FsKeyManager` wired to a mock repo. The password
    /// service is irrelevant for `load_symmetric_key` and `load_public_key` since
    /// they never prompt for a password.
    fn make_key_manager(repo: MockDiariaMetaRepository) -> FsKeyManager {
        FsKeyManager::new(Box::new(repo), Box::new(MockPasswordService::new()))
    }

    fn v1_manifest_repo() -> MockDiariaMetaRepository {
        let mut repo = MockDiariaMetaRepository::new();
        repo.expect_fetch_manifest_raw()
            .returning(|| Ok(Some(b"version = 1\n".to_vec())));
        repo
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
        let mut repo = v1_manifest_repo();
        repo.expect_fetch_public_key_raw().returning(|| {
            Err(Box::new(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "not found",
            )))
        });

        let km = make_key_manager(repo);
        assert!(matches!(km.load_public_key(), Err(KeyError::Io)));
    }

    #[test]
    fn load_public_key_returns_invalid_key_data_on_bad_bytes() {
        let mut repo = v1_manifest_repo();
        repo.expect_fetch_public_key_raw()
            .returning(|| Ok(vec![0u8; 10]));

        let km = make_key_manager(repo);
        assert!(matches!(
            km.load_public_key(),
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
