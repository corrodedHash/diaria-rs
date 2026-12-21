use std::path::{Path, PathBuf};

use zeroize::Zeroizing;

#[mockall::automock]
pub trait FileSystem {
    fn read_to_string(&self, path: &Path) -> std::io::Result<Zeroizing<String>>;
    fn read_dir_files(&self, directory: &Path) -> std::io::Result<Vec<PathBuf>>;
    fn create_dir_all(&self, path: &Path) -> std::io::Result<()>;
    fn write_text(&self, path: &Path, contents: &str) -> std::io::Result<()>;
}

pub struct RealFileSystem;

#[allow(
    clippy::disallowed_methods,
    reason = "RealFileSystem is the adapter for the general-purpose FileSystem port; vault repository I/O has its own narrow allowance"
)]
impl FileSystem for RealFileSystem {
    fn read_to_string(&self, path: &Path) -> std::io::Result<Zeroizing<String>> {
        std::fs::read_to_string(path).map(Zeroizing::from)
    }

    fn read_dir_files(&self, directory: &Path) -> std::io::Result<Vec<PathBuf>> {
        let mut files = Vec::new();
        for entry in std::fs::read_dir(directory)? {
            let path = entry?.path();
            if path.is_file() {
                files.push(path);
            }
        }
        files.sort();
        Ok(files)
    }

    fn create_dir_all(&self, path: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(path)
    }

    fn write_text(&self, path: &Path, contents: &str) -> std::io::Result<()> {
        std::fs::write(path, contents)
    }
}
