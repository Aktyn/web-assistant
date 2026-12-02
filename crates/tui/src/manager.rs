mod edit;
mod keys;
mod run;

use crate::{data, editor::TextArea, tree::TreeRow};
use anyhow::Result;
use crossterm::event::{self, Event, KeyEventKind};
use ratatui::DefaultTerminal;
use serde_json::Value;
use std::{
    path::PathBuf,
    sync::{Arc, atomic::AtomicBool},
    time::Duration,
};
use tokio::sync::mpsc::UnboundedReceiver;
use workflow::WorkflowUpdate;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Screen {
    Workflows,
    Files,
    Monitor,
}

#[derive(Debug)]
pub(super) struct OpenFile {
    pub(super) path: PathBuf,
    pub(super) editor: TextArea,
    pub(super) dirty: bool,
}

#[derive(Debug)]
pub(super) enum Dialog {
    Text {
        title: String,
        editor: TextArea,
        commit: TextCommit,
        input_kind: TextInputKind,
    },
    ChooseTemplate {
        title: String,
        templates: Vec<(&'static str, Value)>,
        selected: usize,
        commit: TemplateCommit,
    },
    Confirm {
        message: String,
        action: ConfirmAction,
    },
}

#[derive(Debug, Clone)]
pub(super) enum TextCommit {
    EditNode(Vec<String>),
    NewProcedure(Vec<String>),
    NewFile,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TextInputKind {
    Text,
    Number,
}

#[derive(Debug)]
pub(super) enum TemplateCommit {
    AppendStep(Vec<String>),
    ReplaceVariant(Vec<String>),
    SetField(Vec<String>),
}

#[derive(Debug)]
pub(super) enum ConfirmAction {
    DeleteWorkflow(usize),
    DiscardDraft(usize),
    RemoveArrayItem(Vec<String>),
    DeleteFile(usize),
    DiscardFile,
}

#[derive(Debug)]
pub(super) enum RunEvent {
    Update(WorkflowUpdate),
    Finished(Result<bool, String>),
}

#[derive(Debug)]
pub(super) struct RunState {
    pub(super) name: String,
    pub(super) current_step: String,
    pub(super) state: String,
    pub(super) context: Value,
    pub(super) events: Vec<String>,
    pub(super) error: Option<String>,
}

pub(super) struct App {
    pub(super) config: config::Config,
    pub(super) screen: Screen,
    pub(super) workflows: Vec<data::WorkflowEntry>,
    pub(super) workflow_selected: usize,
    pub(super) workflow_scroll: usize,
    pub(super) workflow_editing: bool,
    pub(super) tree_selected: usize,
    pub(super) workflow_undo: Vec<Value>,
    pub(super) files: Vec<PathBuf>,
    pub(super) file_selected: usize,
    pub(super) file_scroll: usize,
    pub(super) file_preview: Option<String>,
    pub(super) open_file: Option<OpenFile>,
    pub(super) dialog: Option<Dialog>,
    pub(super) status: String,
    pub(super) status_is_error: bool,
    pub(super) run: Option<RunState>,
    pub(super) context_scroll: u16,
    run_receiver: Option<UnboundedReceiver<RunEvent>>,
    run_stop: Option<Arc<AtomicBool>>,
}

impl App {
    async fn new(config: config::Config) -> Result<Self> {
        let workflows = data::load_workflows(&config.workflows_directory).await?;
        let files = data::load_external_files(&config.workflows_directory).await?;
        Ok(Self {
            config,
            screen: Screen::Workflows,
            workflows,
            workflow_selected: 0,
            workflow_scroll: 0,
            workflow_editing: false,
            tree_selected: 0,
            workflow_undo: Vec::new(),
            files,
            file_selected: 0,
            file_scroll: 0,
            file_preview: None,
            open_file: None,
            dialog: None,
            status: "Welcome. Use the key hints below to navigate.".to_string(),
            status_is_error: false,
            run: None,
            context_scroll: 0,
            run_receiver: None,
            run_stop: None,
        })
    }

    pub(super) fn tree_rows(&self) -> Vec<TreeRow> {
        self.workflows
            .get(self.workflow_selected)
            .and_then(|entry| entry.document.as_ref())
            .map_or_else(Vec::new, crate::tree::flatten)
    }

    pub(super) fn set_status(&mut self, message: impl Into<String>) {
        self.status = message.into();
        self.status_is_error = false;
    }

    pub(super) fn set_error(&mut self, message: impl Into<String>) {
        self.status = message.into();
        self.status_is_error = true;
    }

    pub(super) async fn reload_workflows(&mut self) -> Result<()> {
        self.workflows = data::load_workflows(&self.config.workflows_directory).await?;
        self.workflow_selected = self
            .workflow_selected
            .min(self.workflows.len().saturating_sub(1));
        self.tree_selected = self
            .tree_selected
            .min(self.tree_rows().len().saturating_sub(1));
        Ok(())
    }

