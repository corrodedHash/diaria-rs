use std::fmt::Write;

use crate::entry::repository::{DiariaEntryRepository, DiariaMetaRepository};
use crate::manifest::{Manifest, ManifestError, VaultVersion};
use crate::util::stdout_printer::UserOutput;

pub struct Command {
    meta_repo: Box<dyn DiariaMetaRepository>,
    entry_repo: Box<dyn DiariaEntryRepository>,
    user_output: Box<dyn UserOutput>,
}

impl Command {
    pub fn new(
        meta_repo: Box<dyn DiariaMetaRepository>,
        entry_repo: Box<dyn DiariaEntryRepository>,
        user_output: Box<dyn UserOutput>,
    ) -> Self {
        Self {
            meta_repo,
            entry_repo,
            user_output,
        }
    }

    pub fn execute(&self) -> Result<(), Box<dyn std::error::Error>> {
        let base_dir = self.meta_repo.get_base_dir();
        let entries_dir = self.meta_repo.entries_dir();

        // The manifest is the marker that `init` ran: a present, valid manifest
        // means the vault is set up. Its parsed version is the vault format
        // version. Both are derived from a single read so the labels can't
        // drift apart.
        let (vault_version, vault_setup, needs_migration) =
            match self.meta_repo.fetch_manifest_raw() {
                Ok(None) => (
                    "unknown (no manifest)".to_string(),
                    "not initialized (no manifest)".to_string(),
                    false,
                ),
                Ok(Some(bytes)) => match Manifest::parse(&bytes) {
                    Ok(manifest) => (
                        manifest.version.number().to_string(),
                        "initialized".to_string(),
                        manifest.version == VaultVersion::V1,
                    ),
                    Err(ManifestError::UnknownVersion(v)) => (
                        format!("unknown (unsupported version {v})"),
                        format!("not initialized (unsupported manifest version {v})"),
                        false,
                    ),
                    Err(ManifestError::Malformed) => (
                        "unknown (malformed manifest)".to_string(),
                        "not initialized (malformed manifest)".to_string(),
                        false,
                    ),
                    Err(ManifestError::LegacyUnversioned) => (
                        "unknown (no manifest)".to_string(),
                        "not initialized (no manifest)".to_string(),
                        false,
                    ),
                },
                Err(_) => (
                    "unknown (cannot read manifest)".to_string(),
                    "not initialized (cannot read manifest)".to_string(),
                    false,
                ),
            };

        // Key presence is reported per-file; a failed read is treated as
        // missing so a half-initialized vault shows which material is absent.
        let private_found = self.meta_repo.fetch_private_key_raw().is_ok();
        let public_found = self.meta_repo.fetch_public_key_raw().is_ok();
        let symmetric_found = self.meta_repo.fetch_symmetric_key_raw().is_ok();

        // `list_entry_metadata` filters to real diary entries (it parses each
        // filename's timestamp), so incidental files or directories don't
        // inflate the count.
        let entry_count = self.entry_repo.list_entry_metadata().len();

        // The repository port owns the vault-layout check for git sync.
        let git_sync = if self.meta_repo.git_sync_configured() {
            "configured"
        } else {
            "not configured"
        };

        let binary_version = env!("CARGO_PKG_VERSION");
        let found_or_missing = |found: bool| if found { "found" } else { "missing" };

        let mut report = String::new();
        let _ = writeln!(report, "diaria {binary_version}");
        let _ = writeln!(report, "Vault: {}", base_dir.display());
        let _ = writeln!(report, "Entries: {}", entries_dir.display());
        let _ = writeln!(report, "Vault format version: {vault_version}");
        let _ = writeln!(report, "Setup: {vault_setup}");
        if needs_migration {
            let _ = writeln!(
                report,
                "Migration: run `diaria migrate` to upgrade to format version 2"
            );
        }
        report.push_str("Keys:\n");
        let _ = writeln!(
            report,
            "  private key:   {}",
            found_or_missing(private_found)
        );
        let _ = writeln!(
            report,
            "  public key:    {}",
            found_or_missing(public_found)
        );
        let _ = writeln!(
            report,
            "  symmetric key: {}",
            found_or_missing(symmetric_found)
        );
        let _ = writeln!(report, "Entries: {entry_count}");
        let _ = write!(report, "Git sync: {git_sync}");

        self.user_output.print(&report);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::expect_used,
        clippy::unwrap_used,
        reason = "test assertions may unwrap/expect"
    )]

    use std::path::PathBuf;

    use chrono::TimeZone as _;

    use crate::entry::repository::{
        EntryMetadata, MockDiariaEntryRepository, MockDiariaMetaRepository,
    };
    use crate::manifest::Manifest;
    use crate::util::stdout_printer::MockUserOutput;

    use super::*;

    fn io_not_found() -> Box<dyn std::error::Error> {
        Box::new(std::io::Error::new(std::io::ErrorKind::NotFound, "missing"))
    }

    fn entry_at(timestamp: &str) -> EntryMetadata {
        EntryMetadata {
            timestamp: chrono::Local
                .from_local_datetime(
                    &chrono::NaiveDateTime::parse_from_str(timestamp, "%Y-%m-%dT%H:%M:%S").unwrap(),
                )
                .unwrap(),
            size: 1024,
        }
    }

    #[test]
    fn status_reports_an_initialized_vault() {
        let mut meta = MockDiariaMetaRepository::new();
        meta.expect_get_base_dir()
            .returning(|| PathBuf::from("/tmp/diaria"));
        meta.expect_entries_dir()
            .returning(|| PathBuf::from("/tmp/diaria/entries"));
        meta.expect_fetch_manifest_raw()
            .returning(|| Ok(Some(Manifest::current().to_toml().into_bytes())));
        meta.expect_fetch_private_key_raw()
            .returning(|| Ok(vec![1u8; 56]));
        meta.expect_fetch_public_key_raw()
            .returning(|| Ok(vec![2u8; 56]));
        meta.expect_fetch_symmetric_key_raw()
            .returning(|| Ok(vec![3u8; 32]));
        meta.expect_git_sync_configured().returning(|| true);

        let mut entries = MockDiariaEntryRepository::new();
        entries.expect_list_entry_metadata().returning(|| {
            vec![
                entry_at("2026-01-01T00:00:00"),
                entry_at("2026-01-02T00:00:00"),
            ]
        });

        let mut out = MockUserOutput::new();
        out.expect_print()
            .withf(|text| {
                text.contains("Vault format version: 2")
                    && text.contains("Setup: initialized")
                    && text.contains("found")
                    && !text.contains("missing")
                    && text.contains("Entries: 2")
            })
            .return_const(());

        Command::new(Box::new(meta), Box::new(entries), Box::new(out))
            .execute()
            .expect("status should succeed");
    }

    #[test]
    fn status_reports_an_uninitialized_vault() {
        let mut meta = MockDiariaMetaRepository::new();
        meta.expect_get_base_dir()
            .returning(|| PathBuf::from("/tmp/diaria"));
        meta.expect_entries_dir()
            .returning(|| PathBuf::from("/tmp/diaria/entries"));
        meta.expect_fetch_manifest_raw().returning(|| Ok(None));
        meta.expect_fetch_private_key_raw()
            .returning(|| Err(io_not_found()));
        meta.expect_fetch_public_key_raw()
            .returning(|| Err(io_not_found()));
        meta.expect_fetch_symmetric_key_raw()
            .returning(|| Err(io_not_found()));
        meta.expect_git_sync_configured().returning(|| false);

        let mut entries = MockDiariaEntryRepository::new();
        entries
            .expect_list_entry_metadata()
            .returning(std::vec::Vec::new);

        let mut out = MockUserOutput::new();
        out.expect_print()
            .withf(|text| {
                text.contains("Setup: not initialized")
                    && text.contains("missing")
                    && !text.contains("found")
                    && text.contains("Entries: 0")
            })
            .return_const(());

        Command::new(Box::new(meta), Box::new(entries), Box::new(out))
            .execute()
            .expect("status should succeed");
    }
}
