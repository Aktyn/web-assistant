use super::{
    App,
    dialog::{ConfirmAction, Dialog, TemplateCommit, TextCommit, TextInputKind},
    editor,
};
use crate::{
    config_data,
    tree::{self, TreeRow},
};
use anyhow::{Context, Result, bail};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use serde_json::Value;

impl App {
    pub(crate) fn config_rows(&self) -> Vec<TreeRow> {
        crate::tree::flatten_collapsed(&self.config_document, &self.config_collapsed_paths)
    }

    pub(super) fn keep_config_selection_visible(&mut self) {
        let visible_lines = self.config_visible_lines.max(1);
        if self.config_selected < self.config_scroll {
            self.config_scroll = self.config_selected;
        } else if self.config_selected >= self.config_scroll.saturating_add(visible_lines) {
            self.config_scroll = self.config_selected + 1 - visible_lines;
        }
    }

    pub(crate) fn config_is_dirty(&self) -> bool {
        self.config_document != self.config_baseline
    }

    pub(crate) fn can_reset_config(&self) -> bool {
        self.config_is_dirty() || self.config_error.is_some() || self.config_exists
    }

    pub(crate) fn can_toggle_config_collapse(&self) -> bool {
        let rows = self.config_rows();
        let Some(row) = rows.get(self.config_selected) else {
            return false;
        };
        row.is_container
            && crate::tree::get_at_path(&self.config_document, &row.path).is_some_and(|value| {
                value.as_object().is_some_and(|object| !object.is_empty())
                    || value.as_array().is_some_and(|array| !array.is_empty())
            })
    }

    pub(super) fn toggle_config_collapse(&mut self) {
        let Some(row) = self.config_rows().get(self.config_selected).cloned() else {
            return;
        };
        if !self.can_toggle_config_collapse() {
            self.set_status("Select a non-empty config section to collapse.");
            return;
        }
        if !self.config_collapsed_paths.remove(&row.path) {
            self.config_collapsed_paths.insert(row.path);
        }
        self.keep_config_selection_visible();
    }

    pub(super) async fn handle_config_key(&mut self, key: KeyEvent) -> Result<()> {
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('s') {
            if let Err(error) = self.save_config().await {
                self.set_error(format!("{error:#}"));
            }
            return Ok(());
        }

        match key.code {
            KeyCode::Up | KeyCode::Char('k') => {
                self.config_selected = self.config_selected.saturating_sub(1);
                self.keep_config_selection_visible();
                self.show_config_field_hint();
            }
            KeyCode::Down | KeyCode::Char('j') => {
                self.config_selected =
                    (self.config_selected + 1).min(self.config_rows().len().saturating_sub(1));
                self.keep_config_selection_visible();
                self.show_config_field_hint();
            }
            KeyCode::Char('e') => self.edit_config_field()?,
            KeyCode::Char('d') => self.reset_config_field()?,
            KeyCode::Char('a') => self.add_config_section()?,
            KeyCode::Char('c') => self.toggle_config_collapse(),
            KeyCode::Char('u') => self.undo_config_edit(),
            KeyCode::Char('s') => {
                if let Err(error) = self.save_config().await {
                    self.set_error(format!("{error:#}"));
                }
            }
            KeyCode::Char('J') => self.open_config_editor().await?,
            KeyCode::Char('i') if !self.config_exists && !self.config_is_dirty() => {
                self.initialize_config().await?;
            }
            KeyCode::Char('i') if !self.config_exists => {
                self.set_status("Save your config edits first, or reset them before initializing.");
            }
            KeyCode::Char('R') if self.can_reset_config() => {
                self.dialog = Some(Dialog::Confirm {
                    message: "Reset the config file to all default values?".to_string(),
                    action: ConfirmAction::ResetConfig,
                });
            }
            _ => {}
        }
        Ok(())
    }

