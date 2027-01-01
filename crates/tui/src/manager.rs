#[path = "manager/config.rs"]
mod config_editor;
pub(crate) mod dialog;
mod edit;
pub(crate) mod editor;
mod keys;
pub(crate) mod progress;
mod run;
mod workflows;

use crate::{common, data, tree::TreeRow, ui};
use anyhow::{Context, Result};
use crossterm::event::{self, Event, KeyEventKind};
use progress::ProgressNode;
use ratatui::DefaultTerminal;
use ratatui::widgets::ListState;
use serde_json::Value;
use std::{
    collections::HashSet,
    path::PathBuf,
    sync::{Arc, atomic::AtomicBool},
    time::Duration,
};
use tokio::sync::mpsc::UnboundedReceiver;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Screen {
    Workflows,
    Files,
    Monitor,
    Config,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum MonitorFocus {
    Progress,
    Details,
    Context,
}

#[derive(Debug)]
pub(super) struct RunState {
    pub(super) name: String,
    pub(super) current_step: String,
    pub(super) state: String,
    pub(super) context: Value,
    pub(super) progress: Vec<ProgressNode>,
    pub(super) selected_progress: Option<Vec<workflow::ProgressPathSegment>>,
    pub(super) error: Option<String>,
}

pub(super) struct App {
    pub(super) config: config::Config,
    pub(super) config_path: PathBuf,
    pub(super) config_document: Value,
    pub(super) config_baseline: Value,
    pub(super) config_error: Option<String>,
    pub(super) config_exists: bool,
    pub(super) config_selected: usize,
    pub(super) config_scroll: usize,
    pub(super) config_visible_lines: usize,
    pub(super) config_collapsed_paths: HashSet<Vec<String>>,
    pub(super) config_undo: Vec<Value>,
    pub(super) screen: Screen,
    pub(super) workflows: Vec<data::WorkflowEntry>,
    pub(super) workflow_selected: usize,
    pub(super) workflow_scroll: usize,
    pub(super) workflow_editing: bool,
    pub(super) tree_selected: usize,
    pub(super) tree_scroll: usize,
    pub(super) collapsed_tree_paths: HashSet<Vec<String>>,
    tree_visible_lines: usize,
    pub(super) workflow_undo: Vec<Value>,
    pub(super) files: Vec<PathBuf>,
    pub(super) file_selected: usize,
    pub(super) file_scroll: usize,
    pub(super) file_preview: Option<String>,
    pub(super) open_file: Option<editor::OpenFile>,
    pub(super) dialog: Option<dialog::Dialog>,
    pub(super) status: String,
    pub(super) status_is_error: bool,
    pub(super) run: Option<RunState>,
    pub(super) detail_scroll: u16,
    pub(super) context_scroll: u16,
    pub(super) monitor_focus: MonitorFocus,
    pub(super) progress_list_state: ListState,
    run_receiver: Option<UnboundedReceiver<run::RunEvent>>,
    run_stop: Option<Arc<AtomicBool>>,
}

impl App {
    async fn with_config_path(
        mut config: config::Config,
        config_path: PathBuf,
        config_load_error: Option<String>,
    ) -> Result<Self> {
        config.workflows_directory = common::normalize_path(&config.workflows_directory);
        let config_document = crate::config_data::load(&config_path, config_load_error).await?;
        let workflows_result = data::load_workflows(&config.workflows_directory).await;
        let files_result = data::load_external_files(&config.workflows_directory).await;
        let runtime_error = workflows_result
            .as_ref()
            .err()
            .or_else(|| files_result.as_ref().err())
            .map(|error| format!("{error:#}"));
        let workflows = workflows_result.unwrap_or_default();
        let files = files_result.unwrap_or_default();
        let status_is_error = config_document.error.is_some() || runtime_error.is_some();
        let status = config_document
            .error
            .clone()
            .or(runtime_error)
            .unwrap_or_else(|| "Welcome. Use the key hints below to navigate.".to_string());
        let file_selected = crate::tree::external_file_rows(&files, &config.workflows_directory)
            .iter()
            .find_map(|row| row.file_index)
            .unwrap_or(0);
        Ok(Self {
            config,
            config_path,
            config_document: config_document.document,
            config_baseline: config_document.baseline,
            config_error: config_document.error,
            config_exists: config_document.exists,
            config_selected: 0,
            config_scroll: 0,
            config_visible_lines: 1,
            config_collapsed_paths: HashSet::new(),
            config_undo: Vec::new(),
            screen: Screen::Workflows,
            workflows,
            workflow_selected: 0,
            workflow_scroll: 0,
            workflow_editing: false,
            tree_selected: 0,
            tree_scroll: 0,
            collapsed_tree_paths: HashSet::new(),
            tree_visible_lines: 1,
            workflow_undo: Vec::new(),
            files,
            file_selected,
            file_scroll: 0,
            file_preview: None,
            open_file: None,
            dialog: None,
            status,
            status_is_error,
            run: None,
            detail_scroll: 0,
            context_scroll: 0,
            monitor_focus: MonitorFocus::Progress,
            progress_list_state: ListState::default(),
            run_receiver: None,
            run_stop: None,
        })
    }

    pub(super) fn tree_rows(&self) -> Vec<TreeRow> {
        self.workflows
            .get(self.workflow_selected)
            .and_then(|entry| entry.document.as_ref())
            .map_or_else(Vec::new, |document| {
                crate::tree::flatten_collapsed(document, &self.collapsed_tree_paths)
            })
    }

    pub(super) fn external_file_rows(&self) -> Vec<crate::tree::ExternalFileRow> {
        crate::tree::external_file_rows(&self.files, &self.config.workflows_directory)
    }

    pub(super) fn can_toggle_selected_collapse(&self) -> bool {
        let rows = self.tree_rows();
        let Some(row) = rows.get(self.tree_selected) else {
            return false;
        };
        row.is_container
            && self
                .workflows
                .get(self.workflow_selected)
                .and_then(|entry| entry.document.as_ref())
                .and_then(|document| crate::tree::get_at_path(document, &row.path))
                .is_some_and(|value| {
                    value.as_object().is_some_and(|object| !object.is_empty())
                        || value.as_array().is_some_and(|array| !array.is_empty())
                })
    }

    pub(super) fn selected_collapse_action(&self) -> &'static str {
        if self
            .tree_rows()
            .get(self.tree_selected)
            .is_some_and(|row| row.is_collapsed)
        {
            "expand"
        } else {
            "collapse"
        }
    }

    pub(super) fn can_reset_workflow(&self) -> bool {
        self.workflows
            .get(self.workflow_selected)
            .is_some_and(|entry| entry.path.is_some() && entry.dirty)
    }

    pub(super) fn toggle_selected_collapse(&mut self) {
        let Some(row) = self.tree_rows().get(self.tree_selected).cloned() else {
            self.set_status("No workflow field selected.");
            return;
        };
        if !self.can_toggle_selected_collapse() {
            self.set_status("Select a non-empty array or nested object to collapse.");
            return;
        }
        let collapsed = if self.collapsed_tree_paths.remove(&row.path) {
            false
        } else {
            self.collapsed_tree_paths.insert(row.path);
            true
        };
        self.select_tree_row(self.tree_selected);
        self.set_status(if collapsed {
            "Workflow section collapsed."
        } else {
            "Workflow section expanded."
        });
    }

    pub(super) fn select_tree_row(&mut self, selected: usize) {
        self.tree_selected = selected.min(self.tree_rows().len().saturating_sub(1));
        self.keep_tree_selection_visible();
    }

    fn keep_tree_selection_visible(&mut self) {
        let visible_lines = self.tree_visible_lines.max(1);
        if self.tree_selected < self.tree_scroll {
            self.tree_scroll = self.tree_selected;
        } else if self.tree_selected >= self.tree_scroll.saturating_add(visible_lines) {
            self.tree_scroll = self.tree_selected + 1 - visible_lines;
        }
    }

    pub(super) fn set_status(&mut self, message: impl Into<String>) {
        self.status = message.into();
        self.status_is_error = false;
    }

    pub(super) fn set_error(&mut self, message: impl Into<String>) {
        self.status = message.into();
        self.status_is_error = true;
    }

    pub(super) async fn reload_files(&mut self) -> Result<()> {
        let selected_path = self.files.get(self.file_selected).cloned();
        self.files = data::load_external_files(&self.config.workflows_directory).await?;
        self.file_selected = selected_path
            .and_then(|path| self.files.iter().position(|file| file == &path))
            .or_else(|| {
                self.external_file_rows()
                    .iter()
                    .find_map(|row| row.file_index)
            })
            .unwrap_or(0);
        let selected_row = self
            .external_file_rows()
            .iter()
            .position(|row| row.file_index == Some(self.file_selected))
            .unwrap_or(0);
        self.file_scroll = selected_row.saturating_sub(8);
        self.refresh_file_preview().await?;
        Ok(())
    }

    pub(super) async fn refresh_file_preview(&mut self) -> Result<()> {
        let Some(path) = self.files.get(self.file_selected) else {
            self.file_preview = None;
            return Ok(());
        };
        self.file_preview = None;
        let content = tokio::fs::read_to_string(path)
            .await
            .with_context(|| format!("Cannot read {}", path.display()))?;
        self.file_preview = Some(content);
        Ok(())
    }

    pub(super) fn is_selected_workflow_invalid(&self) -> bool {
        self.workflows
            .get(self.workflow_selected)
            .is_some_and(|entry| entry.error.is_some())
    }
}

