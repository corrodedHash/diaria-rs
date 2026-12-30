use std::path::Path;

use crate::entry::{encode, key_manager::DiariaKeyManager, repository::DiariaEntryRepository};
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

    pub fn execute(&self, directory: &Path) -> Result<(), Box<dyn std::error::Error>> {
        let version = self.key_manager.load_manifest_version()?;

        let salt = self.key_manager.load_symmetric_key()?;
        let public_key = self.key_manager.load_public_key(version)?;

        for path in self.file_system.read_dir_files(directory)? {
            let content = self.file_system.read_to_string(&path)?;
            let encoded = encode(&public_key, &content, &salt)?;
            let stem = path
                .file_stem()
                .ok_or_else(|| format!("path {} has no file name", path.display()))?;
            let name = format!("{}.diaria", stem.to_string_lossy());
            self.repository.store_entry(&name, &encoded)?;
        }
        self.user_output
            .print(&format!("Loaded entries from {}", directory.display()));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used, reason = "test assertions may unwrap/expect")]

    use super::*;
    use crate::entry::PublicKey;
    use crate::entry::key_manager::MockDiariaKeyManager;
    use crate::entry::repository::MockDiariaEntryRepository;
    use crate::entry::version01::generate_keypair;
    use crate::util::file_system::MockFileSystem;
    use crate::util::stdout_printer::MockUserOutput;
    use std::path::PathBuf;
    use zeroize::Zeroizing;

    #[test]
    fn imports_directory_files_under_diaria_extension() {
        let (_, public_key) = generate_keypair();
        let salt = [7u8; 32];

        let mut key_manager = MockDiariaKeyManager::new();
        key_manager
            .expect_load_manifest_version()
            .returning(|| Ok(crate::manifest::VaultVersion::V1));
        key_manager
            .expect_load_symmetric_key()
            .returning(move || Ok(salt));
        key_manager
            .expect_load_public_key()
            .returning(move |_| Ok(PublicKey::V1(public_key)));

        let mut file_system = MockFileSystem::new();
        let source_dir = PathBuf::from("/tmp/inbox");
        file_system
            .expect_read_dir_files()
            .withf(move |directory| directory == source_dir)
            .return_once(move |_| Ok(vec![PathBuf::from("/tmp/inbox/2026-06-21T16:50:46.txt")]));
        file_system
            .expect_read_to_string()
            .withf(|path| path == Path::new("/tmp/inbox/2026-06-21T16:50:46.txt"))
            .return_once(|_| Ok(Zeroizing::from("hello".to_string())));

        let mut repository = MockDiariaEntryRepository::new();
        repository
            .expect_store_entry()
            .withf(|name, data| name == "2026-06-21T16:50:46.diaria" && !data.is_empty())
            .times(1)
            .returning(|_, _| Ok(()));

        let mut user_output = MockUserOutput::new();
        user_output
            .expect_print()
            .withf(|text| text.contains("Loaded entries from /tmp/inbox"))
            .times(1)
            .return_const(());

        let command = Command::new(
            Box::new(repository),
            Box::new(key_manager),
            Box::new(file_system),
            Box::new(user_output),
        );
        command
            .execute(Path::new("/tmp/inbox"))
            .expect("load should succeed");
    }
}