    pub(super) fn commit_config_field(&mut self, path: &[String], content: &str) -> Result<()> {
        let current = tree::get_at_path(&self.config_document, path)
            .context("Config field no longer exists")?;
        let updated = match current {
            Value::String(_) => Value::String(content.to_string()),
            Value::Null if config_data::is_optional_string(path) => {
                if content.is_empty() {
                    Value::Null
                } else {
                    Value::String(content.to_string())
                }
            }
            Value::Number(_) => serde_json::from_str(content)
                .context("Enter a valid number for this config field")?,
            _ => bail!("This config field cannot be edited as text"),
        };
        let mut document = self.config_document.clone();
        *tree::get_mut_at_path(&mut document, path).context("Config field no longer exists")? =
            updated;
        Self::validate_config_document(&document)?;
        self.remember_config();
        self.config_document = document;
        self.set_status("Config field updated. Save to persist the config.");
        Ok(())
    }

    pub(super) async fn save_manual_config(&mut self, content: &str) -> Result<()> {
        let parsed = config::parse_jsonc(content)
            .context("Config is invalid; correct the JSONC and save again")?;
        let value = jsonc_parser::parse_to_serde_value::<Value>(
            content,
            &jsonc_parser::ParseOptions::default(),
        )
        .context("Could not read the config JSONC document")?;
        let document = config_data::document_with_defaults(value)?;
        self.write_config(content).await?;
        self.accept_config(document, parsed).await?;
        self.set_status(format!("Saved config to {}.", self.config_path.display()));
        Ok(())
    }

    async fn save_config(&mut self) -> Result<()> {
        let mut document = self.config_document.clone();
        config_data::reset_optional_colors(&mut document);
        let serialized = serde_json::to_string_pretty(&document)?;
        let parsed = config::parse_jsonc(&serialized)
            .context("Config fields are invalid; fix the selected values before saving")?;
        self.write_config(&format!("{serialized}\n")).await?;
        self.accept_config(self.config_document.clone(), parsed)
            .await?;
        self.set_status(format!("Saved config to {}.", self.config_path.display()));
        Ok(())
    }

    async fn write_config(&self, content: &str) -> Result<()> {
        tokio::fs::write(&self.config_path, content.as_bytes())
            .await
            .with_context(|| format!("Cannot write config file {}", self.config_path.display()))
    }

    async fn accept_config(&mut self, document: Value, mut parsed: config::Config) -> Result<()> {
        self.config_baseline = document.clone();
        self.config_document = document;
        self.config_error = None;
        self.config_exists = true;
        self.config_undo.clear();
        self.resolve_workflows_directory(&mut parsed);
        self.config = parsed;
        self.reload_workflows().await?;
        self.reload_files().await?;
        Ok(())
    }

    fn resolve_workflows_directory(&self, parsed: &mut config::Config) {
        if parsed.workflows_directory.is_relative() {
            parsed.workflows_directory = self
                .config_path
                .parent()
                .unwrap_or(std::path::Path::new("."))
                .join(&parsed.workflows_directory);
        }
        parsed.workflows_directory = crate::common::normalize_path(&parsed.workflows_directory);
    }

    async fn initialize_config(&mut self) -> Result<()> {
        config::create_default_config(Some(&self.config_path))
            .await
            .with_context(|| {
                format!("Cannot initialize config at {}", self.config_path.display())
            })?;
        self.load_config_state(None).await?;
        self.set_status(format!(
            "Initialized config at {}.",
            self.config_path.display()
        ));
        Ok(())
    }

    pub(super) async fn reset_config(&mut self) -> Result<()> {
        let defaults = config::Config::default();
        let serialized = serde_json::to_string_pretty(&defaults)?;
        if self.config_path.exists() {
            self.write_config(&format!("{serialized}\n")).await?;
        } else {
            config::create_default_config(Some(&self.config_path))
                .await
                .with_context(|| {
                    format!("Cannot initialize config at {}", self.config_path.display())
                })?;
        }
        self.load_config_state(None).await?;
        self.set_status("Config reset to its default values.");
        Ok(())
    }

    async fn load_config_state(&mut self, load_error: Option<String>) -> Result<()> {
        let state = config_data::load(&self.config_path, load_error).await?;
        self.config_document = state.document;
        self.config_baseline = state.baseline;
        self.config_error = state.error;
        self.config_exists = state.exists;
        self.config_undo.clear();
        self.config_selected = 0;
        self.config_scroll = 0;

        let mut parsed = if self.config_exists && self.config_error.is_none() {
            let content = tokio::fs::read_to_string(&self.config_path).await?;
            config::parse_jsonc(&content)?
        } else {
            config::Config::default()
        };
        self.resolve_workflows_directory(&mut parsed);
        self.config = parsed;
        self.reload_workflows().await?;
        self.reload_files().await?;
        if let Some(error) = &self.config_error {
            self.set_error(error.clone());
        }
        Ok(())
    }

