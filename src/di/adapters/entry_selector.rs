use std::path::PathBuf;

use dialoguer::FuzzySelect;

use crate::util::entry_selector::EntrySelector;

pub(in crate::di) struct RealEntrySelector;

impl EntrySelector for RealEntrySelector {
    fn select(&self, entries: &[PathBuf]) -> Result<usize, Box<dyn std::error::Error>> {
        let selection = FuzzySelect::with_theme(&dialoguer::theme::ColorfulTheme::default())
            .with_prompt("Select an entry")
            .items(entries.iter().map(|p| {
                p.file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or_else(|| p.to_str().unwrap_or("<invalid>"))
            }))
            .interact()?;
        Ok(selection)
    }
}
