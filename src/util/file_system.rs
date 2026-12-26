use std::path::{Path, PathBuf};

use zeroize::Zeroizing;

#[mockall::automock]
pub trait FileSystem {
    fn read_to_string(&self, path: &Path) -> std::io::Result<Zeroizing<String>>;
    fn read_dir_files(&self, directory: &Path) -> std::io::Result<Vec<PathBuf>>;
    fn create_dir_all(&self, path: &Path) -> std::io::Result<()>;
    fn write_text(&self, path: &Path, contents: &str) -> std::io::Result<()>;
}
