use std::path::{Path, PathBuf};

pub struct EntryMetadata {
    pub timestamp: chrono::DateTime<chrono::Local>,
    pub size: u64,
}

#[mockall::automock]
pub trait DiariaEntryRepository {
    fn list_entries(&self) -> Vec<PathBuf>;
    fn list_entry_metadata(&self) -> Vec<EntryMetadata>;
    /// Stores an entry under a generated timestamp id, returning that id.
    fn add_entry(&self, entry: &[u8]) -> Result<String, Box<dyn std::error::Error>>;
    /// Stores an entry under an explicit file name (used when importing existing entries).
    fn store_entry(&self, name: &str, entry: &[u8]) -> Result<(), Box<dyn std::error::Error>>;
    fn read_entry(&self, entry_path: &Path) -> Result<Vec<u8>, Box<dyn std::error::Error>>;
}

#[mockall::automock]
pub trait DiariaMetaRepository {
    fn create_structure(&self);
    fn get_base_dir(&self) -> PathBuf;
    fn entries_dir(&self) -> PathBuf;

    fn store_private_key_raw(&self, key: &[u8]) -> Result<(), Box<dyn std::error::Error>>;
    fn store_public_key_raw(&self, key: &[u8]) -> Result<(), Box<dyn std::error::Error>>;
    fn store_legacy_private_key_raw(&self, key: &[u8]) -> Result<(), Box<dyn std::error::Error>>;
    fn store_legacy_public_key_raw(&self, key: &[u8]) -> Result<(), Box<dyn std::error::Error>>;
    fn store_symmetric_key_raw(&self, key: &[u8]) -> Result<(), Box<dyn std::error::Error>>;
    fn store_manifest_raw(&self, manifest: &[u8]) -> Result<(), Box<dyn std::error::Error>>;

    fn fetch_private_key_raw(&self) -> Result<Vec<u8>, Box<dyn std::error::Error>>;
    fn fetch_public_key_raw(&self) -> Result<Vec<u8>, Box<dyn std::error::Error>>;
    /// Read the preserved v1 (`key.v1.*`) private key of a migrated v2 vault,
    /// or `None` when the vault has no legacy key.
    fn fetch_legacy_private_key_raw(&self) -> Result<Option<Vec<u8>>, Box<dyn std::error::Error>>;
    fn fetch_legacy_public_key_raw(&self) -> Result<Option<Vec<u8>>, Box<dyn std::error::Error>>;
    fn fetch_symmetric_key_raw(&self) -> Result<Vec<u8>, Box<dyn std::error::Error>>;
    /// Read the raw `manifest.toml` bytes, or `None` if the vault has no
    /// manifest (a legacy, unversioned "v0" vault).
    fn fetch_manifest_raw(&self) -> Result<Option<Vec<u8>>, Box<dyn std::error::Error>>;
    /// Whether the `entries/` directory is a git repository (i.e. sync is usable).
    fn git_sync_configured(&self) -> bool;
}
