use dialoguer::Editor;

use crate::util::dialogue_editor::DialogueEditor;

pub(in crate::di) struct RealDialogueEditor;

impl DialogueEditor for RealDialogueEditor {
    fn edit(&self, _prompt: &str) -> std::io::Result<String> {
        Editor::default()
            .edit("")
            .map_err(std::io::Error::other)
            .map(std::option::Option::unwrap_or_default)
    }
}
