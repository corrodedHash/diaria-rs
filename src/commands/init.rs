use crate::{
    crypto::generate_random_bytes,
    entry::{key_manager::create_key_material, repository::DiariaMetaRepository},
    manifest::{Manifest, VaultVersion},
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
        self.repo.create_structure();

        let password = self.password.get_password();
        let symmetric_key = generate_random_bytes::<32>();

        let key_material = create_key_material(password.as_str(), VaultVersion::CURRENT);

        self.repo
            .store_private_key_raw(VaultVersion::CURRENT, &key_material.encrypted_private)?;
        self.repo
            .store_public_key_raw(VaultVersion::CURRENT, &key_material.public)?;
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

    use super::*;
    use crate::crypto::decrypt_private_key;
    use crate::entry::repository::MockDiariaMetaRepository;
    use crate::entry::{PrivateKeys, PublicKey, decode, encode};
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
            .withf(|version, _| *version == VaultVersion::CURRENT)
            .times(1)
            .returning(move |_, bytes| {
                *stored_private.lock().expect("capture lock") = bytes.to_vec();
                Ok(())
            });
        let stored_public = Arc::clone(&public_key_bytes);
        repo.expect_store_public_key_raw()
            .withf(|version, _| *version == VaultVersion::CURRENT)
            .times(1)
            .returning(move |_, bytes| {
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

        let decrypted_private =
            decrypt_private_key("test", &encrypted_private).expect("stored private key decrypts");
        let parsed_private = crate::entry::version02::parse_private_key(&decrypted_private)
            .expect("valid v2 private key");
        let parsed_public = crate::entry::version02::parse_public_key(&captured_public)
            .expect("valid v2 public key");
        let symmetric_key: [u8; 32] = captured_symmetric
            .as_slice()
            .try_into()
            .expect("symmetric key is 32 bytes");

        let encoded = encode(
            &PublicKey::V2(Box::new(parsed_public)),
            "round trip",
            &symmetric_key,
        )
        .expect("encode with stored public key");
        let keys = PrivateKeys::V2 {
            v2: Box::new(parsed_private),
            legacy_v1: None,
        };
        let decoded =
            decode(&keys, &encoded, &symmetric_key).expect("decode with stored private key");
        assert_eq!(decoded.as_str(), "round trip");
    }
}
