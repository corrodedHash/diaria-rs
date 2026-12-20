use thiserror::Error;

use crate::{
    crypto::decrypt_private_key,
    entry::{create_v2_key_material, repository::DiariaMetaRepository, version01},
    manifest::{Manifest, ManifestError, VaultVersion},
    util::password::PasswordService,
    util::stdout_printer::UserOutput,
};

#[derive(Debug, Error)]
pub enum MigrateError {
    #[error("invalid v1 private key")]
    InvalidLegacyKey,
    #[error("invalid v1 public key")]
    InvalidLegacyPublicKey,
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

    fn validate_v1_material(
        password: &str,
        private_key: &[u8],
        public_key: &[u8],
    ) -> Result<(), Box<dyn std::error::Error>> {
        let decrypted = decrypt_private_key(password, private_key)?;
        if version01::parse_private_key(&decrypted).is_none() {
            return Err(Box::new(MigrateError::InvalidLegacyKey));
        }
        if version01::parse_public_key(public_key).is_none() {
            return Err(Box::new(MigrateError::InvalidLegacyPublicKey));
        }
        Ok(())
    }

    fn load_v1_material(
        &self,
        password: &str,
    ) -> Result<(Vec<u8>, Vec<u8>), Box<dyn std::error::Error>> {
        if let (Some(private), Some(public)) = (
            self.repo.fetch_legacy_private_key_raw()?,
            self.repo.fetch_legacy_public_key_raw()?,
        ) && Self::validate_v1_material(password, &private, &public).is_ok()
        {
            return Ok((private, public));
        }

        let private = self.repo.fetch_private_key_raw()?;
        let public = self.repo.fetch_public_key_raw()?;
        Self::validate_v1_material(password, &private, &public)?;
        Ok((private, public))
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
        let (old_private, old_public) = self.load_v1_material(password.as_str())?;

        self.repo.store_legacy_private_key_raw(&old_private)?;
        self.repo.store_legacy_public_key_raw(&old_public)?;

        let (private_key, public_key) = create_v2_key_material(password.as_str());

        self.repo.store_private_key_raw(&private_key)?;
        self.repo.store_public_key_raw(&public_key)?;
        self.repo
            .store_manifest_raw(Manifest::current().to_toml().as_bytes())?;

        self.user_output.print(
            "Migrated vault to format version 2; v1 entries remain readable with the preserved key",
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used)]

    use super::*;
    use crate::crypto::encrypt_private_key;
    use crate::entry::repository::MockDiariaMetaRepository;
    use crate::util::password::MockPasswordService;
    use crate::util::stdout_printer::MockUserOutput;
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
    fn migrates_v1_vault_and_preserves_legacy_keys() {
        let old_private = encrypt_private_key("pw", &[5u8; 56]).serialize();
        let old_public = vec![6u8; 56];

        let mut repo = MockDiariaMetaRepository::new();
        let old_private_for_fetch = old_private.clone();
        let old_public_for_fetch = old_public.clone();
        repo.expect_fetch_manifest_raw()
            .returning(|| Ok(Some(b"version = 1\n".to_vec())));
        repo.expect_fetch_legacy_private_key_raw()
            .returning(|| Ok(None));
        repo.expect_fetch_legacy_public_key_raw()
            .returning(|| Ok(None));
        repo.expect_fetch_private_key_raw()
            .returning(move || Ok(old_private_for_fetch.clone()));
        repo.expect_fetch_public_key_raw()
            .returning(move || Ok(old_public_for_fetch.clone()));
        let legacy_private = old_private;
        repo.expect_store_legacy_private_key_raw()
            .withf(move |key| key == legacy_private.as_slice())
            .times(1)
            .returning(|_| Ok(()));
        let legacy_public = old_public;
        repo.expect_store_legacy_public_key_raw()
            .withf(move |key| key == legacy_public.as_slice())
            .times(1)
            .returning(|_| Ok(()));
        repo.expect_store_private_key_raw()
            .times(1)
            .returning(|_| Ok(()));
        repo.expect_store_public_key_raw()
            .times(1)
            .returning(|_| Ok(()));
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
    fn resumes_interrupted_migration_from_legacy_copies() {
        let legacy_private = encrypt_private_key("pw", &[5u8; 56]).serialize();
        let legacy_public = vec![6u8; 56];

        let mut repo = MockDiariaMetaRepository::new();
        repo.expect_fetch_manifest_raw()
            .returning(|| Ok(Some(b"version = 1\n".to_vec())));
        repo.expect_fetch_legacy_private_key_raw()
            .returning(move || Ok(Some(legacy_private.clone())));
        repo.expect_fetch_legacy_public_key_raw()
            .returning(move || Ok(Some(legacy_public.clone())));
        repo.expect_store_legacy_private_key_raw()
            .times(1)
            .returning(|_| Ok(()));
        repo.expect_store_legacy_public_key_raw()
            .times(1)
            .returning(|_| Ok(()));
        repo.expect_store_private_key_raw()
            .times(1)
            .returning(|_| Ok(()));
        repo.expect_store_public_key_raw()
            .times(1)
            .returning(|_| Ok(()));
        repo.expect_store_manifest_raw()
            .times(1)
            .returning(|_| Ok(()));

        let mut password = MockPasswordService::new();
        password
            .expect_get_password()
            .return_const(Zeroizing::from("pw".to_string()));
        let mut output = MockUserOutput::new();
        output.expect_print().times(1).return_const(());

        Command::new(Box::new(repo), Box::new(password), Box::new(output))
            .execute()
            .expect("interrupted migration should resume");
    }

    #[test]
    fn ignores_truncated_legacy_public_key_and_falls_back_to_primary() {
        let old_private = encrypt_private_key("pw", &[5u8; 56]).serialize();
        let old_public = vec![6u8; 56];

        let mut repo = MockDiariaMetaRepository::new();
        let primary_private = old_private.clone();
        let primary_public = old_public.clone();
        let stored_public = old_public;
        repo.expect_fetch_manifest_raw()
            .returning(|| Ok(Some(b"version = 1\n".to_vec())));
        repo.expect_fetch_legacy_private_key_raw()
            .returning(move || Ok(Some(old_private.clone())));
        repo.expect_fetch_legacy_public_key_raw()
            .returning(|| Ok(Some(vec![6u8; 16])));
        repo.expect_fetch_private_key_raw()
            .returning(move || Ok(primary_private.clone()));
        repo.expect_fetch_public_key_raw()
            .returning(move || Ok(primary_public.clone()));
        repo.expect_store_legacy_private_key_raw()
            .times(1)
            .returning(|_| Ok(()));
        repo.expect_store_legacy_public_key_raw()
            .withf(move |key| key == stored_public.as_slice())
            .times(1)
            .returning(|_| Ok(()));
        repo.expect_store_private_key_raw()
            .times(1)
            .returning(|_| Ok(()));
        repo.expect_store_public_key_raw()
            .times(1)
            .returning(|_| Ok(()));
        repo.expect_store_manifest_raw()
            .times(1)
            .returning(|_| Ok(()));

        let mut password = MockPasswordService::new();
        password
            .expect_get_password()
            .return_const(Zeroizing::from("pw".to_string()));
        let mut output = MockUserOutput::new();
        output.expect_print().times(1).return_const(());

        Command::new(Box::new(repo), Box::new(password), Box::new(output))
            .execute()
            .expect("migration should recover from a malformed legacy copy");
    }
}
