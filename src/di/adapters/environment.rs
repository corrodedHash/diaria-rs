use crate::util::environment::Environment;

pub(in crate::di) struct SystemEnvironment;

#[allow(
    clippy::disallowed_methods,
    reason = "SystemEnvironment is the adapter for the Environment port; vault repository XDG lookup has its own narrow allowance"
)]
impl Environment for SystemEnvironment {
    fn get(&self, key: &str) -> Option<String> {
        std::env::var(key).ok()
    }
}