    async fn open_config_editor(&mut self) -> Result<()> {
        let content = if self.config_exists {
            tokio::fs::read_to_string(&self.config_path)
                .await
                .with_context(|| {
                    format!("Cannot read config file {}", self.config_path.display())
                })?
        } else {
            serde_json::to_string_pretty(&config::Config::default())?
        };
        self.dialog = Some(Dialog::Text {
            title: "Raw config JSONC · Ctrl+R reset defaults".to_string(),
            editor: editor::TextArea::new(&content),
            commit: TextCommit::ConfigDocument,
            input_kind: TextInputKind::Text,
        });
        Ok(())
    }

    fn edit_config_field(&mut self) -> Result<()> {
        let Some(row) = self.config_rows().get(self.config_selected).cloned() else {
            self.set_status("No config field is selected.");
            return Ok(());
        };
        let Some(value) = tree::get_at_path(&self.config_document, &row.path) else {
            bail!("Selected config field could not be read");
        };
        if value.is_boolean() {
            self.dialog = Some(Dialog::ChooseTemplate {
                title: format!("Choose {}", row.label),
                templates: vec![("True", Value::Bool(true)), ("False", Value::Bool(false))],
                selected: usize::from(value == &Value::Bool(false)),
                commit: TemplateCommit::SetConfigField(row.path),
            });
            return Ok(());
        }
        if value.is_object() || value.is_array() {
            self.set_status("Select a child field to edit this config section.");
            return Ok(());
        }
        if value.is_null() && !config_data::is_optional_string(&row.path) {
            self.set_status("This field is null. Use a to initialize its section or R to reset.");
            return Ok(());
        }
        let current = match value {
            Value::String(value) => value.clone(),
            Value::Number(value) => value.to_string(),
            Value::Null => String::new(),
            _ => bail!("This config field is not editable as text"),
        };
        self.dialog = Some(Dialog::Text {
            title: format!("Edit {}", row.label),
            editor: editor::TextArea::new(&current),
            commit: TextCommit::ConfigField(row.path),
            input_kind: TextInputKind::Text,
        });
        Ok(())
    }

    fn reset_config_field(&mut self) -> Result<()> {
        let Some(row) = self.config_rows().get(self.config_selected).cloned() else {
            return Ok(());
        };
        let defaults = config_data::default_document()?;
        let value = if row.path == ["tuiColors"] {
            Value::Null
        } else {
            tree::get_at_path(&defaults, &row.path)
                .cloned()
                .context("No default value is defined for this config field")?
        };
        self.set_config_field(&row.path, value, "Field reset to its default value.")
    }

    fn add_config_section(&mut self) -> Result<()> {
        let Some(row) = self.config_rows().get(self.config_selected).cloned() else {
            return Ok(());
        };
        if row.path == ["tuiColors"]
            && tree::get_at_path(&self.config_document, &row.path).is_some_and(Value::is_null)
        {
            let colors = config_data::default_colors_object()?;
            return self.set_config_field(&row.path, colors, "Color overrides enabled.");
        }
        self.set_status("No add action is available for this config field.");
        Ok(())
    }

    fn set_config_field(&mut self, path: &[String], value: Value, status: &str) -> Result<()> {
        let mut document = self.config_document.clone();
        *tree::get_mut_at_path(&mut document, path).context("Config field no longer exists")? =
            value;
        Self::validate_config_document(&document)?;
        self.remember_config();
        self.config_document = document;
        self.set_status(status);
        Ok(())
    }

    fn validate_config_document(document: &Value) -> Result<()> {
        let mut serializable = document.clone();
        config_data::reset_optional_colors(&mut serializable);
        let content = serde_json::to_string(&serializable)?;
        config::parse_jsonc(&content)
            .map(|_| ())
            .context("Config field value is invalid")
    }

    fn show_config_field_hint(&mut self) {
        let rows = self.config_rows();
        let Some(row) = rows.get(self.config_selected) else {
            return;
        };
        let Some(description) = config_data::field_description(&row.path) else {
            return;
        };
        self.set_status(description);
    }