    pub(super) async fn reload_files(&mut self) -> Result<()> {
        self.files = data::load_external_files(&self.config.workflows_directory).await?;
        self.file_selected = self.file_selected.min(self.files.len().saturating_sub(1));
        Ok(())
    }
}

pub async fn render_tui(config: config::Config, _config_path: PathBuf) -> Result<()> {
    let app = App::new(config).await?;
    let mut terminal = ratatui::init();
    let result = run(&mut terminal, app).await;
    ratatui::restore();
    result
}

async fn run(terminal: &mut DefaultTerminal, mut app: App) -> Result<()> {
    loop {
        app.process_run_events();
        terminal.draw(|frame| crate::ui::draw(frame, &app))?;
        if event::poll(Duration::from_millis(50))?
            && let Event::Key(key) = event::read()?
            && key.kind == KeyEventKind::Press
        {
            match app.handle_key(key).await {
                Ok(true) => break,
                Ok(false) => {}
                Err(error) => app.set_error(format!("{error:#}")),
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use anyhow::Context;
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

    fn test_app() -> App {
        App {
            config: config::Config::default(),
            screen: Screen::Workflows,
            workflows: vec![data::WorkflowEntry::draft()],
            workflow_selected: 0,
            workflow_scroll: 0,
            workflow_editing: true,
            tree_selected: 0,
            workflow_undo: Vec::new(),
            files: Vec::new(),
            file_selected: 0,
            file_scroll: 0,
            file_preview: None,
            open_file: None,
            dialog: None,
            status: String::new(),
            status_is_error: false,
            run: None,
            context_scroll: 0,
            run_receiver: None,
            run_stop: None,
        }
    }

    fn select_field(app: &mut App, path: &[&str]) -> Result<()> {
        app.tree_selected = app
            .tree_rows()
            .iter()
            .position(|row| row.path.iter().map(String::as_str).eq(path.iter().copied()))
            .context("Test workflow field was not found")?;
        Ok(())
    }

    #[tokio::test]
    async fn ctrl_s_accepts_a_workflow_field_edit() -> Result<()> {
        let mut app = test_app();
        select_field(&mut app, &["name"])?;
        app.handle_key(KeyEvent::new(KeyCode::Char('e'), KeyModifiers::NONE))
            .await?;
        app.handle_key(KeyEvent::new(KeyCode::Char('X'), KeyModifiers::NONE))
            .await?;
        app.handle_key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL))
            .await?;

        assert_eq!(
            app.workflows[0]
                .document
                .as_ref()
                .and_then(|value| value["name"].as_str()),
            Some("New workflowX")
        );
        assert!(app.dialog.is_none());
        Ok(())
    }

    #[tokio::test]
    async fn ctrl_enter_accepts_a_workflow_field_edit() -> Result<()> {
        let mut app = test_app();
        select_field(&mut app, &["name"])?;
        app.handle_key(KeyEvent::new(KeyCode::Char('e'), KeyModifiers::NONE))
            .await?;
        app.handle_key(KeyEvent::new(KeyCode::Char('X'), KeyModifiers::NONE))
            .await?;
        app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::CONTROL))
            .await?;

        assert_eq!(
            app.workflows[0]
                .document
                .as_ref()
                .and_then(|value| value["name"].as_str()),
            Some("New workflowX")
        );
        assert!(app.dialog.is_none());
        Ok(())
    }

