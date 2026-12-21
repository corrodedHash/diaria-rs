use chacha20poly1305::{
    Key, KeyInit as _, XChaCha20Poly1305,
    aead::{Aead as _, Generate as _},
};
use thiserror::Error;

use crate::{
    crypto::{CipherPrivateKey, derive_key_from_password, generate_random_bytes},
    entry::{repository::DiariaMetaRepository, version01::generate_keypair},
    manifest::Manifest,
    util::password::PasswordService,
    util::stdout_printer::UserOutput,
};

#[derive(Debug, Error)]
pub enum InitError {
    #[error("failed to encrypt private key")]
    Encryption,
}

pub struct Command {
    repo: Box<dyn DiariaMetaRepository>,
    password: Box<dyn PasswordService>,
    user_output: Box<dyn UserOutput>,
}

impl Command {
    pub fn new(
        repo: Box<dyn DiariaMetaRepository>,
        password: Box<dyn PasswordService>,
        user_output: Box<dyn UserOutput>,
    ) -> Self {
        Self {
            repo,
            password,
            user_output,
        }
    }

    pub fn execute(&self) -> Result<(), Box<dyn std::error::Error>> {
        self.repo.create_structure();

        let password = self.password.get_password();

        let argon2_salt = generate_random_bytes::<32>();
        let symmetric_key = generate_random_bytes::<32>();

        let (private_key, public_key) = generate_keypair();
        let encryption_key = derive_key_from_password(&password, &argon2_salt);

        let cipher = XChaCha20Poly1305::new(&Key::from(*encryption_key));
        let nonce = chacha20poly1305::XNonce::generate();
        let encrypted_private_key = cipher
            .encrypt(&nonce, &private_key.as_bytes()[..])
            .map_err(|_| InitError::Encryption)?;

        let cipher_key = CipherPrivateKey {
            salt: argon2_salt,
            nonce,
            ciphertext: encrypted_private_key,
        };

        self.repo.store_private_key_raw(&cipher_key.serialize())?;
        self.repo.store_public_key_raw(public_key.as_bytes())?;
        self.repo.store_symmetric_key_raw(&symmetric_key)?;
        self.repo
            .store_manifest_raw(Manifest::current().to_toml().as_bytes())?;

        self.user_output.print(&format!(
            "Initialized diaria in {}",
            self.repo.get_base_dir().display()
        ));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used, reason = "test assertions may unwrap/expect")]

    use std::path::PathBuf;
    use std::sync::{Arc, Mutex};

    use chacha20poly1305::{
        XChaCha20Poly1305,
        aead::{Aead as _, KeyInit as _},
    };
    use x448::{X448_BASEPOINT_BYTES, x448};

    use super::*;
    use crate::crypto::{CipherPrivateKey, derive_key_from_password};
    use crate::entry::repository::MockDiariaMetaRepository;
    use crate::manifest::{CURRENT_VERSION, Manifest};
    use crate::util::password::MockPasswordService;
    use crate::util::stdout_printer::MockUserOutput;

    #[test]
    fn stores_key_material_and_manifest() {
        let private_key_bytes = Arc::new(Mutex::new(Vec::new()));
        let public_key_bytes = Arc::new(Mutex::new(Vec::new()));
        let symmetric_key_bytes = Arc::new(Mutex::new(Vec::new()));
        let manifest_bytes = Arc::new(Mutex::new(Vec::new()));

        let mut repo = MockDiariaMetaRepository::new();
        repo.expect_create_structure().times(1).returning(|| ());
        repo.expect_get_base_dir()
            .returning(|| PathBuf::from("/tmp/diaria-test"));

        let stored_private = Arc::clone(&private_key_bytes);
        repo.expect_store_private_key_raw()
            .times(1)
            .returning(move |bytes| {
                *stored_private.lock().expect("capture lock") = bytes.to_vec();
                Ok(())
            });
        let stored_public = Arc::clone(&public_key_bytes);
        repo.expect_store_public_key_raw()
            .times(1)
            .returning(move |bytes| {
                *stored_public.lock().expect("capture lock") = bytes.to_vec();
                Ok(())
            });
        let stored_symmetric = Arc::clone(&symmetric_key_bytes);
        repo.expect_store_symmetric_key_raw()
            .times(1)
            .returning(move |bytes| {
                *stored_symmetric.lock().expect("capture lock") = bytes.to_vec();
                Ok(())
            });
        let stored_manifest = Arc::clone(&manifest_bytes);
        repo.expect_store_manifest_raw()
            .times(1)
            .returning(move |bytes| {
                *stored_manifest.lock().expect("capture lock") = bytes.to_vec();
                Ok(())
            });

        let mut password = MockPasswordService::new();
        password
            .expect_get_password()
            .return_const(zeroize::Zeroizing::from("test".to_string()));

        let mut user_output = MockUserOutput::new();
        user_output
            .expect_print()
            .withf(|text| text.contains("/tmp/diaria-test"))
            .times(1)
            .return_const(());

        let command = Command::new(Box::new(repo), Box::new(password), Box::new(user_output));
        command.execute().expect("init should succeed");

        let encrypted_private = private_key_bytes.lock().expect("capture lock").clone();
        let captured_public = public_key_bytes.lock().expect("capture lock").clone();
        let captured_symmetric = symmetric_key_bytes.lock().expect("capture lock").clone();
        let captured_manifest = manifest_bytes.lock().expect("capture lock").clone();

        assert_eq!(captured_symmetric.len(), 32);
        assert_eq!(
            std::str::from_utf8(&captured_manifest).expect("manifest is utf-8"),
            format!("version = {CURRENT_VERSION}\n")
        );
        assert_eq!(
            captured_manifest,
            Manifest::current().to_toml().into_bytes()
        );

        let cipher_key = CipherPrivateKey::from(encrypted_private.as_slice());
        let encryption_key = derive_key_from_password("test", &cipher_key.salt);
        let cipher = XChaCha20Poly1305::new(&Key::from(*encryption_key));
        let decrypted = cipher
            .decrypt(&cipher_key.nonce, cipher_key.ciphertext.as_slice())
            .expect("stored private key decrypts with the password");
        let decrypted_private: [u8; 56] = decrypted
            .as_slice()
            .try_into()
            .expect("decrypted private key is 56 bytes");

        let derived_public = x448(decrypted_private, X448_BASEPOINT_BYTES)
            .expect("private key derives a valid public key");
        assert_eq!(derived_public.as_slice(), captured_public.as_slice());
    }
}
