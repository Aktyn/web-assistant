use super::{App, ConfirmAction, Dialog, TemplateCommit, TextCommit, TextInputKind};
use crate::{
    config_data,
    editor::TextArea,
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
            editor: TextArea::new(&content),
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
            editor: TextArea::new(&current),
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