    fn remember_config(&mut self) {
        self.config_undo.push(self.config_document.clone());
        if self.config_undo.len() > 50 {
            self.config_undo.remove(0);
        }
    }

    fn undo_config_edit(&mut self) {
        let Some(previous) = self.config_undo.pop() else {
            self.set_status("Nothing to undo.");
            return;
        };
        self.config_document = previous;
        self.config_selected = self
            .config_selected
            .min(self.config_rows().len().saturating_sub(1));
        self.keep_config_selection_visible();
        self.set_status("Last config edit undone.");
    }

    pub(super) fn commit_config_template(
        &mut self,
        commit: TemplateCommit,
        value: Value,
    ) -> Result<()> {
        let TemplateCommit::SetConfigField(path) = commit else {
            bail!("Unsupported config choice action");
        };
        self.set_config_field(
            &path,
            value,
            "Config field updated. Save to persist the config.",
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manager::tests::test_app;
    use std::{
        collections::HashSet,
        path::{Path, PathBuf},
    };

    fn path(parts: &[&str]) -> Vec<String> {
        parts.iter().map(|part| (*part).to_string()).collect()
    }

    fn config_app() -> Result<App> {
        let mut app = test_app();
        let document = config_data::default_document()?;
        app.config_document = document.clone();
        app.config_baseline = document;
        Ok(app)
    }

    /// Returns the formatted error of a result that is expected to fail.
    fn error_text<T>(result: Result<T>) -> Result<String> {
        match result {
            Ok(_) => bail!("Expected the operation to fail"),
            Err(error) => Ok(format!("{error:#}")),
        }
    }

    fn select(app: &mut App, parts: &[&str]) -> Result<()> {
        let target = path(parts);
        app.config_selected = app
            .config_rows()
            .iter()
            .position(|row| row.path == target)
            .with_context(|| format!("Config row {parts:?} not found"))?;
        Ok(())
    }

    fn field<'a>(app: &'a App, parts: &[&str]) -> Option<&'a Value> {
        tree::get_at_path(&app.config_document, &path(parts))
    }

    // keep_config_selection_visible

    #[test]
    fn selection_above_the_viewport_scrolls_up_to_the_selection() {
        let mut app = test_app();
        app.config_visible_lines = 5;
        app.config_scroll = 8;
        app.config_selected = 3;
        app.keep_config_selection_visible();
        assert_eq!(app.config_scroll, 3);
    }

    #[test]
    fn selection_below_the_viewport_scrolls_down_to_the_last_visible_row() {
        let mut app = test_app();
        app.config_visible_lines = 5;
        app.config_scroll = 0;
        app.config_selected = 9;
        app.keep_config_selection_visible();
        assert_eq!(app.config_scroll, 5);
    }

    #[test]
    fn selection_inside_the_viewport_keeps_the_scroll_position() {
        let mut app = test_app();
        app.config_visible_lines = 5;
        app.config_scroll = 2;
        app.config_selected = 6;
        app.keep_config_selection_visible();
        assert_eq!(app.config_scroll, 2);
    }

    #[test]
    fn zero_visible_lines_are_treated_as_one() {
        let mut app = test_app();
        app.config_visible_lines = 0;
        app.config_scroll = 0;
        app.config_selected = 4;
        app.keep_config_selection_visible();
        assert_eq!(app.config_scroll, 4);
    }

    // can_reset_config

    #[test]
    fn config_cannot_be_reset_when_missing_clean_and_valid() {
        let mut app = test_app();
        app.config_exists = false;
        app.config_error = None;
        assert!(!app.can_reset_config());
    }

    #[test]
    fn config_can_be_reset_when_the_file_exists() {
        let mut app = test_app();
        app.config_exists = true;
        assert!(app.can_reset_config());
    }

    #[test]
    fn config_can_be_reset_when_it_has_unsaved_edits() -> Result<()> {
        let mut app = config_app()?;
        app.config_exists = false;
        app.config_document["agent"]["model"] = Value::String("changed".to_string());
        assert!(app.can_reset_config());
        Ok(())
    }

    #[test]
    fn config_can_be_reset_when_loading_reported_an_error() {
        let mut app = test_app();
        app.config_exists = false;
        app.config_error = Some("broken".to_string());
        assert!(app.can_reset_config());
    }

