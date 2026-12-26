use std::path::PathBuf;

#[mockall::automock]
pub trait EntrySelector {
    fn select(&self, entries: &[PathBuf]) -> Result<usize, Box<dyn std::error::Error>>;
}
