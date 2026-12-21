#![allow(
    clippy::disallowed_methods,
    reason = "architecture test reads repository source files from disk"
)]

use std::path::{Path, PathBuf};

const FORBIDDEN_IN_COMMANDS: &[&str] = &[
    "std::fs::",
    "std::env::",
    "std::process::",
    "std::net::",
    "chrono::Local::now",
    "Local::now",
    "Utc::now",
    "SystemTime::now",
    "rand::",
    "println!",
    "eprintln!",
    "print!",
    "eprint!",
    "RealUserOutput",
    "RealFileSystem",
    "RealGitRunner",
    "RealDialogueEditor",
    "RealEntrySelector",
    "SystemEnvironment",
    "SystemClock",
    "TerminalPasswordService",
    "DiariaFsRepository",
    "FsKeyManager",
];

fn collect_rs_files(dir: &Path, out: &mut Vec<PathBuf>) -> std::io::Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let path = entry?.path();
        if path.is_dir() {
            collect_rs_files(&path, out)?;
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            out.push(path);
        }
    }
    Ok(())
}

fn production_part(source: &str) -> &str {
    source.split("#[cfg(test)]").next().unwrap_or(source)
}

fn production_code_lines(source: &str) -> impl Iterator<Item = &str> {
    production_part(source)
        .lines()
        .filter(|line| !line.trim_start().starts_with("//"))
}

#[test]
fn commands_do_not_bypass_injected_ports_or_reference_concrete_adapters()
-> Result<(), Box<dyn std::error::Error>> {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let commands_dir = manifest_dir.join("src/commands");
    let mut files = Vec::new();
    collect_rs_files(&commands_dir, &mut files)?;
    assert!(!files.is_empty(), "expected command source files");

    for file in files {
        let source = std::fs::read_to_string(&file)?;
        let relative = file.strip_prefix(manifest_dir)?;
        let rel = relative.display();

        for (line_number, line) in production_code_lines(&source).enumerate() {
            let trimmed = line.trim_start();
            assert!(
                !trimmed.starts_with("#![allow") && !trimmed.starts_with("#![expect"),
                "{rel}:{}: module-level lint suppression is not allowed in command production code",
                line_number + 1
            );

            for forbidden in FORBIDDEN_IN_COMMANDS {
                assert!(
                    !line.contains(forbidden),
                    "{rel}:{}: command production code must not use `{forbidden}`; use an injected port or wire the adapter in src/di.rs",
                    line_number + 1
                );
            }
        }
    }

    Ok(())
}

#[test]
fn every_command_has_the_standard_shape_and_unit_tests() -> Result<(), Box<dyn std::error::Error>> {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let registry = std::fs::read_to_string(manifest_dir.join("src/commands.rs"))?;
    let command_names: Vec<&str> = registry
        .lines()
        .filter_map(|line| line.trim().strip_prefix("mod ")?.strip_suffix(';'))
        .collect();
    assert!(!command_names.is_empty(), "expected registered commands");

    for name in command_names {
        let file_candidate = manifest_dir.join(format!("src/commands/{name}.rs"));
        let module_candidate = manifest_dir.join(format!("src/commands/{name}/mod.rs"));
        let path = if file_candidate.exists() {
            file_candidate
        } else {
            module_candidate
        };
        let source = std::fs::read_to_string(&path)?;
        assert!(
            source.contains("pub struct Command"),
            "{} must define `pub struct Command`",
            path.display()
        );
        assert!(
            source.contains("pub fn new("),
            "{} must define `pub fn new(...)`",
            path.display()
        );
        assert!(
            source.contains("pub fn execute("),
            "{} must define `pub fn execute(...)`",
            path.display()
        );
        assert!(
            source.contains("#[cfg(test)]"),
            "{} must include inline mock-driven unit tests",
            path.display()
        );
    }

    Ok(())
}
