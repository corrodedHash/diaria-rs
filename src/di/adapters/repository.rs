use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use chrono::{Local, TimeZone as _};
use xdg::BaseDirectories;

use crate::entry::repository::{DiariaEntryRepository, DiariaMetaRepository, EntryMetadata};
use crate::manifest::VaultVersion;
use crate::util::clock::Clock;
use crate::util::stdout_printer::UserOutput;

static TEMP_FILE_COUNTER: AtomicU64 = AtomicU64::new(0);

const fn private_key_name(version: VaultVersion) -> &'static str {
    match version {
        VaultVersion::V1 => "key.key",
        VaultVersion::V2 => "key.v2.key",
    }
}

const fn public_key_name(version: VaultVersion) -> &'static str {
    match version {
        VaultVersion::V1 => "key.pub",
        VaultVersion::V2 => "key.v2.pub",
    }
}

#[allow(
    clippy::disallowed_methods,
    reason = "filesystem repository adapter writes vault files atomically"
)]
fn write_atomic(path: &Path, data: &[u8]) -> io::Result<()> {
    let parent = path
        .parent()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "target path has no parent"))?;
    let file_name = path.file_name().ok_or_else(|| {
        io::Error::new(io::ErrorKind::InvalidInput, "target path has no file name")
    })?;
    let counter = TEMP_FILE_COUNTER.fetch_add(1, Ordering::Relaxed);
    let mut temp_name = std::ffi::OsString::from(".");
    temp_name.push(file_name);
    temp_name.push(format!(".{}.{}.tmp", std::process::id(), counter));
    let temp_path = parent.join(temp_name);

    let result = (|| {
        let mut file = std::fs::File::create(&temp_path)?;
        file.write_all(data)?;
        file.sync_all()?;
        std::fs::rename(&temp_path, path)
    })();

    if let Err(error) = result {
        let _ = std::fs::remove_file(&temp_path);
        return Err(error);
    }
    Ok(())
}

pub(in crate::di) struct DiariaFsRepository {
    output: Box<dyn UserOutput>,
    clock: Box<dyn Clock>,
}

impl DiariaFsRepository {
    pub(in crate::di) fn new(output: Box<dyn UserOutput>, clock: Box<dyn Clock>) -> Self {
        Self { output, clock }
    }

    fn store_file(&self, name: &str, data: &[u8]) -> Result<(), Box<dyn std::error::Error>> {
        write_atomic(&self.get_base_dir().join(name), data)?;
        Ok(())
    }
}

