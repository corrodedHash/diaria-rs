use std::process::Command;

#[allow(
    clippy::needless_lifetimes,
    reason = "mockall::automock requires an explicit lifetime on the inner borrowed argument slice"
)]
#[mockall::automock]
pub trait GitRunner {
    fn run<'a>(&self, args: &[&'a str]) -> Result<(), Box<dyn std::error::Error>>;
}

pub struct RealGitRunner;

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
