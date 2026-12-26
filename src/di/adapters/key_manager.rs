use crate::{
    crypto::{CipherPrivateKey, derive_key_from_password},
    entry::{
        key_manager::{DiariaKeyManager, KeyError},
        repository::DiariaMetaRepository,
        version01::SymmetricKey,
    },
    manifest::{Manifest, ManifestError},
    util::password::PasswordService,
};
use chacha20poly1305::{
    Key, XChaCha20Poly1305,
    aead::{Aead, KeyInit},
};
use x448::PublicKey as X448PublicKey;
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

    fn load_public_key(&self) -> Result<X448PublicKey, KeyError> {
        let key_bytes = self.repo.fetch_public_key_raw().map_err(|_| KeyError::Io)?;
        X448PublicKey::from_bytes(&key_bytes).ok_or(KeyError::InvalidKeyData)
    }

    fn load_manifest_version(&self) -> Result<u32, ManifestError> {
        let raw = self
            .repo
            .fetch_manifest_raw()
            .map_err(|_| ManifestError::Malformed)?
            .ok_or(ManifestError::LegacyUnversioned)?;
        Manifest::parse(&raw).map(|m| m.version)
    }

    fn load_private_key(&self) -> Result<Zeroizing<[u8; 56]>, KeyError> {
        let key_bytes = self
            .repo
            .fetch_private_key_raw()
            .map_err(|_| KeyError::Io)?;
        let cipher_key = CipherPrivateKey::from(key_bytes.as_slice());

        let password = self.password.get_password();
        let encryption_key = derive_key_from_password(&password, &cipher_key.salt);

        let cipher = XChaCha20Poly1305::new(&Key::from(*encryption_key));

        let decrypted = Zeroizing::new(
            cipher
                .decrypt(&cipher_key.nonce, cipher_key.ciphertext.as_slice())
                .map_err(|_| KeyError::Decryption)?,
        );

        let mut private_key = Zeroizing::new([0u8; 56]);
        let slice = decrypted.get(..56).ok_or(KeyError::InvalidKeyData)?;
        private_key.copy_from_slice(slice);
        Ok(private_key)
    }
}

#[cfg(test)]
#[allow(clippy::expect_used, reason = "test assertions may unwrap/expect")]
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
        let mut repo = MockDiariaMetaRepository::new();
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
        assert_eq!(public_key.as_bytes().as_slice(), PUBLIC_KEY);
        let symmetric_key = km
            .load_symmetric_key()
            .expect("fixture symmetric key loads");
        let private_key = km
            .load_private_key()
            .expect("fixture private key decrypts with password");

        let decoded = crate::entry::decode(&private_key, CIPHERTEXT, &symmetric_key)
            .expect("fixture entry decodes");
        assert_eq!(decoded.as_str(), PLAINTEXT);
    }
}
