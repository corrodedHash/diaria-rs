use crate::{
    crypto::{PrivateKeyError, decrypt_private_key},
    entry::{
        PrivateKeys, PublicKey,
        key_manager::{DiariaKeyManager, KeyError},
        repository::DiariaMetaRepository,
        version01::{self, SymmetricKey},
        version02,
    },
    manifest::{Manifest, ManifestError},
    util::password::PasswordService,
};
use zeroize::Zeroizing;

pub(in crate::di) struct FsKeyManager {
    repo: Box<dyn DiariaMetaRepository>,
    password: Box<dyn PasswordService>,
}

impl FsKeyManager {
    pub(in crate::di) fn new(
        repo: Box<dyn DiariaMetaRepository>,
        password: Box<dyn PasswordService>,
    ) -> Self {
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
#[allow(
    clippy::expect_used,
    clippy::panic,
    reason = "test assertions may unwrap/expect/panic"
)]
mod tests {
    use super::*;
    use crate::entry::repository::MockDiariaMetaRepository;
    use crate::util::password::MockPasswordService;

    const CIPHERTEXT: &[u8] =
        include_bytes!("../../commands/testdata/entries/2026-06-21T16:50:46.diaria");
    const SYMKEY: &[u8] = include_bytes!("../../commands/testdata/key.sym");
    const PRIVATE_KEY: &[u8] = include_bytes!("../../commands/testdata/key.key");
    const PUBLIC_KEY: &[u8] = include_bytes!("../../commands/testdata/key.pub");
    const MANIFEST: &[u8] = include_bytes!("../../commands/testdata/manifest.toml");
    const PLAINTEXT: &str = "Hello";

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

    #[test]
    fn load_manifest_version_rejects_missing_manifest() {
        let mut repo = MockDiariaMetaRepository::new();
        repo.expect_fetch_manifest_raw().returning(|| Ok(None));

        let km = make_key_manager(repo);
        assert!(matches!(
            km.load_manifest_version(),
            Err(ManifestError::LegacyUnversioned)
        ));
    }

    #[test]
    fn fixture_keys_decrypt_fixture_entry() {
        let mut repo = MockDiariaMetaRepository::new();
        repo.expect_fetch_private_key_raw()
            .returning(|| Ok(PRIVATE_KEY.to_vec()));
        repo.expect_fetch_public_key_raw()
            .returning(|| Ok(PUBLIC_KEY.to_vec()));
        repo.expect_fetch_symmetric_key_raw()
            .returning(|| Ok(SYMKEY.to_vec()));
        repo.expect_fetch_manifest_raw()
            .returning(|| Ok(Some(MANIFEST.to_vec())));
        repo.expect_fetch_legacy_private_key_raw()
            .returning(|| Ok(None));

        let mut password = MockPasswordService::new();
        password
            .expect_get_password()
            .return_const(Zeroizing::from("test".to_string()));

        let km = FsKeyManager::new(Box::new(repo), Box::new(password));
        assert_eq!(
            km.load_manifest_version().expect("fixture manifest parses"),
            1
        );
        let public_key = km.load_public_key().expect("fixture public key parses");
        let PublicKey::V1(public_key) = public_key else {
            panic!("fixture vault is v1");
        };
        assert_eq!(public_key.as_bytes().as_slice(), PUBLIC_KEY);
        let symmetric_key = km
            .load_symmetric_key()
            .expect("fixture symmetric key loads");
        let private_keys = km
            .load_private_keys()
            .expect("fixture private key decrypts with password");
        assert!(private_keys.v1.is_some());
        assert!(private_keys.v2.is_none());

        let decoded = crate::entry::decode(&private_keys, CIPHERTEXT, &symmetric_key)
            .expect("fixture entry decodes");
        assert_eq!(decoded.as_str(), PLAINTEXT);
    }
}
