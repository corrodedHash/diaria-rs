use std::process::Command;

#[allow(
    clippy::needless_lifetimes,
    reason = "object-safe trait method over borrowed argument slices"
)]
#[mockall::automock]
pub trait GitRunner {
    fn run<'a>(&self, args: &[&'a str]) -> Result<(), Box<dyn std::error::Error>>;
}

pub struct RealGitRunner;

#[allow(
    clippy::needless_lifetimes,
    reason = "object-safe trait method over borrowed argument slices"
)]
#[allow(
    clippy::disallowed_methods,
    reason = "git runner adapter is the single production process-spawning boundary"
)]
impl GitRunner for RealGitRunner {
    fn run<'a>(&self, args: &[&'a str]) -> Result<(), Box<dyn std::error::Error>> {
        Command::new("git").args(args).status()?;
        Ok(())
    }
}
