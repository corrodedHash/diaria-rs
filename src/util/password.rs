use zeroize::Zeroizing;

/// Environment variable that, when set, supplies the encryption password
/// non-interactively (bypassing the terminal prompt). Primarily for the
/// end-to-end tests, which drive the CLI without a TTY.
pub const PASSWORD_ENV: &str = "DIARIA_PASSWORD";

#[mockall::automock]
pub trait PasswordService {
    fn get_password(&self) -> Zeroizing<String>;
}