#[allow(
    clippy::disallowed_methods,
    reason = "filesystem repository adapter owns vault entry filesystem access"
)]
impl DiariaEntryRepository for DiariaFsRepository {
    fn list_entries(&self) -> Vec<PathBuf> {
        let entries_dir = self.entries_dir();
        std::fs::read_dir(&entries_dir)
            .ok()
            .map(|entries| {
                entries
                    .filter_map(std::result::Result::ok)
                    .map(|e| e.path())
                    .filter(|p| p.extension().is_some_and(|ext| ext == "diaria"))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default()
    }

    fn add_entry(&self, entry: &[u8]) -> Result<String, Box<dyn std::error::Error>> {
        let timestamp = self.clock.now().format("%Y-%m-%dT%H:%M:%S").to_string();
        self.store_entry(&format!("{timestamp}.diaria"), entry)?;
        Ok(timestamp)
    }

    fn store_entry(&self, name: &str, entry: &[u8]) -> Result<(), Box<dyn std::error::Error>> {
        let entry_path = self.entries_dir().join(name);
        write_atomic(&entry_path, entry)?;
        Ok(())
    }

    fn list_entry_metadata(&self) -> Vec<EntryMetadata> {
        let entries_dir = self.entries_dir();
        std::fs::read_dir(&entries_dir)
            .ok()
            .map(|entries| {
                entries
                    .filter_map(std::result::Result::ok)
                    .filter_map(|e| {
                        let metadata = e.metadata().ok()?;
                        let binding = e.file_name();
                        let timestamp = binding.to_str()?.split('.').next()?;
                        // Entry filenames carry a local, offset-less timestamp
                        // (`%Y-%m-%dT%H:%M:%S`), so parse it as a naive datetime
                        // and anchor it to the local zone. Parsing straight to a
                        // `DateTime` would demand an offset the name never has,
                        // dropping every entry.
                        let naive =
                            chrono::NaiveDateTime::parse_from_str(timestamp, "%Y-%m-%dT%H:%M:%S")
                                .ok()?;
                        Some(EntryMetadata {
                            timestamp: Local.from_local_datetime(&naive).single()?,
                            size: metadata.len(),
                        })
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default()
    }

    fn read_entry(&self, entry_path: &Path) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
        Ok(std::fs::read(entry_path)?)
    }
}

#[allow(
    clippy::disallowed_methods,
    reason = "filesystem repository adapter owns vault metadata filesystem and env access"
)]
impl DiariaMetaRepository for DiariaFsRepository {
    fn get_base_dir(&self) -> PathBuf {
        if let Ok(val) = std::env::var("XDG_DATA_HOME")
            && std::path::Path::new(&val).is_relative()
        {
            self.output.warn(&format!(
                "XDG_DATA_HOME is a relative path (\"{val}\"), ignoring it"
            ));
        }
        #[allow(
            clippy::expect_used,
            reason = "XDG base-directory resolution failure is fatal for the process"
        )]
        BaseDirectories::with_prefix("diaria")
            .get_data_home()
            .expect("Failed to get base dir")
    }

    fn entries_dir(&self) -> PathBuf {
        self.get_base_dir().join("entries")
    }

    fn create_structure(&self) {
        let entries_dir = self.entries_dir();
        #[allow(
            clippy::expect_used,
            reason = "vault directory creation failure is fatal for the process"
        )]
        std::fs::create_dir_all(entries_dir).expect("Failed to create entries directory");
    }

    fn git_sync_configured(&self) -> bool {
        self.entries_dir().join(".git").exists()
    }

    fn store_private_key_raw(
        &self,
        version: VaultVersion,
        key: &[u8],
    ) -> Result<(), Box<dyn std::error::Error>> {
        self.store_file(private_key_name(version), key)
    }

    fn store_public_key_raw(
        &self,
        version: VaultVersion,
        key: &[u8],
    ) -> Result<(), Box<dyn std::error::Error>> {
        self.store_file(public_key_name(version), key)
    }

    fn store_symmetric_key_raw(&self, key: &[u8]) -> Result<(), Box<dyn std::error::Error>> {
        self.store_file("key.sym", key)
    }

    fn store_manifest_raw(&self, manifest: &[u8]) -> Result<(), Box<dyn std::error::Error>> {
        self.store_file("manifest.toml", manifest)
    }

    fn fetch_private_key_raw(
        &self,
        version: VaultVersion,
    ) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
        Ok(std::fs::read(
            self.get_base_dir().join(private_key_name(version)),
        )?)
    }

    fn fetch_public_key_raw(
        &self,
        version: VaultVersion,
    ) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
        Ok(std::fs::read(
            self.get_base_dir().join(public_key_name(version)),
        )?)
    }

    fn fetch_legacy_private_key_raw(&self) -> Result<Option<Vec<u8>>, Box<dyn std::error::Error>> {
        match std::fs::read(self.get_base_dir().join(private_key_name(VaultVersion::V1))) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(Box::new(e)),
        }
    }

    fn fetch_symmetric_key_raw(&self) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
        Ok(std::fs::read(self.get_base_dir().join("key.sym"))?)
    }

    fn fetch_manifest_raw(&self) -> Result<Option<Vec<u8>>, Box<dyn std::error::Error>> {
        match std::fs::read(self.get_base_dir().join("manifest.toml")) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(Box::new(e)),
        }
    }
}

#[cfg(test)]
#[allow(
    clippy::disallowed_methods,
    clippy::expect_used,
    reason = "test assertions and temp-dir setup write files directly"
)]
mod tests {
    use super::*;

    #[test]
    fn write_atomic_replaces_target_without_leaving_temp_files() {
        let counter = TEMP_FILE_COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("diaria-atomic-{}-{counter}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create test dir");
        let target = dir.join("manifest.toml");

        write_atomic(&target, b"first").expect("first write");
        write_atomic(&target, b"second").expect("second write");

        assert_eq!(std::fs::read(&target).expect("read target"), b"second");
        let entries: Vec<_> = std::fs::read_dir(&dir)
            .expect("read test dir")
            .filter_map(std::result::Result::ok)
            .map(|entry| entry.file_name())
            .collect();
        assert_eq!(entries.len(), 1);
        assert_eq!(
            entries.first().and_then(|name| name.to_str()),
            Some("manifest.toml")
        );

        std::fs::remove_dir_all(&dir).expect("clean test dir");
    }
}