    // collapse

    #[test]
    fn non_empty_section_can_be_collapsed() -> Result<()> {
        let mut app = config_app()?;
        select(&mut app, &["browser"])?;
        assert!(app.can_toggle_config_collapse());
        Ok(())
    }

    #[test]
    fn leaf_field_cannot_be_collapsed() -> Result<()> {
        let mut app = config_app()?;
        select(&mut app, &["workflowsDirectory"])?;
        assert!(!app.can_toggle_config_collapse());
        Ok(())
    }

    #[test]
    fn empty_section_cannot_be_collapsed() -> Result<()> {
        let mut app = config_app()?;
        app.config_document["browser"] = serde_json::json!({});
        select(&mut app, &["browser"])?;
        assert!(!app.can_toggle_config_collapse());
        Ok(())
    }

    #[test]
    fn collapse_is_not_available_without_a_selected_row() {
        let mut app = test_app();
        app.config_document = serde_json::json!({});
        assert!(!app.can_toggle_config_collapse());
    }

    #[test]
    fn toggling_a_section_hides_and_restores_its_children() -> Result<()> {
        let mut app = config_app()?;
        let expanded_rows = app.config_rows().len();
        select(&mut app, &["browser"])?;

        app.toggle_config_collapse();
        assert!(app.config_collapsed_paths.contains(&path(&["browser"])));
        assert!(app.config_rows().len() < expanded_rows);
        assert!(
            !app.config_rows()
                .iter()
                .any(|row| row.path == path(&["browser", "headless"]))
        );

        app.toggle_config_collapse();
        assert_eq!(app.config_collapsed_paths, HashSet::<Vec<String>>::new());
        assert_eq!(app.config_rows().len(), expanded_rows);
        Ok(())
    }

    #[test]
    fn toggling_a_leaf_field_reports_status_and_changes_nothing() -> Result<()> {
        let mut app = config_app()?;
        select(&mut app, &["workflowsDirectory"])?;
        app.toggle_config_collapse();
        assert_eq!(app.config_collapsed_paths, HashSet::<Vec<String>>::new());
        assert!(app.status.contains("non-empty config section"));
        Ok(())
    }

    // undo

    #[test]
    fn remember_config_snapshots_the_current_document() -> Result<()> {
        let mut app = config_app()?;
        app.remember_config();
        assert_eq!(app.config_undo.len(), 1);
        assert_eq!(app.config_undo[0], app.config_document);
        Ok(())
    }

    #[test]
    fn remember_config_keeps_at_most_fifty_snapshots_dropping_the_oldest() -> Result<()> {
        let mut app = config_app()?;
        for index in 0..55 {
            app.config_document["workflowsDirectory"] = Value::String(format!("dir-{index}"));
            app.remember_config();
        }
        assert_eq!(app.config_undo.len(), 50);
        assert_eq!(app.config_undo[0]["workflowsDirectory"], "dir-5");
        assert_eq!(app.config_undo[49]["workflowsDirectory"], "dir-54");
        Ok(())
    }

    #[test]
    fn remember_config_does_not_evict_until_the_cap_is_exceeded() -> Result<()> {
        let mut app = config_app()?;
        for index in 0..50 {
            app.config_document["workflowsDirectory"] = Value::String(format!("dir-{index}"));
            app.remember_config();
        }
        assert_eq!(app.config_undo.len(), 50);
        assert_eq!(app.config_undo[0]["workflowsDirectory"], "dir-0");
        Ok(())
    }

    #[test]
    fn undo_without_history_reports_nothing_to_undo() -> Result<()> {
        let mut app = config_app()?;
        let before = app.config_document.clone();
        app.undo_config_edit();
        assert_eq!(app.config_document, before);
        assert_eq!(app.status, "Nothing to undo.");
        Ok(())
    }

    #[test]
    fn undo_restores_the_previous_document() -> Result<()> {
        let mut app = config_app()?;
        let original = app.config_document.clone();
        app.commit_config_field(&path(&["agent", "model"]), "gpt")?;
        assert_eq!(field(&app, &["agent", "model"]), Some(&Value::from("gpt")));

        app.undo_config_edit();
        assert_eq!(app.config_document, original);
        assert_eq!(app.config_undo, Vec::<Value>::new());
        assert_eq!(app.status, "Last config edit undone.");
        Ok(())
    }

