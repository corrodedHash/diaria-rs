use chacha20poly1305::{
    KeyInit as _, XChaCha20Poly1305,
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
    #[error("failed to initialise cipher")]
    CipherInit,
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

        let cipher = XChaCha20Poly1305::new_from_slice(&*encryption_key)
            .map_err(|_| InitError::CipherInit)?;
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

    use super::*;
    use crate::entry::repository::MockDiariaMetaRepository;
    use crate::manifest::CURRENT_VERSION;
    use crate::util::password::MockPasswordService;
    use crate::util::stdout_printer::MockUserOutput;
    use std::path::PathBuf;

    #[test]
    fn stores_key_material_and_manifest() {
        let mut repo = MockDiariaMetaRepository::new();
        repo.expect_create_structure().times(1).returning(|| ());
        repo.expect_get_base_dir()
            .returning(|| PathBuf::from("/tmp/diaria-test"));
        repo.expect_store_private_key_raw()
            .withf(|bytes| bytes.len() > 56)
            .times(1)
            .returning(|_| Ok(()));
        repo.expect_store_public_key_raw()
            .withf(|bytes| bytes.len() == 56)
            .times(1)
            .returning(|_| Ok(()));
        repo.expect_store_symmetric_key_raw()
            .withf(|bytes| bytes.len() == 32)
            .times(1)
            .returning(|_| Ok(()));
        repo.expect_store_manifest_raw()
            .withf(|bytes| {
                std::str::from_utf8(bytes)
                    .is_ok_and(|text| text.contains(&format!("version = {CURRENT_VERSION}")))
            })
            .times(1)
            .returning(|_| Ok(()));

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
    }
}
