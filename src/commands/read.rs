use std::path::Path;

use crate::entry::{decode, key_manager::DiariaKeyManager, repository::DiariaEntryRepository};
use crate::util::entry_selector::EntrySelector;
use crate::util::stdout_printer::UserOutput;

pub struct Command {
    repository: Box<dyn DiariaEntryRepository>,
    key_manager: Box<dyn DiariaKeyManager>,
    user_output: Box<dyn UserOutput>,
    entry_selector: Box<dyn EntrySelector>,
}

impl Command {
    pub fn new(
        repository: Box<dyn DiariaEntryRepository>,
        key_manager: Box<dyn DiariaKeyManager>,
        user_output: Box<dyn UserOutput>,
        entry_selector: Box<dyn EntrySelector>,
    ) -> Self {
        Self {
            repository,
            key_manager,
            user_output,
            entry_selector,
        }
    }

    pub fn execute(&self, filename: Option<&Path>) -> Result<(), Box<dyn std::error::Error>> {
        let version = self.key_manager.load_manifest_version()?;

        let entry_path = if let Some(f) = filename {
            f.to_path_buf()
        } else {
            let Some(entry_path) = self.user_entry_selection()? else {
                return Ok(());
            };
            entry_path
        };

        let salt = self.key_manager.load_symmetric_key()?;
        let private_keys = self.key_manager.load_private_keys(version)?;
        let data = self.repository.read_entry(&entry_path)?;
        let plaintext = decode(&private_keys, &data, &salt)?;
        self.user_output.print(&plaintext);
        Ok(())
    }

    fn user_entry_selection(
        &self,
    ) -> Result<Option<std::path::PathBuf>, Box<dyn std::error::Error + 'static>> {
        let entries = self.repository.list_entries();
        if entries.is_empty() {
            self.user_output.print("No entries found");
            return Ok(None);
        }
        let selection = self.entry_selector.select(&entries)?;
        let entry = entries.get(selection).ok_or_else(|| {
            format!(
                "entry selector returned invalid index {selection} ({} entries)",
                entries.len()
            )
        })?;
        Ok(Some(entry.clone()))
    }
}

#[cfg(test)]
#[allow(clippy::expect_used, reason = "test assertions may unwrap/expect")]
mod tests {
    use std::path::PathBuf;

    use zeroize::Zeroizing;

    use crate::{
        entry::{
            PrivateKeys, PublicKey, encode, key_manager::MockDiariaKeyManager,
            repository::MockDiariaEntryRepository, version01::generate_keypair,
        },
        manifest::ManifestError,
        util::entry_selector::MockEntrySelector,
        util::stdout_printer::MockUserOutput,
    };

    use super::*;

    const PLAINTEXT: &str = "Hello";

    fn encrypted_fixture() -> (MockDiariaKeyManager, Vec<u8>) {
        let (private_key, public_key) = generate_keypair();
        let salt = [7u8; 32];
        let encoded = encode(&PublicKey::V1(public_key), PLAINTEXT, &salt).expect("encode");
        let private_key_bytes = *private_key.as_bytes();

        let mut key_manager = MockDiariaKeyManager::new();
        key_manager
            .expect_load_manifest_version()
            .returning(|| Ok(crate::manifest::VaultVersion::V1));
        key_manager
            .expect_load_symmetric_key()
            .returning(move || Ok(salt));
        key_manager
            .expect_load_private_keys()
            .returning(move |_| Ok(PrivateKeys::V1(Zeroizing::new(private_key_bytes))));
        (key_manager, encoded)
    }

    #[test]
    fn reads_and_decrypts_entry_given_filename() {
        let (key_manager, encoded) = encrypted_fixture();
        let mut repo = MockDiariaEntryRepository::new();
        repo.expect_read_entry()
            .withf(|path| path == Path::new("entry.diaria"))
            .returning(move |_| Ok(encoded.clone()));

        let mut user_output = MockUserOutput::new();
        user_output
            .expect_print()
            .withf(|text| text == PLAINTEXT)
            .return_const(());

        let entry_selector = MockEntrySelector::new();
        Command::new(
            Box::new(repo),
            Box::new(key_manager),
            Box::new(user_output),
            Box::new(entry_selector),
        )
        .execute(Some(Path::new("entry.diaria")))
        .expect("read should succeed");
    }

    #[test]
    fn rejects_legacy_vault_without_manifest() {
        let repo = MockDiariaEntryRepository::new();

        let mut key_manager = MockDiariaKeyManager::new();
        key_manager
            .expect_load_manifest_version()
            .returning(|| Err(ManifestError::LegacyUnversioned));

        let user_output = MockUserOutput::new();
        let entry_selector = MockEntrySelector::new();

        let err = Command::new(
            Box::new(repo),
            Box::new(key_manager),
            Box::new(user_output),
            Box::new(entry_selector),
        )
        .execute(Some(Path::new("entry.diaria")))
        .expect_err("legacy vault should be rejected");
        assert!(
            err.downcast_ref::<ManifestError>()
                .is_some_and(|e| matches!(e, ManifestError::LegacyUnversioned)),
            "expected LegacyUnversioned, got: {err}"
        );
    }

    #[test]
    fn interactive_selection_reads_selected_entry() {
        let (key_manager, encoded) = encrypted_fixture();
        let entry_path = PathBuf::from("2026-06-21T16:50:46.diaria");

        let listed = entry_path.clone();
        let mut repo = MockDiariaEntryRepository::new();
        repo.expect_list_entries().return_once(move || vec![listed]);
        let expected = entry_path;
        repo.expect_read_entry()
            .withf(move |path| path == expected.as_path())
            .returning(move |_| Ok(encoded.clone()));

        let mut user_output_service = MockUserOutput::new();
        user_output_service
            .expect_print()
            .withf(|text| text == PLAINTEXT)
            .return_const(());

        let mut entry_selector = MockEntrySelector::new();
        entry_selector.expect_select().returning(|_| Ok(0));

        Command::new(
            Box::new(repo),
            Box::new(key_manager),
            Box::new(user_output_service),
            Box::new(entry_selector),
        )
        .execute(None)
        .expect("read should succeed");
    }

    #[test]
    fn interactive_selection_empty_entries_prints_message() {
        let mut repo = MockDiariaEntryRepository::new();
        repo.expect_list_entries().returning(Vec::new);

        let mut key_manager = MockDiariaKeyManager::new();
        key_manager
            .expect_load_manifest_version()
            .returning(|| Ok(crate::manifest::VaultVersion::V1));

        let entry_selector = MockEntrySelector::new();

        let mut user_output_service = MockUserOutput::new();
        user_output_service
            .expect_print()
            .withf(|text| text == "No entries found")
            .return_const(());

        Command::new(
            Box::new(repo),
            Box::new(key_manager),
            Box::new(user_output_service),
            Box::new(entry_selector),
        )
        .execute(None)
        .expect("read should succeed");
    }
}
