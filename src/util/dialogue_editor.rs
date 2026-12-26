#[mockall::automock]
pub trait DialogueEditor {
    fn edit(&self, prompt: &str) -> std::io::Result<String>;
}