pub async fn render_tui(config_result: Result<config::Config>, config_path: PathBuf) -> Result<()> {
    let (config, config_load_error) = match config_result {
        Ok(config) => (config, None),
        Err(error) => (config::Config::default(), Some(format!("{error:#}"))),
    };
    if let Some(colors) = &config.tui_colors
        && let Err(error) = ui::init_palette(colors)
    {
        log::info!("Failed to initialize colors palette: {error}");
    }

    let app = App::with_config_path(config, config_path, config_load_error).await?;
    let mut terminal = ratatui::init();
    let result = run(&mut terminal, app).await;
    ratatui::restore();
    result
}

async fn run(terminal: &mut DefaultTerminal, mut app: App) -> Result<()> {
    loop {
        let terminal_size = terminal.size()?;
        app.tree_visible_lines = usize::from(terminal_size.height.saturating_sub(14).max(1));
        app.keep_tree_selection_visible();
        app.config_visible_lines = usize::from(terminal_size.height.saturating_sub(14).max(1));
        app.keep_config_selection_visible();
        app.process_run_events();
        terminal.draw(|frame| crate::ui::draw(frame, &mut app))?;
        if event::poll(Duration::from_millis(50))?
            && let Event::Key(key) = event::read()?
            && key.kind == KeyEventKind::Press
        {
            //TODO: add support for mouse events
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
    use crate::common::normalize_path;
    use crate::manager::dialog::{
        ConfirmAction, Dialog, TemplateCommit, TextCommit, TextInputKind,
    };
    use crate::manager::editor::{OpenFile, TextArea};
    use anyhow::Context;
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    use workflow::WorkflowUpdate;

    pub(super) fn test_app() -> App {
        let config_document = serde_json::json!({
            "workflowsDirectory": "./workflows",
            "tuiColors": {
                "background": null,
                "foreground": null,
                "border": null,
                "mutedForeground": null,
                "accent": null,
                "disabled": null,
                "errorForeground": null,
                "warningForeground": null,
                "successForeground": null
            },
            "browser": {
                "headless": false,
                "executablePath": null,
                "userDataDir": null,
                "downloadsDir": null,
                "cdpUrl": null,
                "proxy": null
            },
            "agent": {
                "model": "",
                "apiKey": "",
                "baseUrl": ""
            }
        });
        App {
            config: config::Config::default(),
            config_path: PathBuf::from("config.jsonc"),
            config_document: config_document.clone(),
            config_baseline: config_document,
            config_error: None,
            config_exists: true,
            config_selected: 0,
            config_scroll: 0,
            config_visible_lines: 10,
            config_collapsed_paths: HashSet::new(),
            config_undo: Vec::new(),
            screen: Screen::Workflows,
            workflows: vec![data::WorkflowEntry::draft()],
            workflow_selected: 0,
            workflow_scroll: 0,
            workflow_editing: true,
            tree_selected: 0,
            tree_scroll: 0,
            collapsed_tree_paths: HashSet::new(),
            tree_visible_lines: 10,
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
            detail_scroll: 0,
            context_scroll: 0,
            monitor_focus: MonitorFocus::Progress,
            progress_list_state: ListState::default(),
            run_receiver: None,
            run_stop: None,
        }
    }

    async fn test_app_with_config(
        config: config::Config,
        config_path: Option<PathBuf>,
    ) -> Result<App> {
        let config_path = config_path.unwrap_or_else(|| PathBuf::from("config.jsonc"));
        App::with_config_path(config, config_path, None).await
    }

    fn select_field(app: &mut App, path: &[&str]) -> Result<()> {
        app.tree_selected = app
            .tree_rows()
            .iter()
            .position(|row| row.path.iter().map(String::as_str).eq(path.iter().copied()))
            .context("Test workflow field was not found")?;
        Ok(())
    }

    fn select_config_field(app: &mut App, path: &[&str]) -> Result<()> {
        app.config_selected = app
            .config_rows()
            .iter()
            .position(|row| row.path.iter().map(String::as_str).eq(path.iter().copied()))
            .context("Test config field was not found")?;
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

    #[test]
    fn undoing_back_to_saved_workflow_clears_modified_state() -> Result<()> {
        let mut app = test_app();
        let entry = &mut app.workflows[0];
        entry.path = Some(PathBuf::from("saved.json"));
        entry.baseline = entry.document.clone();
        entry.dirty = false;
        let name_path = vec!["name".to_string()];

        app.set_workflow_field(&name_path, serde_json::json!("First edit"), "edited")?;
        app.set_workflow_field(&name_path, serde_json::json!("Second edit"), "edited")?;
        assert!(app.workflows[0].dirty);

        app.undo_workflow_edit();
        assert!(app.workflows[0].dirty);
        app.undo_workflow_edit();
        assert!(!app.workflows[0].dirty);

        Ok(())
    }

    #[test]
    fn undoing_a_new_draft_to_its_template_clears_modified_state() -> Result<()> {
        let mut app = test_app();
        let name_path = vec!["name".to_string()];

        assert!(!app.workflows[0].dirty);
        app.set_workflow_field(&name_path, serde_json::json!("Draft edit"), "edited")?;
        assert!(app.workflows[0].dirty);

        app.undo_workflow_edit();

        assert!(!app.workflows[0].dirty);
        assert_eq!(app.workflows[0].name(), "New workflow");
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
    async fn editing_headers_opens_a_json_text_dialog() -> Result<()> {
        let mut app = test_app();
        app.workflows[0]
            .document
            .as_mut()
            .context("Draft document")?["steps"] = serde_json::json!([{"type":"system-action","action":{"type":"rest-request","url":"","method":"GET","headers":{"Content-Type":"application/json"},"body":"","contextName":""}}]);
        select_field(&mut app, &["steps", "0", "action", "headers"])?;
        app.handle_key(KeyEvent::new(KeyCode::Char('e'), KeyModifiers::NONE))
            .await?;

        let Some(Dialog::Text { editor, commit, .. }) = &app.dialog else {
            anyhow::bail!("Headers should open a text dialog");
        };
        assert!(editor.value().contains("Content-Type"));
        let TextCommit::EditNode(target) = commit else {
            anyhow::bail!("Headers should commit as an edit node");
        };
        assert_eq!(
            target,
            &vec![
                "steps".to_string(),
                "0".to_string(),
                "action".to_string(),
                "headers".to_string()
            ]
        );
        Ok(())
    }

    #[tokio::test]
    async fn committing_headers_json_updates_the_field() -> Result<()> {
        let mut app = test_app();
        app.workflows[0]
            .document
            .as_mut()
            .context("Draft document")?["steps"] = serde_json::json!([{"type":"system-action","action":{"type":"rest-request","url":"","method":"GET","headers":{},"body":"","contextName":""}}]);
        let headers_path = vec![
            "steps".to_string(),
            "0".to_string(),
            "action".to_string(),
            "headers".to_string(),
        ];
        app.commit_text(
            TextCommit::EditNode(headers_path.clone()),
            r#"{"Content-Type":"application/json","Authorization":"Bearer abc"}"#.to_string(),
        )
        .await?;

        assert_eq!(
            app.workflows[0]
                .document
                .as_ref()
                .and_then(|document| document["steps"][0]["action"]["headers"].as_object())
                .and_then(|object| object.get("Content-Type"))
                .and_then(serde_json::Value::as_str),
            Some("application/json")
        );
        Ok(())
    }

    #[tokio::test]
    async fn clearing_headers_json_resets_the_field_to_an_empty_object() -> Result<()> {
        let mut app = test_app();
        app.workflows[0]
            .document
            .as_mut()
            .context("Draft document")?["steps"] = serde_json::json!([{"type":"system-action","action":{"type":"rest-request","url":"","method":"GET","headers":{"Old":"value"},"body":"","contextName":""}}]);
        let headers_path = vec![
            "steps".to_string(),
            "0".to_string(),
            "action".to_string(),
            "headers".to_string(),
        ];
        app.commit_text(TextCommit::EditNode(headers_path.clone()), "  ".to_string())
            .await?;

        assert_eq!(
            app.workflows[0]
                .document
                .as_ref()
                .and_then(|document| document["steps"][0]["action"]["headers"].as_object())
                .map(serde_json::Map::len),
            Some(0)
        );
        Ok(())
    }

    #[tokio::test]
    async fn committing_invalid_headers_json_is_rejected() -> Result<()> {
        let mut app = test_app();
        app.workflows[0]
            .document
            .as_mut()
            .context("Draft document")?["steps"] = serde_json::json!([{"type":"system-action","action":{"type":"rest-request","url":"","method":"GET","headers":{"Existing":"value"},"body":"","contextName":""}}]);
        let headers_path = vec![
            "steps".to_string(),
            "0".to_string(),
            "action".to_string(),
            "headers".to_string(),
        ];
        let error = app
            .commit_text(
                TextCommit::EditNode(headers_path.clone()),
                "not json".to_string(),
            )
            .await
            .err()
            .context("Invalid JSON should be rejected")?;
        assert!(error.to_string().contains("valid JSON"));
        assert_eq!(
            app.workflows[0]
                .document
                .as_ref()
                .and_then(|document| document["steps"][0]["action"]["headers"].as_object())
                .map(serde_json::Map::len),
            Some(1)
        );
        Ok(())
    }

    #[tokio::test]
    async fn committing_headers_with_non_string_values_is_rejected() -> Result<()> {
        let mut app = test_app();
        app.workflows[0]
            .document
            .as_mut()
            .context("Draft document")?["steps"] = serde_json::json!([{"type":"system-action","action":{"type":"rest-request","url":"","method":"GET","headers":{},"body":"","contextName":""}}]);
        let headers_path = vec![
            "steps".to_string(),
            "0".to_string(),
            "action".to_string(),
            "headers".to_string(),
        ];
        let error = app
            .commit_text(
                TextCommit::EditNode(headers_path.clone()),
                r#"{"Content-Length":5}"#.to_string(),
            )
            .await
            .err()
            .context("Non-string header value should be rejected")?;
        assert!(error.to_string().contains("strings"));
        Ok(())
    }

    #[tokio::test]
    async fn editing_method_opens_a_select_dialog_preselecting_the_value() -> Result<()> {
        let mut app = test_app();
        app.workflows[0]
            .document
            .as_mut()
            .context("Draft document")?["steps"] = serde_json::json!([{"type":"system-action","action":{"type":"rest-request","url":"","method":"POST","headers":{},"body":"","contextName":""}}]);
        select_field(&mut app, &["steps", "0", "action", "method"])?;
        app.handle_key(KeyEvent::new(KeyCode::Char('e'), KeyModifiers::NONE))
            .await?;

        let Some(Dialog::ChooseTemplate {
            templates,
            selected,
            commit,
            ..
        }) = &app.dialog
        else {
            anyhow::bail!("Method should open a select dialog");
        };
        assert_eq!(templates.len(), 5);
        assert_eq!(
            *selected, 2,
            "POST should preselect its choice case-insensitively"
        );
        let TemplateCommit::SetField(target) = commit else {
            anyhow::bail!("Method should commit as SetField");
        };
        assert_eq!(
            target,
            &vec![
                "steps".to_string(),
                "0".to_string(),
                "action".to_string(),
                "method".to_string()
            ]
        );
        Ok(())
    }

    #[tokio::test]
    async fn committing_method_choice_writes_the_selected_value() -> Result<()> {
        let mut app = test_app();
        app.workflows[0]
            .document
            .as_mut()
            .context("Draft document")?["steps"] = serde_json::json!([{"type":"system-action","action":{"type":"rest-request","url":"","method":"GET","headers":{},"body":"","contextName":""}}]);
        let method_path = vec![
            "steps".to_string(),
            "0".to_string(),
            "action".to_string(),
            "method".to_string(),
        ];
        app.commit_template(
            TemplateCommit::SetField(method_path.clone()),
            serde_json::json!("put"),
        )?;
        assert_eq!(
            app.workflows[0]
                .document
                .as_ref()
                .and_then(|document| document["steps"][0]["action"]["method"].as_str()),
            Some("put")
        );
        Ok(())
    }

    #[tokio::test]
    async fn adding_a_key_value_pair_to_headers() -> Result<()> {
        let mut app = test_app();
        app.workflows[0]
            .document
            .as_mut()
            .context("Draft document")?["steps"] = serde_json::json!([{"type":"system-action","action":{"type":"rest-request","url":"","method":"GET","headers":{},"body":"","contextName":""}}]);
        select_field(&mut app, &["steps", "0", "action", "headers"])?;
        app.handle_key(KeyEvent::new(KeyCode::Char('a'), KeyModifiers::NONE))
            .await?;

        let Some(Dialog::Text { commit, .. }) = &app.dialog else {
            anyhow::bail!("Add action should open a text dialog");
        };
        let headers_path = match commit {
            TextCommit::AddKeyValue(path) => path.clone(),
            _ => anyhow::bail!("Add action should commit as AddKeyValue"),
        };
        app.commit_text(
            TextCommit::AddKeyValue(headers_path.clone()),
            "Content-Type=application/json".to_string(),
        )
        .await?;
        assert_eq!(
            app.workflows[0]
                .document
                .as_ref()
                .and_then(|document| document["steps"][0]["action"]["headers"].as_object())
                .and_then(|object| object.get("Content-Type"))
                .and_then(serde_json::Value::as_str),
            Some("application/json")
        );
        Ok(())
    }

    #[tokio::test]
    async fn adding_a_malformed_key_value_pair_is_rejected() -> Result<()> {
        let mut app = test_app();
        app.workflows[0]
            .document
            .as_mut()
            .context("Draft document")?["steps"] = serde_json::json!([{"type":"system-action","action":{"type":"rest-request","url":"","method":"GET","headers":{"Existing":"value"},"body":"","contextName":""}}]);
        let headers_path = vec![
            "steps".to_string(),
            "0".to_string(),
            "action".to_string(),
            "headers".to_string(),
        ];
        let error = app
            .commit_text(
                TextCommit::AddKeyValue(headers_path.clone()),
                "missing-separator".to_string(),
            )
            .await
            .err()
            .context("A key-value pair without '=' should be rejected")?;
        assert!(error.to_string().contains("separated by '='"));
        assert_eq!(
            app.workflows[0]
                .document
                .as_ref()
                .and_then(|document| document["steps"][0]["action"]["headers"].as_object())
                .map(serde_json::Map::len),
            Some(1)
        );
        Ok(())
    }

    #[tokio::test]
    async fn deleting_workflow_from_files_view_refreshes_workflow_list() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let workflow_path = directory.path().join("delete-me.json");
        tokio::fs::write(&workflow_path, r#"{"name":"Delete me","steps":[]}"#).await?;
        let config = config::Config {
            workflows_directory: directory.path().to_path_buf(),
            ..Default::default()
        };
        let mut app = test_app_with_config(config, None).await?;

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
    async fn files_view_previews_the_selected_file_and_updates_on_navigation() -> Result<()> {
        let directory = tempfile::tempdir()?;
        tokio::fs::write(directory.path().join("a.js"), "first file contents").await?;
        tokio::fs::write(directory.path().join("b.js"), "second file contents").await?;
        let config = config::Config {
            workflows_directory: directory.path().to_path_buf(),
            ..Default::default()
        };
        let mut app = test_app_with_config(config, None).await?;

        app.handle_key(KeyEvent::new(KeyCode::Char('f'), KeyModifiers::NONE))
            .await?;
        assert_eq!(app.file_selected, 0);
        assert_eq!(app.file_preview.as_deref(), Some("first file contents"));

        app.handle_key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE))
            .await?;
        assert_eq!(app.file_selected, 1);
        assert_eq!(app.file_preview.as_deref(), Some("second file contents"));
        Ok(())
    }

    #[tokio::test]
    async fn file_navigation_follows_visual_tree_order() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let nested = directory.path().join("nested");
        tokio::fs::create_dir(&nested).await?;
        tokio::fs::write(nested.join("a.js"), "nested file").await?;
        tokio::fs::write(directory.path().join("z.js"), "root file").await?;
        let config = config::Config {
            workflows_directory: directory.path().to_path_buf(),
            ..Default::default()
        };
        let mut app = test_app_with_config(config, None).await?;

        app.handle_key(KeyEvent::new(KeyCode::Char('f'), KeyModifiers::NONE))
            .await?;
        assert_eq!(app.file_selected, 1);
        assert_eq!(app.file_preview.as_deref(), Some("root file"));

        app.handle_key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE))
            .await?;
        assert_eq!(app.file_selected, 0);
        assert_eq!(app.file_preview.as_deref(), Some("nested file"));

        app.handle_key(KeyEvent::new(KeyCode::Up, KeyModifiers::NONE))
            .await?;
        assert_eq!(app.file_selected, 1);
        assert_eq!(app.file_preview.as_deref(), Some("root file"));
        Ok(())
    }

    #[tokio::test]
    async fn saving_workflow_json_in_files_view_refreshes_workflow_document() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let workflow_path = directory.path().join("edit-me.json");
        tokio::fs::write(&workflow_path, r#"{"name":"Before","steps":[]}"#).await?;
        let config = config::Config {
            workflows_directory: directory.path().to_path_buf(),
            ..Default::default()
        };
        let mut app = test_app_with_config(config, None).await?;
        app.workflows[0]
            .document
            .as_mut()
            .context("Workflow document")?["name"] = serde_json::json!("Unsaved in workflow view");
        app.workflows[0].dirty = true;
        app.file_selected = app
            .files
            .iter()
            .position(|path| path == &workflow_path)
            .context("Workflow JSON should be listed in Files")?;
        app.open_selected_file().await?;
        app.open_file = Some(OpenFile {
            path: workflow_path,
            editor: TextArea::new(r#"{"name":"After","steps":[]}"#),
            dirty: true,
            highlighted: None,
            highlighted_revision: 0,
        });

        app.save_open_file().await?;

        assert_eq!(app.workflows[0].name(), "After");
        assert!(!app.workflows[0].dirty);
        Ok(())
    }

    #[tokio::test]
    async fn reloading_workflows_preserves_dirty_in_memory_edits() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let workflow_path = directory.path().join("workflow.json");
        tokio::fs::write(&workflow_path, r#"{"name":"From disk","steps":[]}"#).await?;
        let config = config::Config {
            workflows_directory: directory.path().to_path_buf(),
            ..Default::default()
        };
        let mut app = test_app_with_config(config, None).await?;
        app.workflows[0]
            .document
            .as_mut()
            .context("Workflow document")?["name"] = serde_json::json!("Unsaved edit");
        app.workflows[0].dirty = true;
        tokio::fs::write(&workflow_path, r#"{"name":"External edit","steps":[]}"#).await?;

        app.reload_workflows().await?;

        assert_eq!(app.workflows[0].name(), "Unsaved edit");
        assert!(app.workflows[0].dirty);
        Ok(())
    }

    #[tokio::test]
    async fn reloading_keeps_the_selected_unsaved_draft_selected() -> Result<()> {
        let directory = tempfile::tempdir()?;
        tokio::fs::write(
            directory.path().join("existing.json"),
            r#"{"name":"Existing","steps":[]}"#,
        )
        .await?;
        let config = config::Config {
            workflows_directory: directory.path().to_path_buf(),
            ..Default::default()
        };
        let mut app = test_app_with_config(config, None).await?;
        let mut draft = data::WorkflowEntry::draft();
        draft.document.as_mut().context("Draft document")?["name"] =
            serde_json::json!("Selected draft");
        app.workflows.push(draft);
        app.workflow_selected = 1;

        app.reload_workflows().await?;

        assert_eq!(
            app.workflows[app.workflow_selected].name(),
            "Selected draft"
        );
        assert!(app.workflows[app.workflow_selected].path.is_none());
        Ok(())
    }

    #[tokio::test]
    async fn alt_arrows_reorder_array_items_and_keep_selection_with_item() -> Result<()> {
        let mut app = test_app();
        app.workflows[0]
            .document
            .as_mut()
            .context("Draft document")?["steps"] = serde_json::json!([
            {"type":"wait","duration":25},
            {"type":"abort","message":"stop"}
        ]);
        select_field(&mut app, &["steps", "0"])?;

        app.handle_key(KeyEvent::new(KeyCode::Down, KeyModifiers::ALT))
            .await?;

        assert_eq!(
            app.workflows[0]
                .document
                .as_ref()
                .and_then(|document| document["steps"][0]["type"].as_str()),
            Some("abort")
        );
        assert_eq!(
            app.tree_rows()[app.tree_selected]
                .path
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>(),
            vec!["steps", "1"]
        );
        Ok(())
    }

    #[tokio::test]
    async fn workflow_arrays_and_individual_items_can_be_collapsed() -> Result<()> {
        let mut app = test_app();
        app.workflows[0]
            .document
            .as_mut()
            .context("Draft document")?["steps"] = serde_json::json!([
            {"type":"condition","condition":{"type":"truthy","value":"ready"},"then":[],"else":[]}
        ]);
        select_field(&mut app, &["steps"])?;
        app.handle_key(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::NONE))
            .await?;
        assert!(
            app.tree_rows()
                .iter()
                .any(|row| { row.path == ["steps"] && row.is_collapsed })
        );
        assert!(!app.tree_rows().iter().any(|row| row.path == ["steps", "0"]));

        app.handle_key(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::NONE))
            .await?;
        select_field(&mut app, &["steps", "0"])?;
        app.handle_key(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::NONE))
            .await?;
        assert!(
            app.tree_rows()
                .iter()
                .any(|row| { row.path == ["steps", "0"] && row.is_collapsed })
        );
        assert!(
            !app.tree_rows()
                .iter()
                .any(|row| row.path == ["steps", "0", "condition"])
        );
        Ok(())
    }

    #[tokio::test]
    async fn reset_discards_edits_only_for_existing_workflows() -> Result<()> {
        let mut app = test_app();
        assert!(!app.can_reset_workflow());
        let entry = &mut app.workflows[0];
        entry.path = Some(PathBuf::from("saved.json"));
        entry.baseline = entry.document.clone();
        let name_path = vec!["name".to_string()];
        app.set_workflow_field(&name_path, serde_json::json!("Unsaved name"), "edited")?;
        assert!(app.can_reset_workflow());

        app.handle_key(KeyEvent::new(KeyCode::Char('R'), KeyModifiers::SHIFT))
            .await?;
        assert!(matches!(
            app.dialog,
            Some(Dialog::Confirm {
                action: ConfirmAction::ResetWorkflow(0),
                ..
            })
        ));
        app.handle_key(KeyEvent::new(KeyCode::Char('y'), KeyModifiers::NONE))
            .await?;

        assert_eq!(app.workflows[0].name(), "New workflow");
        assert!(!app.workflows[0].dirty);
        assert!(!app.can_reset_workflow());
        assert_eq!(app.workflow_undo, Vec::<Value>::new());
        assert!(app.dialog.is_none());

        let mut draft = test_app();
        assert!(draft.workflows[0].path.is_none());
        assert!(draft.reset_workflow(0).is_err());
        Ok(())
    }

    #[test]
    fn workflow_field_scroll_waits_for_selection_to_leave_the_viewport() {
        let mut app = test_app();
        app.tree_visible_lines = 4;
        app.select_tree_row(4);
        assert_eq!(app.tree_scroll, 1);

        app.select_tree_row(3);
        assert_eq!(app.tree_scroll, 1);
        app.select_tree_row(0);
        assert_eq!(app.tree_scroll, 0);
    }

    #[test]
    fn progress_history_scroll_waits_until_selection_leaves_the_viewport() -> Result<()> {
        let mut app = test_app();
        app.screen = Screen::Monitor;
        app.run = Some(RunState {
            name: "test".to_string(),
            current_step: String::new(),
            state: "Running".to_string(),
            context: Value::Null,
            progress: Vec::new(),
            selected_progress: None,
            error: None,
        });
        for index in 0..24 {
            progress::apply_update(
                app.run.as_mut().context("Run state was not initialized")?,
                &WorkflowUpdate {
                    progress: workflow::StepProgress::StepStarted { index },
                    path: vec![workflow::ProgressPathSegment::Step { index }],
                    step: workflow::workflow_data::step::WorkflowStepType::Wait(
                        workflow::workflow_data::step::WaitStep { duration: 1 },
                    ),
                    context: Value::Null,
                },
            );
        }

        let backend = ratatui::backend::TestBackend::new(100, 30);
        let mut terminal = ratatui::Terminal::new(backend)?;
        terminal.draw(|frame| crate::ui::draw(frame, &mut app))?;
        let offset_at_bottom = app.progress_list_state.offset();
        assert!(offset_at_bottom > 0);

        let mut selected = 23;
        while selected > offset_at_bottom {
            app.move_progress_selection(-1);
            selected -= 1;
            terminal.draw(|frame| crate::ui::draw(frame, &mut app))?;
            assert_eq!(app.progress_list_state.offset(), offset_at_bottom);
        }

        app.move_progress_selection(-1);
        terminal.draw(|frame| crate::ui::draw(frame, &mut app))?;
        assert!(app.progress_list_state.offset() < offset_at_bottom);

        Ok(())
    }

    #[test]
    fn relative_workflow_directory_drops_repeated_current_directory_components() {
        assert_eq!(
            normalize_path(std::path::Path::new("././workflows")),
            PathBuf::from("workflows")
        );
        assert_eq!(
            normalize_path(std::path::Path::new("./")),
            PathBuf::from(".")
        );
    }

    #[tokio::test]
    async fn starting_selected_workflow_reaches_monitor_without_state_error() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let workflow_path = directory.path().join("wait.json");
        let config = config::Config {
            workflows_directory: directory.path().to_path_buf(),
            ..Default::default()
        };
        let mut app = test_app_with_config(config, None).await?;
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

    #[tokio::test]
    async fn config_screen_edits_and_saves_documented_visual_fields() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let config_path = directory.path().join("config.jsonc");
        let workflows_directory = directory.path().join("workflows");
        let mut app = test_app();
        app.config_path.clone_from(&config_path);
        app.config
            .workflows_directory
            .clone_from(&workflows_directory);
        app.config_document["workflowsDirectory"] =
            serde_json::json!(workflows_directory.to_string_lossy());
        app.config_baseline.clone_from(&app.config_document);
        app.config_exists = false;
        app.workflow_editing = false;

        app.handle_key(KeyEvent::new(KeyCode::Char('g'), KeyModifiers::NONE))
            .await?;
        assert_eq!(app.screen, Screen::Config);
        select_config_field(&mut app, &["agent", "model"])?;
        app.handle_key(KeyEvent::new(KeyCode::Char('e'), KeyModifiers::NONE))
            .await?;
        for character in "model-name".chars() {
            app.handle_key(KeyEvent::new(KeyCode::Char(character), KeyModifiers::NONE))
                .await?;
        }
        app.handle_key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL))
            .await?;
        assert_eq!(app.config_document["agent"]["model"], "model-name");
        assert!(app.config_is_dirty());

        app.handle_key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL))
            .await?;
        assert!(config_path.exists());
        assert!(!app.config_is_dirty());
        assert_eq!(
            config::parse_jsonc(&tokio::fs::read_to_string(config_path).await?)?
                .agent
                .model,
            "model-name"
        );
        Ok(())
    }

    #[tokio::test]
    async fn manual_config_edits_report_invalid_json_and_save_valid_jsonc() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let config_path = directory.path().join("config.jsonc");
        let mut app = test_app();
        app.config_path.clone_from(&config_path);

        let invalid = app.save_manual_config(r#"{"browser":false}"#).await;
        assert!(invalid.is_err());
        assert!(!config_path.exists());

        app.save_manual_config("// persisted comment\n{\"workflowsDirectory\":\"./custom\"}")
            .await?;
        let saved = tokio::fs::read_to_string(&config_path).await?;
        assert!(saved.starts_with("// persisted comment"));
        assert!(app.config_error.is_none());
        assert!(!app.config_is_dirty());
        Ok(())
    }

    #[tokio::test]
    async fn config_reset_writes_default_config_and_refreshes_visual_state() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let config_path = directory.path().join("config.jsonc");
        tokio::fs::write(&config_path, r#"{"browser":false}"#).await?;
        let mut app = test_app();
        app.config_path.clone_from(&config_path);
        app.config_exists = true;
        app.config_document["agent"]["model"] = serde_json::json!("changed");

        app.reset_config().await?;

        let saved = tokio::fs::read_to_string(&config_path).await?;
        let parsed = config::parse_jsonc(&saved)?;
        assert_eq!(parsed.workflows_directory, PathBuf::from("./workflows"));
        assert!(!parsed.browser.headless);
        assert_eq!(parsed.agent.model, "");
        assert!(parsed.tui_colors.is_none());
        assert_eq!(app.config_document["agent"]["model"], "");
        assert!(!app.config_is_dirty());
        assert!(app.config_error.is_none());
        Ok(())
    }

    #[tokio::test]
    async fn missing_config_can_be_initialized_from_the_visual_screen() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let config_path = directory.path().join("config.jsonc");
        let mut app = test_app();
        app.config_path.clone_from(&config_path);
        app.config_exists = false;
        app.workflow_editing = false;
        app.screen = Screen::Config;

        app.handle_key(KeyEvent::new(KeyCode::Char('i'), KeyModifiers::NONE))
            .await?;

        assert!(config_path.exists());
        assert!(app.config_exists);
        assert_eq!(
            config::parse_jsonc(&tokio::fs::read_to_string(config_path).await?)?
                .workflows_directory,
            PathBuf::from("./workflows")
        );
        Ok(())
    }

    #[tokio::test]
    async fn raw_config_editor_can_reset_its_buffer_to_defaults() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let config_path = directory.path().join("config.jsonc");
        let mut app = test_app();
        app.config_path.clone_from(&config_path);
        app.config_exists = false;
        app.screen = Screen::Config;

        app.handle_key(KeyEvent::new(KeyCode::Char('J'), KeyModifiers::NONE))
            .await?;
        app.handle_key(KeyEvent::new(KeyCode::Char('!'), KeyModifiers::NONE))
            .await?;
        app.handle_key(KeyEvent::new(KeyCode::Char('r'), KeyModifiers::CONTROL))
            .await?;
        let Some(Dialog::Text { editor, .. }) = &app.dialog else {
            anyhow::bail!("Raw config editor should remain open after reset");
        };
        assert_eq!(
            editor.value(),
            serde_json::to_string_pretty(&config::Config::default())?
        );

        app.handle_key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL))
            .await?;
        let parsed = config::parse_jsonc(&tokio::fs::read_to_string(config_path).await?)?;
        assert_eq!(parsed.workflows_directory, PathBuf::from("./workflows"));
        assert!(parsed.tui_colors.is_none());
        Ok(())
    }

    #[tokio::test]
    async fn config_field_navigation_with_j_k() -> Result<()> {
        let mut app = test_app();
        app.screen = Screen::Config;
        app.workflow_editing = false;

        let initial_selected = app.config_selected;
        let rows = app.config_rows();
        let last_index = rows.len().saturating_sub(1);

        app.handle_key(KeyEvent::new(KeyCode::Char('j'), KeyModifiers::NONE))
            .await?;
        assert_eq!(app.config_selected, initial_selected + 1);

        for _ in initial_selected + 1..last_index {
            app.handle_key(KeyEvent::new(KeyCode::Char('j'), KeyModifiers::NONE))
                .await?;
        }
        assert_eq!(app.config_selected, last_index);

        app.handle_key(KeyEvent::new(KeyCode::Char('k'), KeyModifiers::NONE))
            .await?;
        assert_eq!(app.config_selected, last_index - 1);

        for _ in 0..last_index - 1 {
            app.handle_key(KeyEvent::new(KeyCode::Char('k'), KeyModifiers::NONE))
                .await?;
        }
        assert_eq!(app.config_selected, 0);

        app.handle_key(KeyEvent::new(KeyCode::Char('k'), KeyModifiers::NONE))
            .await?;
        assert_eq!(app.config_selected, 0);
        Ok(())
    }

    #[tokio::test]
    async fn config_collapse_and_expand_sections() -> Result<()> {
        let mut app = test_app();
        app.screen = Screen::Config;
        app.workflow_editing = false;

        select_config_field(&mut app, &["browser"])?;
        assert!(
            !app.config_collapsed_paths
                .contains(&vec!["browser".to_string()])
        );

        app.handle_key(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::NONE))
            .await?;
        assert!(
            app.config_collapsed_paths
                .contains(&vec!["browser".to_string()])
        );

        let collapsed_rows = app.config_rows();
        let has_children = collapsed_rows
            .iter()
            .any(|row| row.path.len() > 1 && row.path[0] == "browser");
        assert!(!has_children, "Children should be hidden when collapsed");

        app.handle_key(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::NONE))
            .await?;
        assert!(
            !app.config_collapsed_paths
                .contains(&vec!["browser".to_string()])
        );

        let expanded_rows = app.config_rows();
        let has_children = expanded_rows
            .iter()
            .any(|row| row.path.len() > 1 && row.path[0] == "browser");
        assert!(has_children, "Children should be visible when expanded");
        Ok(())
    }

    #[tokio::test]
    async fn config_edit_boolean_field() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let config_path = directory.path().join("config.jsonc");
        let mut app = test_app();
        app.config_path.clone_from(&config_path);
        app.config_exists = false;
        app.workflow_editing = false;
        app.screen = Screen::Config;

        select_config_field(&mut app, &["browser", "headless"])?;
        assert_eq!(app.config_document["browser"]["headless"], false);

        app.handle_key(KeyEvent::new(KeyCode::Char('e'), KeyModifiers::NONE))
            .await?;
        let Some(Dialog::ChooseTemplate { templates, .. }) = &app.dialog else {
            anyhow::bail!("Expected ChooseTemplate dialog for boolean");
        };
        assert_eq!(templates.len(), 2);
        assert_eq!(templates[0].0, "True");
        assert_eq!(templates[1].0, "False");

        // Current value is false (selected index 1), press Up to select True (index 0)
        app.handle_key(KeyEvent::new(KeyCode::Up, KeyModifiers::NONE))
            .await?;
        app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE))
            .await?;

        assert_eq!(app.config_document["browser"]["headless"], true);
        assert!(app.config_is_dirty());
        Ok(())
    }

    #[tokio::test]
    async fn config_edit_optional_string_field() -> Result<()> {
        let mut app = test_app();
        app.screen = Screen::Config;
        app.workflow_editing = false;

        select_config_field(&mut app, &["browser", "downloadsDir"])?;
        assert!(app.config_document["browser"]["downloadsDir"].is_null());

        app.handle_key(KeyEvent::new(KeyCode::Char('e'), KeyModifiers::NONE))
            .await?;
        let Some(Dialog::Text { editor, .. }) = &app.dialog else {
            anyhow::bail!("Expected Text dialog for string field");
        };
        assert_eq!(editor.value(), "");

        for c in "/tmp/downloads".chars() {
            app.handle_key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE))
                .await?;
        }
        app.handle_key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL))
            .await?;

        assert_eq!(
            app.config_document["browser"]["downloadsDir"],
            "/tmp/downloads"
        );
        assert!(app.config_is_dirty());
        Ok(())
    }

    #[tokio::test]
    async fn config_undo_edits() -> Result<()> {
        let mut app = test_app();
        app.screen = Screen::Config;
        app.workflow_editing = false;

        select_config_field(&mut app, &["agent", "model"])?;
        app.handle_key(KeyEvent::new(KeyCode::Char('e'), KeyModifiers::NONE))
            .await?;
        for c in "first-model".chars() {
            app.handle_key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE))
                .await?;
        }
        app.handle_key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL))
            .await?;
        assert_eq!(app.config_document["agent"]["model"], "first-model");

        // Second edit - need to clear the field first by using backspace
        app.handle_key(KeyEvent::new(KeyCode::Char('e'), KeyModifiers::NONE))
            .await?;
        // Clear existing text
        for _ in 0.."first-model".len() {
            app.handle_key(KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE))
                .await?;
        }
        for c in "second-model".chars() {
            app.handle_key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE))
                .await?;
        }
        app.handle_key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL))
            .await?;
        assert_eq!(app.config_document["agent"]["model"], "second-model");

        app.handle_key(KeyEvent::new(KeyCode::Char('u'), KeyModifiers::NONE))
            .await?;
        assert_eq!(app.config_document["agent"]["model"], "first-model");

        app.handle_key(KeyEvent::new(KeyCode::Char('u'), KeyModifiers::NONE))
            .await?;
        assert_eq!(app.config_document["agent"]["model"], "");
        Ok(())
    }

    #[tokio::test]
    async fn config_add_tui_colors_section() -> Result<()> {
        let mut app = test_app();
        // Set tuiColors to null to test adding the section
        app.config_document["tuiColors"] = Value::Null;
        app.config_baseline["tuiColors"] = Value::Null;
        app.screen = Screen::Config;
        app.workflow_editing = false;

        select_config_field(&mut app, &["tuiColors"])?;
        assert!(app.config_document["tuiColors"].is_null());

        app.handle_key(KeyEvent::new(KeyCode::Char('a'), KeyModifiers::NONE))
            .await?;

        assert!(!app.config_document["tuiColors"].is_null());
        assert!(app.config_document["tuiColors"].is_object());
        assert!(app.config_document["tuiColors"]["background"].is_null());
        assert!(app.config_document["tuiColors"]["accent"].is_null());
        assert!(app.config_is_dirty());
        Ok(())
    }

    #[tokio::test]
    async fn config_reset_field_to_default() -> Result<()> {
        let mut app = test_app();
        app.screen = Screen::Config;
        app.workflow_editing = false;

        select_config_field(&mut app, &["agent", "model"])?;
        app.handle_key(KeyEvent::new(KeyCode::Char('e'), KeyModifiers::NONE))
            .await?;
        for c in "custom-model".chars() {
            app.handle_key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE))
                .await?;
        }
        app.handle_key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL))
            .await?;
        assert_eq!(app.config_document["agent"]["model"], "custom-model");

        select_config_field(&mut app, &["agent", "model"])?;
        app.handle_key(KeyEvent::new(KeyCode::Char('d'), KeyModifiers::NONE))
            .await?;
        assert_eq!(app.config_document["agent"]["model"], "");
        Ok(())
    }

    #[tokio::test]
    async fn config_field_hint_shows_documentation() -> Result<()> {
        let mut app = test_app();
        app.screen = Screen::Config;
        app.workflow_editing = false;

        // Navigate to browser.headless using keys to trigger hint
        select_config_field(&mut app, &["browser", "headless"])?;
        // Simulate a key press to trigger hint
        app.handle_key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE))
            .await?;
        app.handle_key(KeyEvent::new(KeyCode::Up, KeyModifiers::NONE))
            .await?;
        assert_ne!(app.status, "");
        assert!(app.status.to_lowercase().contains("headless"));

        // Navigate to agent.apiKey
        select_config_field(&mut app, &["agent", "apiKey"])?;
        app.handle_key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE))
            .await?;
        app.handle_key(KeyEvent::new(KeyCode::Up, KeyModifiers::NONE))
            .await?;
        assert_ne!(app.status, "");
        assert!(app.status.to_lowercase().contains("api"));

        // Navigate to tuiColors.accent
        select_config_field(&mut app, &["tuiColors", "accent"])?;
        app.handle_key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE))
            .await?;
        app.handle_key(KeyEvent::new(KeyCode::Up, KeyModifiers::NONE))
            .await?;
        assert_ne!(app.status, "");
        assert!(
            app.status.to_lowercase().contains("accent")
                || app.status.to_lowercase().contains("color")
        );
        Ok(())
    }

    #[tokio::test]
    async fn config_save_persists_all_changes() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let config_path = directory.path().join("config.jsonc");
        let mut app = test_app();
        app.config_path.clone_from(&config_path);
        app.config_exists = false;
        app.workflow_editing = false;
        app.screen = Screen::Config;

        select_config_field(&mut app, &["browser", "headless"])?;
        app.handle_key(KeyEvent::new(KeyCode::Char('e'), KeyModifiers::NONE))
            .await?;
        // Current value is false (selected index 1), press Up to select True (index 0)
        app.handle_key(KeyEvent::new(KeyCode::Up, KeyModifiers::NONE))
            .await?;
        app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE))
            .await?;

        select_config_field(&mut app, &["agent", "model"])?;
        app.handle_key(KeyEvent::new(KeyCode::Char('e'), KeyModifiers::NONE))
            .await?;
        for c in "saved-model".chars() {
            app.handle_key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE))
                .await?;
        }
        app.handle_key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL))
            .await?;

        app.handle_key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL))
            .await?;

        let content = tokio::fs::read_to_string(&config_path).await?;
        let parsed = config::parse_jsonc(&content)?;
        assert!(parsed.browser.headless);
        assert_eq!(parsed.agent.model, "saved-model");
        assert!(!app.config_is_dirty());
        assert!(app.config_exists);
        Ok(())
    }

    #[tokio::test]
    async fn config_invalid_json_reported_without_saving() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let config_path = directory.path().join("config.jsonc");
        let mut app = test_app();
        app.config_path.clone_from(&config_path);
        app.config_exists = false; // Use default config since file doesn't exist
        app.screen = Screen::Config;

        app.handle_key(KeyEvent::new(KeyCode::Char('J'), KeyModifiers::NONE))
            .await?;

        let Some(Dialog::Text { editor, .. }) = &app.dialog else {
            anyhow::bail!("Expected raw config editor");
        };
        let mut editor = editor.clone();
        for c in "invalid json".chars() {
            editor.insert(c);
        }

        app.dialog = Some(Dialog::Text {
            title: "Raw config JSONC · Ctrl+R reset defaults".to_string(),
            editor,
            commit: TextCommit::ConfigDocument,
            input_kind: TextInputKind::Text,
        });

        app.handle_key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL))
            .await?;

        assert!(!config_path.exists());
        assert!(app.status_is_error);
        assert!(app.status.contains("invalid"));
        Ok(())
    }
}