    #[test]
    fn undo_clamps_selection_to_the_remaining_rows() -> Result<()> {
        let mut app = config_app()?;
        app.config_undo.push(serde_json::json!({"only": "row"}));
        app.config_selected = 40;
        app.undo_config_edit();
        assert_eq!(app.config_selected, 0);
        Ok(())
    }

    // add section

    #[test]
    fn adding_color_overrides_replaces_null_with_default_color_object() -> Result<()> {
        let mut app = config_app()?;
        app.config_document["tuiColors"] = Value::Null;
        select(&mut app, &["tuiColors"])?;

        app.add_config_section()?;

        assert!(field(&app, &["tuiColors"]).is_some_and(Value::is_object));
        assert_eq!(app.config_undo.len(), 1);
        assert_eq!(app.status, "Color overrides enabled.");
        Ok(())
    }

    #[test]
    fn adding_a_section_is_rejected_for_fields_without_an_add_action() -> Result<()> {
        let mut app = config_app()?;
        let before = app.config_document.clone();
        select(&mut app, &["browser"])?;

        app.add_config_section()?;

        assert_eq!(app.config_document, before);
        assert_eq!(app.config_undo, Vec::<Value>::new());
        assert!(app.status.contains("No add action"));
        Ok(())
    }

    #[test]
    fn adding_color_overrides_is_rejected_when_colors_already_exist() -> Result<()> {
        let mut app = config_app()?;
        let before = app.config_document.clone();
        select(&mut app, &["tuiColors"])?;

        app.add_config_section()?;

        assert_eq!(app.config_document, before);
        assert!(app.status.contains("No add action"));
        Ok(())
    }

    // reset field

    #[test]
    fn resetting_a_field_restores_its_default_value() -> Result<()> {
        let mut app = config_app()?;
        app.config_document["workflowsDirectory"] = Value::String("./custom".to_string());
        select(&mut app, &["workflowsDirectory"])?;

        app.reset_config_field()?;

        assert_eq!(
            field(&app, &["workflowsDirectory"]),
            Some(&Value::from("./workflows"))
        );
        assert_eq!(app.config_undo.len(), 1);
        assert_eq!(app.status, "Field reset to its default value.");
        Ok(())
    }

    #[test]
    fn resetting_a_nested_field_restores_its_default_value() -> Result<()> {
        let mut app = config_app()?;
        app.config_document["browser"]["headless"] = Value::Bool(true);
        select(&mut app, &["browser", "headless"])?;

        app.reset_config_field()?;

        assert_eq!(
            field(&app, &["browser", "headless"]),
            Some(&Value::Bool(false))
        );
        Ok(())
    }

    #[test]
    fn resetting_the_color_section_disables_color_overrides() -> Result<()> {
        let mut app = config_app()?;
        select(&mut app, &["tuiColors"])?;

        app.reset_config_field()?;

        assert_eq!(field(&app, &["tuiColors"]), Some(&Value::Null));
        Ok(())
    }

    #[test]
    fn resetting_without_rows_is_a_no_op() -> Result<()> {
        let mut app = test_app();
        app.config_document = serde_json::json!({});
        app.reset_config_field()?;
        assert_eq!(app.config_undo, Vec::<Value>::new());
        Ok(())
    }

    // commit field

    #[test]
    fn committing_text_updates_a_string_field() -> Result<()> {
        let mut app = config_app()?;
        app.commit_config_field(&path(&["agent", "model"]), "gpt-test")?;
        assert_eq!(
            field(&app, &["agent", "model"]),
            Some(&Value::from("gpt-test"))
        );
        assert_eq!(app.config_undo.len(), 1);
        assert!(app.status.contains("Config field updated"));
        Ok(())
    }

    #[test]
    fn committing_text_sets_an_optional_string_that_was_null() -> Result<()> {
        let mut app = config_app()?;
        app.commit_config_field(&path(&["browser", "cdpUrl"]), "http://localhost:9222")?;
        assert_eq!(
            field(&app, &["browser", "cdpUrl"]),
            Some(&Value::from("http://localhost:9222"))
        );
        Ok(())
    }