    #[tokio::test]
    async fn invalid_field_edit_keeps_text_dialog_open() -> Result<()> {
        let mut app = test_app();
        select_field(&mut app, &["networkConnectionTimeout"])?;
        app.handle_key(KeyEvent::new(KeyCode::Char('e'), KeyModifiers::NONE))
            .await?;
        app.handle_key(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE))
            .await?;
        let Some(Dialog::Text { editor, .. }) = &app.dialog else {
            anyhow::bail!("Numeric edit dialog should remain open");
        };
        assert_eq!(editor.value(), "600");
        app.handle_key(KeyEvent::new(KeyCode::Char('-'), KeyModifiers::NONE))
            .await?;
        app.handle_key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL))
            .await?;

        let Some(Dialog::Text { editor, .. }) = &app.dialog else {
            anyhow::bail!("Failed edit should preserve the editor contents");
        };
        assert_eq!(editor.value(), "600-");
        assert!(app.status_is_error);
        Ok(())
    }

    #[tokio::test]
    async fn optional_description_can_be_edited_and_reset_to_null() -> Result<()> {
        let mut app = test_app();
        select_field(&mut app, &["description"])?;
        app.handle_key(KeyEvent::new(KeyCode::Char('e'), KeyModifiers::NONE))
            .await?;
        for character in "A workflow description".chars() {
            app.handle_key(KeyEvent::new(KeyCode::Char(character), KeyModifiers::NONE))
                .await?;
        }
        app.handle_key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL))
            .await?;
        assert_eq!(
            app.workflows[0]
                .document
                .as_ref()
                .and_then(|document| document["description"].as_str()),
            Some("A workflow description")
        );

        select_field(&mut app, &["description"])?;
        app.handle_key(KeyEvent::new(KeyCode::Char('d'), KeyModifiers::NONE))
            .await?;
        assert_eq!(
            app.workflows[0]
                .document
                .as_ref()
                .and_then(|document| document.get("description")),
            Some(&serde_json::Value::Null)
        );
        select_field(&mut app, &["name"])?;
        app.handle_key(KeyEvent::new(KeyCode::Char('d'), KeyModifiers::NONE))
            .await?;
        assert_eq!(
            app.workflows[0]
                .document
                .as_ref()
                .and_then(|document| document["name"].as_str()),
            Some("New workflow")
        );
        Ok(())
    }

    #[tokio::test]
    async fn deleting_a_workflow_item_can_be_undone() -> Result<()> {
        let mut app = test_app();
        app.workflows[0]
            .document
            .as_mut()
            .context("Draft document")?["steps"] =
            serde_json::json!([{"type":"wait","duration":25}]);
        select_field(&mut app, &["steps", "0"])?;
        app.handle_key(KeyEvent::new(KeyCode::Char('d'), KeyModifiers::NONE))
            .await?;
        app.handle_key(KeyEvent::new(KeyCode::Char('y'), KeyModifiers::NONE))
            .await?;
        assert_eq!(
            app.workflows[0]
                .document
                .as_ref()
                .and_then(|document| document["steps"].as_array())
                .map(Vec::len),
            Some(0)
        );

        app.handle_key(KeyEvent::new(KeyCode::Char('u'), KeyModifiers::NONE))
            .await?;
        assert_eq!(
            app.workflows[0]
                .document
                .as_ref()
                .and_then(|document| document["steps"][0]["duration"].as_u64()),
            Some(25)
        );
        Ok(())
    }

    #[tokio::test]
    async fn adding_a_page_action_offers_each_action_variant() -> Result<()> {
        let mut app = test_app();
        select_field(&mut app, &["steps"])?;
        app.handle_key(KeyEvent::new(KeyCode::Char('a'), KeyModifiers::NONE))
            .await?;
        app.handle_key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE))
            .await?;
        app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE))
            .await?;

        assert_eq!(
            app.workflows[0]
                .document
                .as_ref()
                .and_then(|document| document["steps"][0]["type"].as_str()),
            Some("page-action")
        );
        assert_eq!(
            app.workflows[0]
                .document
                .as_ref()
                .and_then(|document| document["steps"][0]["action"]["type"].as_str()),
            Some("input")
        );
        Ok(())
    }

    #[tokio::test]
    async fn editing_enum_field_uses_selection_and_preserves_current_choice() -> Result<()> {
        let mut app = test_app();
        app.workflows[0]
            .document
            .as_mut()
            .context("Draft document")?["steps"] =
            serde_json::json!([{"type":"agent","task":"work","promptMode":"no-thinking"}]);
        select_field(&mut app, &["steps", "0", "promptMode"])?;
        app.handle_key(KeyEvent::new(KeyCode::Char('e'), KeyModifiers::NONE))
            .await?;

        let Some(Dialog::ChooseTemplate { selected, .. }) = &app.dialog else {
            anyhow::bail!("Enum fields should open a selection dialog");
        };
        assert_eq!(*selected, 1);
        app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE))
            .await?;
        assert_eq!(
            app.workflows[0]
                .document
                .as_ref()
                .and_then(|document| document["steps"][0]["promptMode"].as_str()),
            Some("no-thinking")
        );
        Ok(())
    }

    #[tokio::test]
    async fn deleting_workflow_from_files_view_refreshes_workflow_list() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let workflow_path = directory.path().join("delete-me.json");
        tokio::fs::write(&workflow_path, r#"{"name":"Delete me","steps":[]}"#).await?;
        let mut config = config::Config::default();
        config.workflows_directory = directory.path().to_path_buf();
        let mut app = App::new(config).await?;

        app.screen = Screen::Files;
        app.dialog = Some(Dialog::Confirm {
            message: "Delete workflow file?".to_string(),
            action: ConfirmAction::DeleteFile(0),
        });
        app.handle_key(KeyEvent::new(KeyCode::Char('y'), KeyModifiers::NONE))
            .await?;

        assert!(app.workflows.is_empty());
        assert!(!workflow_path.exists());
        Ok(())
    }

    #[tokio::test]
    async fn starting_selected_workflow_reaches_monitor_without_state_error() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let workflow_path = directory.path().join("wait.json");
        let mut config = config::Config::default();
        config.workflows_directory = directory.path().to_path_buf();
        let mut app = App::new(config).await?;
        let mut entry = data::WorkflowEntry::draft();
        entry.path = Some(workflow_path);
        entry.document.as_mut().context("Draft document")?["steps"] =
            serde_json::json!([{"type":"wait","duration":0}]);
        app.workflows.push(entry);
        app.workflow_selected = 0;
        app.start_run().await?;

        for _ in 0..100 {
            app.process_run_events();
            if app.run.as_ref().is_some_and(|run| run.state != "Running") {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }

        let run = app.run.as_ref().context("Run monitor should exist")?;
        assert_eq!(run.name, "New workflow");
        assert_eq!(run.state, "Succeeded");
        assert!(
            !run.error
                .as_deref()
                .is_some_and(|error| error.contains("already running"))
        );
        Ok(())
    }
}
