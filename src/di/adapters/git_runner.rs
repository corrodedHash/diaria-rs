use std::process::Command;

use crate::util::git_runner::GitRunner;

pub(in crate::di) struct RealGitRunner;

#[allow(
    clippy::disallowed_methods,
    reason = "RealGitRunner is the adapter that spawns git for the sync workflow"
)]
impl GitRunner for RealGitRunner {
    fn run(&self, args: &[&str]) -> Result<(), Box<dyn std::error::Error>> {
        Command::new("git").args(args).status()?;
        Ok(())
    }
}