    #[test]
    fn committing_text_sets_the_optional_proxy_string() -> Result<()> {
        let mut app = config_app()?;
        app.commit_config_field(&path(&["browser", "proxy"]), "socks5://127.0.0.1:9050")?;
        assert_eq!(
            field(&app, &["browser", "proxy"]),
            Some(&Value::from("socks5://127.0.0.1:9050"))
        );
        Ok(())
    }

    #[test]
    fn committing_empty_text_keeps_an_optional_string_null() -> Result<()> {
        let mut app = config_app()?;
        app.commit_config_field(&path(&["browser", "cdpUrl"]), "")?;
        assert_eq!(field(&app, &["browser", "cdpUrl"]), Some(&Value::Null));
        Ok(())
    }

    #[test]
    fn committing_text_to_a_required_null_field_is_rejected() -> Result<()> {
        let mut app = config_app()?;
        app.config_document["agent"]["model"] = Value::Null;
        let error = error_text(app.commit_config_field(&path(&["agent", "model"]), "gpt"))?;
        assert!(error.contains("cannot be edited as text"));
        assert_eq!(app.config_undo, Vec::<Value>::new());
        Ok(())
    }

    #[test]
    fn committing_text_to_a_boolean_field_is_rejected() -> Result<()> {
        let mut app = config_app()?;
        let error = error_text(app.commit_config_field(&path(&["browser", "headless"]), "true"))?;
        assert!(error.contains("cannot be edited as text"));
        Ok(())
    }

    #[test]
    fn committing_text_to_a_missing_field_is_rejected() -> Result<()> {
        let mut app = config_app()?;
        let error = error_text(app.commit_config_field(&path(&["browser", "missing"]), "x"))?;
        assert!(error.contains("no longer exists"));
        Ok(())
    }

    #[test]
    fn committing_unparsable_text_to_a_number_field_is_rejected() -> Result<()> {
        let mut app = config_app()?;
        app.config_document["agent"]["model"] = serde_json::json!(1);
        let before = app.config_document.clone();

        let error =
            error_text(app.commit_config_field(&path(&["agent", "model"]), "not a number"))?;

        assert!(error.contains("valid number"));
        assert_eq!(app.config_document, before);
        assert_eq!(app.config_undo, Vec::<Value>::new());
        Ok(())
    }

    #[test]
    fn committing_a_number_that_fails_config_validation_leaves_the_document_unchanged() -> Result<()>
    {
        // The config schema has no numeric fields, so a parsed number must be
        // rejected by validation and must not be stored or recorded for undo.
        let mut app = config_app()?;
        app.config_document["agent"]["model"] = serde_json::json!(1);
        let before = app.config_document.clone();

        let error = error_text(app.commit_config_field(&path(&["agent", "model"]), "42"))?;

        assert!(error.contains("invalid"));
        assert_eq!(app.config_document, before);
        assert_eq!(app.config_undo, Vec::<Value>::new());
        Ok(())
    }

    // commit template

    #[test]
    fn committing_a_template_sets_the_config_field() -> Result<()> {
        let mut app = config_app()?;
        app.commit_config_template(
            TemplateCommit::SetConfigField(path(&["browser", "headless"])),
            Value::Bool(true),
        )?;
        assert_eq!(
            field(&app, &["browser", "headless"]),
            Some(&Value::Bool(true))
        );
        assert_eq!(app.config_undo.len(), 1);
        assert!(app.status.contains("Config field updated"));
        Ok(())
    }

    #[test]
    fn committing_an_unsupported_template_commit_is_rejected() -> Result<()> {
        let mut app = config_app()?;
        let before = app.config_document.clone();
        let error = error_text(
            app.commit_config_template(TemplateCommit::SetField(path(&["agent"])), Value::Null),
        )?;
        assert!(error.contains("Unsupported config choice action"));
        assert_eq!(app.config_document, before);
        Ok(())
    }

    #[test]
    fn committing_a_template_with_an_invalid_value_leaves_the_document_unchanged() -> Result<()> {
        let mut app = config_app()?;
        let before = app.config_document.clone();
        let result = app.commit_config_template(
            TemplateCommit::SetConfigField(path(&["browser", "headless"])),
            Value::from("yes"),
        );
        assert!(result.is_err());
        assert_eq!(app.config_document, before);
        assert_eq!(app.config_undo, Vec::<Value>::new());
        Ok(())
    }

