use std::path::PathBuf;

use crate::entry::{decode, key_manager::DiariaKeyManager, repository::DiariaEntryRepository};
use crate::util::file_system::FileSystem;
use crate::util::stdout_printer::UserOutput;

pub struct Command {
    repository: Box<dyn DiariaEntryRepository>,
    key_manager: Box<dyn DiariaKeyManager>,
    file_system: Box<dyn FileSystem>,
    user_output: Box<dyn UserOutput>,
}

impl Command {
    pub fn new(
        repository: Box<dyn DiariaEntryRepository>,
        key_manager: Box<dyn DiariaKeyManager>,
        file_system: Box<dyn FileSystem>,
        user_output: Box<dyn UserOutput>,
    ) -> Self {
        Self {
            repository,
            key_manager,
            file_system,
            user_output,
        }
    }

    pub fn execute(&self, directory: Option<PathBuf>) -> Result<(), Box<dyn std::error::Error>> {
        self.key_manager.load_manifest_version()?;

        let symmetric_key = self.key_manager.load_symmetric_key()?;
        let output_dir = directory.unwrap_or_else(|| PathBuf::from("./dump"));
        self.file_system.create_dir_all(&output_dir)?;

        let private_keys = self.key_manager.load_private_keys()?;
        for path in self.repository.list_entries() {
            let data = self.repository.read_entry(&path)?;
            let plaintext = decode(&private_keys, &data, &symmetric_key)?;
            let stem = path
                .file_stem()
                .ok_or_else(|| format!("entry path {} has no file stem", path.display()))?;
            let dest_path = output_dir.join(stem);
            self.file_system.write_text(&dest_path, &plaintext)?;
        }
        self.user_output
            .print(&format!("Dumped entries to {}", output_dir.display()));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used, reason = "test assertions may unwrap/expect")]

    use super::*;
    use crate::entry::{PrivateKeys, PublicKey, encode};
    use crate::entry::key_manager::MockDiariaKeyManager;
    use crate::entry::repository::MockDiariaEntryRepository;
    use crate::entry::version01::generate_keypair;
    use crate::util::file_system::MockFileSystem;
    use crate::util::stdout_printer::MockUserOutput;
    use std::path::Path;
    use zeroize::Zeroizing;

    #[test]
    fn decrypts_entries_to_output_directory() {
        let (private_key, public_key) = generate_keypair();
        let salt = [7u8; 32];
        let encoded = encode(&PublicKey::V1(public_key), "hello", &salt).expect("encode");
        let private_key_bytes = *private_key.as_bytes();

        let mut key_manager = MockDiariaKeyManager::new();
        key_manager
            .expect_load_manifest_version()
            .returning(|| Ok(1));
        key_manager
            .expect_load_symmetric_key()
            .returning(move || Ok(salt));
        key_manager.expect_load_private_keys().returning(move || {
            Ok(PrivateKeys {
                v1: Some(Zeroizing::new(private_key_bytes)),
                v2: None,
            })
        });

        let mut repository = MockDiariaEntryRepository::new();
        repository
            .expect_list_entries()
            .returning(|| vec![PathBuf::from("/vault/entries/2026-06-21T16:50:46.diaria")]);
        repository
            .expect_read_entry()
            .returning(move |_| Ok(encoded.clone()));

        let mut file_system = MockFileSystem::new();
        file_system
            .expect_create_dir_all()
            .withf(|path| path == Path::new("/tmp/dump"))
            .times(1)
            .returning(|_| Ok(()));
        file_system
            .expect_write_text()
            .withf(|path, contents| {
                path == Path::new("/tmp/dump/2026-06-21T16:50:46") && contents == "hello"
            })
            .times(1)
            .returning(|_, _| Ok(()));

        let mut user_output = MockUserOutput::new();
        user_output
            .expect_print()
            .withf(|text| text.contains("Dumped entries to /tmp/dump"))
            .times(1)
            .return_const(());

        let command = Command::new(
            Box::new(repository),
            Box::new(key_manager),
            Box::new(file_system),
            Box::new(user_output),
        );
        command
            .execute(Some(PathBuf::from("/tmp/dump")))
            .expect("dump should succeed");
    }
}
