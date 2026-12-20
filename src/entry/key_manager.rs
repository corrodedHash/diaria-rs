use crate::{
    crypto::PrivateKeyError,
    entry::{PrivateKeys, PublicKey, SymmetricKey},
    manifest::{ManifestError, VaultVersion},
};
use thiserror::Error;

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
    fn load_private_keys(&self) -> Result<PrivateKeys, KeyError>;
    fn load_public_key(&self) -> Result<PublicKey, KeyError>;
    fn load_symmetric_key(&self) -> Result<SymmetricKey, KeyError>;
    /// Read and validate the vault's format version from its manifest.
    ///
    /// Fails with [`ManifestError::LegacyUnversioned`] for a pre-versioning
    /// vault and [`ManifestError::UnknownVersion`] for one written by a newer
    /// binary, so callers can refuse to operate on a format they don't fully
    /// understand.
    fn load_manifest_version(&self) -> Result<VaultVersion, ManifestError>;
}
