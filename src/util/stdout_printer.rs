#[mockall::automock]
pub trait UserOutput {
    fn print(&self, text: &str);
    fn warn(&self, text: &str);
}
