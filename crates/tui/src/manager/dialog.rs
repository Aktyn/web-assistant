use super::editor;

#[derive(Debug)]
pub(crate) enum Dialog {
    Text {
        title: String,
        editor: editor::TextArea,
        commit: TextCommit,
        input_kind: TextInputKind,
    },
    ChooseTemplate {
        title: String,
        templates: Vec<(&'static str, serde_json::Value)>,
        selected: usize,
        commit: TemplateCommit,
    },
    Confirm {
        message: String,
        action: ConfirmAction,
    },
}

#[derive(Debug, Clone)]
pub(crate) enum TextCommit {
    EditNode(Vec<String>),
    NewProcedure(Vec<String>),
    AddKeyValue(Vec<String>),
    NewFile,
    ConfigField(Vec<String>),
    ConfigDocument,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TextInputKind {
    Text,
    Number,
}

#[derive(Debug)]
pub(crate) enum TemplateCommit {
    AppendStep(Vec<String>),
    ReplaceVariant(Vec<String>),
    SetField(Vec<String>),
    SetConfigField(Vec<String>),
}

#[derive(Debug)]
pub(crate) enum ConfirmAction {
    DeleteWorkflow(usize),
    DiscardDraft(usize),
    ResetWorkflow(usize),
    RemoveArrayItem(Vec<String>),
    DeleteFile(usize),
    DiscardFile,
    ResetConfig,
}
