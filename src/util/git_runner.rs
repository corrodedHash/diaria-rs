#[allow(
    clippy::needless_lifetimes,
    reason = "mockall::automock requires an explicit lifetime on the inner borrowed argument slice"
)]
#[mockall::automock]
pub trait GitRunner {
    fn run<'a>(&self, args: &[&'a str]) -> Result<(), Box<dyn std::error::Error>>;
}