    // edit field

    #[test]
    fn editing_a_boolean_field_opens_a_template_choice_preselecting_the_current_value() -> Result<()>
    {
        let mut app = config_app()?;
        select(&mut app, &["browser", "headless"])?;

        app.edit_config_field()?;
        let Some(Dialog::ChooseTemplate {
            templates,
            selected,
            commit,
            ..
        }) = &app.dialog
        else {
            anyhow::bail!("Expected a template choice dialog");
        };
        assert_eq!(templates.len(), 2);
        assert_eq!(templates[0], ("True", Value::Bool(true)));
        assert_eq!(templates[1], ("False", Value::Bool(false)));
        // headless defaults to false, so "False" is preselected.
        assert_eq!(*selected, 1);
        assert!(matches!(
            commit,
            TemplateCommit::SetConfigField(target) if *target == path(&["browser", "headless"])
        ));

        app.config_document["browser"]["headless"] = Value::Bool(true);
        app.edit_config_field()?;
        let Some(Dialog::ChooseTemplate { selected, .. }) = &app.dialog else {
            anyhow::bail!("Expected a template choice dialog");
        };
        assert_eq!(*selected, 0);
        Ok(())
    }

    #[test]
    fn editing_a_string_field_opens_a_text_dialog_with_the_current_value() -> Result<()> {
        let mut app = config_app()?;
        app.config_document["agent"]["model"] = Value::from("gpt");
        select(&mut app, &["agent", "model"])?;

        app.edit_config_field()?;

        let Some(Dialog::Text { editor, commit, .. }) = &app.dialog else {
            anyhow::bail!("Expected a text dialog");
        };
        assert_eq!(editor.value(), "gpt");
        assert!(matches!(
            commit,
            TextCommit::ConfigField(target) if *target == path(&["agent", "model"])
        ));
        Ok(())
    }

    #[test]
    fn editing_an_optional_null_field_opens_an_empty_text_dialog() -> Result<()> {
        let mut app = config_app()?;
        select(&mut app, &["browser", "cdpUrl"])?;

        app.edit_config_field()?;

        let Some(Dialog::Text { editor, .. }) = &app.dialog else {
            anyhow::bail!("Expected a text dialog");
        };
        assert_eq!(editor.value(), "");
        Ok(())
    }

    #[test]
    fn editing_a_section_only_reports_status() -> Result<()> {
        let mut app = config_app()?;
        select(&mut app, &["browser"])?;
        app.edit_config_field()?;
        assert!(app.dialog.is_none());
        assert!(app.status.contains("child field"));
        Ok(())
    }

    #[test]
    fn editing_a_required_null_field_only_reports_status() -> Result<()> {
        let mut app = config_app()?;
        app.config_document["tuiColors"] = Value::Null;
        select(&mut app, &["tuiColors"])?;
        app.edit_config_field()?;
        assert!(app.dialog.is_none());
        assert!(app.status.contains("null"));
        Ok(())
    }

    // workflows directory resolution

    fn resolved_directory(config_path: &str, workflows_directory: &str) -> PathBuf {
        let mut app = test_app();
        app.config_path = PathBuf::from(config_path);
        let mut parsed = config::Config {
            workflows_directory: PathBuf::from(workflows_directory),
            ..config::Config::default()
        };
        app.resolve_workflows_directory(&mut parsed);
        parsed.workflows_directory
    }

    #[test]
    fn relative_workflows_directory_is_resolved_against_the_config_directory() {
        assert_eq!(
            resolved_directory("/etc/app/config.jsonc", "./workflows"),
            Path::new("/etc/app/workflows")
        );
    }

    #[test]
    fn absolute_workflows_directory_is_kept_as_is() {
        assert_eq!(
            resolved_directory("/etc/app/config.jsonc", "/srv/workflows"),
            Path::new("/srv/workflows")
        );
    }

    #[test]
    fn relative_workflows_directory_with_a_bare_config_file_name_is_normalized() {
        assert_eq!(
            resolved_directory("config.jsonc", "./workflows"),
            Path::new("workflows")
        );
    }
}
