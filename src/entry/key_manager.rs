use thiserror::Error;
use x448::PublicKey as X448PublicKey;
use zeroize::Zeroizing;

use super::version01::SymmetricKey;
use crate::manifest::ManifestError;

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
}

#[mockall::automock]
pub trait DiariaKeyManager {
    fn load_private_key(&self) -> Result<Zeroizing<[u8; 56]>, KeyError>;
    fn load_public_key(&self) -> Result<X448PublicKey, KeyError>;
    fn load_symmetric_key(&self) -> Result<SymmetricKey, KeyError>;
    /// Read and validate the vault's format version from its manifest.
    ///
    /// Fails with [`ManifestError::LegacyUnversioned`] for a pre-versioning
    /// vault and [`ManifestError::UnknownVersion`] for one written by a newer
    /// binary, so callers can refuse to operate on a format they don't fully
    /// understand.
    fn load_manifest_version(&self) -> Result<u32, ManifestError>;
}
