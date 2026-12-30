use crate::{
    entry::{
        key_manager::{create_key_material, decrypt_v1_private_key},
        repository::DiariaMetaRepository,
    },
    manifest::{Manifest, ManifestError, VaultVersion},
    util::password::PasswordService,
    util::stdout_printer::UserOutput,
};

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
        let raw = self
            .repo
            .fetch_manifest_raw()
            .map_err(|_| ManifestError::Malformed)?
            .ok_or(ManifestError::LegacyUnversioned)?;
        let manifest = Manifest::parse(&raw)?;

        match manifest.version {
            VaultVersion::V2 => {
                self.user_output
                    .print("Vault is already at format version 2");
                return Ok(());
            }
            VaultVersion::V1 => {}
        }

        let password = self.password.get_password();
        let old_private = self.repo.fetch_private_key_raw(VaultVersion::V1)?;
        decrypt_v1_private_key(password.as_str(), &old_private)?;

        let v2 = create_key_material(password.as_str(), VaultVersion::CURRENT);
        self.repo
            .store_private_key_raw(VaultVersion::CURRENT, &v2.encrypted_private)?;
        self.repo
            .store_public_key_raw(VaultVersion::CURRENT, &v2.public)?;
        self.repo
            .store_manifest_raw(Manifest::current().to_toml().as_bytes())?;

        self.user_output.print(
            "Migrated vault to format version 2; v1 entries remain readable with the original key",
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used, reason = "test assertions may unwrap/expect")]

    use super::*;
    use crate::{
        crypto::{PrivateKeyError, decrypt_private_key, encrypt_private_key},
        entry::{key_manager::KeyError, repository::MockDiariaMetaRepository, version02},
        util::password::MockPasswordService,
        util::stdout_printer::MockUserOutput,
    };
    use zeroize::Zeroizing;

    #[test]
    fn refuses_unversioned_vault() {
        let mut repo = MockDiariaMetaRepository::new();
        repo.expect_fetch_manifest_raw().returning(|| Ok(None));

        let password = MockPasswordService::new();
        let output = MockUserOutput::new();
        let err = Command::new(Box::new(repo), Box::new(password), Box::new(output))
            .execute()
            .expect_err("unversioned vault should fail");
        assert!(
            err.downcast_ref::<ManifestError>()
                .is_some_and(|e| matches!(e, ManifestError::LegacyUnversioned))
        );
    }

    #[test]
    fn already_current_is_a_noop() {
        let mut repo = MockDiariaMetaRepository::new();
        let current = Manifest::current().to_toml().into_bytes();
        repo.expect_fetch_manifest_raw()
            .returning(move || Ok(Some(current.clone())));

        let password = MockPasswordService::new();
        let mut output = MockUserOutput::new();
        output
            .expect_print()
            .withf(|msg| msg.contains("already at format version 2"))
            .times(1)
            .return_const(());

        Command::new(Box::new(repo), Box::new(password), Box::new(output))
            .execute()
            .expect("current vault should be a no-op");
    }

    #[test]
    fn migrates_v1_vault_without_touching_original_key_files() {
        let old_private = encrypt_private_key("pw", &[5u8; 56]).serialize();

        let mut repo = MockDiariaMetaRepository::new();
        repo.expect_fetch_manifest_raw()
            .returning(|| Ok(Some(b"version = 1\n".to_vec())));
        repo.expect_fetch_private_key_raw()
            .withf(|version| *version == VaultVersion::V1)
            .returning(move |_| Ok(old_private.clone()));
        repo.expect_store_private_key_raw()
            .withf(|version, key| {
                *version == VaultVersion::V2
                    && decrypt_private_key("pw", key)
                        .ok()
                        .and_then(|bytes| version02::parse_private_key(&bytes).ok())
                        .is_some()
            })
            .times(1)
            .returning(|_, _| Ok(()));
        repo.expect_store_public_key_raw()
            .withf(|version, key| {
                *version == VaultVersion::V2 && version02::parse_public_key(key).is_ok()
            })
            .times(1)
            .returning(|_, _| Ok(()));
        let current_manifest = Manifest::current().to_toml().into_bytes();
        repo.expect_store_manifest_raw()
            .withf(move |bytes| bytes == current_manifest.as_slice())
            .times(1)
            .returning(|_| Ok(()));

        let mut password = MockPasswordService::new();
        password
            .expect_get_password()
            .return_const(Zeroizing::from("pw".to_string()));

        let mut output = MockUserOutput::new();
        output
            .expect_print()
            .withf(|msg| msg.contains("Migrated vault to format version 2"))
            .times(1)
            .return_const(());

        Command::new(Box::new(repo), Box::new(password), Box::new(output))
            .execute()
            .expect("migration should succeed");
    }

    #[test]
    fn wrong_password_leaves_v2_untouched() {
        let old_private = encrypt_private_key("pw", &[5u8; 56]).serialize();

        let mut repo = MockDiariaMetaRepository::new();
        repo.expect_fetch_manifest_raw()
            .returning(|| Ok(Some(b"version = 1\n".to_vec())));
        repo.expect_fetch_private_key_raw()
            .returning(move |_| Ok(old_private.clone()));

        let mut password = MockPasswordService::new();
        password
            .expect_get_password()
            .return_const(Zeroizing::from("wrong".to_string()));

        let output = MockUserOutput::new();
        let err = Command::new(Box::new(repo), Box::new(password), Box::new(output))
            .execute()
            .expect_err("wrong password should fail migration");
        assert!(matches!(
            err.downcast_ref::<KeyError>(),
            Some(KeyError::PrivateKey(PrivateKeyError::Decryption))
        ));
    }

    #[test]
    fn does_not_commit_manifest_when_v2_key_write_fails() {
        let old_private = encrypt_private_key("pw", &[5u8; 56]).serialize();

        let mut repo = MockDiariaMetaRepository::new();
        repo.expect_fetch_manifest_raw()
            .returning(|| Ok(Some(b"version = 1\n".to_vec())));
        repo.expect_fetch_private_key_raw()
            .returning(move |_| Ok(old_private.clone()));
        repo.expect_store_private_key_raw()
            .times(1)
            .returning(|_, _| Ok(()));
        repo.expect_store_public_key_raw()
            .times(1)
            .returning(|_, _| {
                Err(Box::new(std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    "permission denied",
                )))
            });

        let mut password = MockPasswordService::new();
        password
            .expect_get_password()
            .return_const(Zeroizing::from("pw".to_string()));

        let output = MockUserOutput::new();
        let err = Command::new(Box::new(repo), Box::new(password), Box::new(output))
            .execute()
            .expect_err("public key write failure should fail migration");
        assert!(
            err.downcast_ref::<std::io::Error>()
                .is_some_and(|e| e.kind() == std::io::ErrorKind::PermissionDenied)
        );
    }
}
