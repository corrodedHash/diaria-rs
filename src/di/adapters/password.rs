use dialoguer::Password;
use zeroize::Zeroizing;

use crate::util::environment::Environment;
use crate::util::password::{PASSWORD_ENV, PasswordService};

pub(in crate::di) struct TerminalPasswordService {
    environment: Box<dyn Environment>,
}

impl TerminalPasswordService {
    pub(in crate::di) fn new(environment: Box<dyn Environment>) -> Self {
        Self { environment }
    }
}

impl PasswordService for TerminalPasswordService {
    #[allow(
        clippy::expect_used,
        reason = "a failed interactive password prompt is unrecoverable here"
    )]
    fn get_password(&self) -> Zeroizing<String> {
        if let Some(password) = self.environment.get(PASSWORD_ENV) {
            return Zeroizing::from(password);
        }
        Zeroizing::from(
            Password::new()
                .with_prompt("Enter encryption password")
                .interact()
                .expect("Failed to read password"),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::environment::MockEnvironment;

    #[test]
    fn uses_password_from_environment_when_set() {
        let mut env = MockEnvironment::new();
        env.expect_get()
            .withf(|key| key == PASSWORD_ENV)
            .return_const(Some("s3cret".to_string()));

        let service = TerminalPasswordService::new(Box::new(env));
        assert_eq!(service.get_password().as_str(), "s3cret");
    }
}
