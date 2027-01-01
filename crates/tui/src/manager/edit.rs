use anyhow::{Context, Result, bail};
use serde_json::Value;
use std::path::{Component, Path};

use super::{
    App,
    dialog::{Dialog, TemplateCommit, TextCommit, TextInputKind},
    editor,
};
use crate::{data, tree};

impl App {
    pub(super) async fn open_selected_file(&mut self) -> Result<()> {
        let Some(path) = self.files.get(self.file_selected).cloned() else {
            self.set_status("No external file selected.");
            return Ok(());
        };
        let content = tokio::fs::read_to_string(&path)
            .await
            .with_context(|| format!("Cannot read {}", path.display()))?;
        self.file_preview = Some(content.clone());
        self.open_file = Some(editor::OpenFile {
            path,
            editor: editor::TextArea::new(&content),
            dirty: false,
            highlighted: None,
            highlighted_revision: 0,
        });
        Ok(())
    }

    pub(super) async fn save_open_file(&mut self) -> Result<()> {
        let Some(open_file) = &self.open_file else {
            return Ok(());
        };
        let path = open_file.path.clone();
        let content = open_file.editor.value();
        if matches!(
            path.extension().and_then(|extension| extension.to_str()),
            Some("json" | "jsonc")
        ) {
            jsonc_parser::parse_to_serde_value::<Value>(
                &content,
                &jsonc_parser::ParseOptions::default(),
            )
            .context("JSON/JSONC file is invalid and was not saved")?;
        }
        tokio::fs::write(&path, content.as_bytes())
            .await
            .with_context(|| format!("Cannot write {}", path.display()))?;
        if let Some(open_file) = &mut self.open_file {
            open_file.dirty = false;
        }
        self.file_preview = Some(content);
        self.reload_workflows_after_file_save(&path).await?;
        self.set_status("File saved.");
        Ok(())
    }

    /// Formats the open JSON file using `serde_json` pretty printing.
    /// Only works for `.json` files (not `.jsonc`).
    pub(super) fn format_json_file(&mut self) -> Result<()> {
        let Some(open_file) = &mut self.open_file else {
            return Ok(());
        };
        let extension = open_file
            .path
            .extension()
            .and_then(|ext| ext.to_str())
            .unwrap_or("");
        if extension != "json" {
            self.set_status("JSON formatting only available for .json files (not .jsonc)");
            return Ok(());
        }
        let content = open_file.editor.value();
        let value: Value =
            serde_json::from_str(&content).context("Invalid JSON content - cannot format")?;
        let formatted = serde_json::to_string_pretty(&value).context("Failed to format JSON")?;
        open_file.editor = editor::TextArea::new(&formatted);
        open_file.dirty = true;
        self.file_preview = Some(formatted);
        self.set_status("JSON formatted");
        Ok(())
    }

    pub(super) async fn save_workflow(&mut self) -> Result<()> {
        let Some(entry) = self.workflows.get_mut(self.workflow_selected) else {
            bail!("No workflow is selected");
        };
        let path = data::save_workflow(&self.config.workflows_directory, entry).await?;
        self.workflow_undo.clear();
        self.set_status(format!("Saved {}", path.display()));
        self.reload_workflows().await?;
        self.workflow_selected = self
            .workflows
            .iter()
            .position(|workflow| workflow.path.as_ref() == Some(&path))
            .unwrap_or(self.workflow_selected);
        Ok(())
    }

    pub(super) fn show_text_dialog(&mut self, title: &str, value: &str, commit: TextCommit) {
        let input_kind = match &commit {
            TextCommit::EditNode(path) => self
                .workflows
                .get(self.workflow_selected)
                .and_then(|entry| entry.document.as_ref())
                .and_then(|document| tree::get_at_path(document, path))
                .filter(|value| value.is_number())
                .map_or(TextInputKind::Text, |_| TextInputKind::Number),
            TextCommit::NewProcedure(_)
            | TextCommit::AddKeyValue(_)
            | TextCommit::NewFile
            | TextCommit::ConfigField(_)
            | TextCommit::ConfigDocument => TextInputKind::Text,
        };
        self.dialog = Some(Dialog::Text {
            title: title.to_string(),
            editor: editor::TextArea::new(value),
            commit,
            input_kind,
        });
    }

    pub(super) fn edit_selected_node(&mut self) {
        let rows = self.tree_rows();
        let Some(row) = rows.get(self.tree_selected) else {
            self.set_status("No workflow field selected.");
            return;
        };
        let Some(document) = self
            .workflows
            .get(self.workflow_selected)
            .and_then(|entry| entry.document.clone())
        else {
            self.set_error("Selected workflow field could not be read.");
            return;
        };
        let Some(value) = tree::get_at_path(&document, &row.path) else {
            self.set_error("Selected workflow field could not be read.");
            return;
        };
        if let Some(choices) = tree::enum_choices(&row.path) {
            let selected = json_choice_selected(&choices, value);
            self.dialog = Some(Dialog::ChooseTemplate {
                title: format!("Choose {}", row.label),
                templates: choices,
                selected,
                commit: TemplateCommit::SetField(row.path.clone()),
            });
            return;
        }
        if value.is_boolean() {
            self.dialog = Some(Dialog::ChooseTemplate {
                title: format!("Choose {}", row.label),
                templates: vec![("True", Value::Bool(true)), ("False", Value::Bool(false))],
                selected: usize::from(value == &Value::Bool(false)),
                commit: TemplateCommit::SetField(row.path.clone()),
            });
            return;
        }
        if row.path.last().is_some_and(|field| field == "type") {
            let target_path = &row.path[..row.path.len() - 1];
            let choices = if tree::is_step_item(target_path) {
                Some(tree::step_templates())
            } else {
                tree::variant_templates(target_path, &document)
            };
            if let Some(templates) = choices {
                let current_type =
                    tree::get_at_path(&document, target_path).and_then(|value| value.get("type"));
                let selected = selected_variant_index(&templates, current_type);
                self.dialog = Some(Dialog::ChooseTemplate {
                    title: format!("Choose {} type", row.label),
                    templates,
                    selected,
                    commit: TemplateCommit::ReplaceVariant(target_path.to_vec()),
                });
            } else {
                self.set_status("This field has no selectable variants.");
            }
            return;
        }
        if value.is_null() && row.path.last().is_some_and(|field| field == "onError") {
            self.set_status(
                "Optional recovery steps: use a to enable the list or d to keep it null.",
            );
            return;
        }
        if value.is_object() && tree::json_object_field(&row.path) {
            let content = serde_json::to_string(value).unwrap_or_else(|_| "{}".to_string());
            let hint = tree::field_hint(&row.path).unwrap_or("Edit the JSON value.");
            self.show_text_dialog(
                &format!("Edit {} (JSON) · {hint}", row.label),
                &content,
                TextCommit::EditNode(row.path.clone()),
            );
            return;
        }
        let current = match value {
            Value::String(value) => value.clone(),
            Value::Number(value) => value.to_string(),
            Value::Null if tree::optional_field(&row.path, &document) => String::new(),
            Value::Null => {
                self.set_status("This null field is not editable as text.");
                return;
            }
            Value::Array(_) | Value::Object(_) => {
                self.set_status("Use the interactive controls to edit nested fields.");
                return;
            }
            Value::Bool(_) => unreachable!("Booleans are handled by the choice editor"),
        };
        let hint = tree::field_hint(&row.path).unwrap_or("Edit the field value.");
        self.show_text_dialog(
            &format!("Edit {} · {hint}", row.label),
            &current,
            TextCommit::EditNode(row.path.clone()),
        );
    }

    pub(super) fn show_selected_field_hint(&mut self) {
        let Some(row) = self.tree_rows().get(self.tree_selected).cloned() else {
            return;
        };
        let message = tree::field_hint(&row.path).map_or_else(
            || {
                format!(
                    "Selected {} · e edit; d resets optional fields or removes list items.",
                    row.label
                )
            },
            |hint| format!("{} · {hint}", row.label),
        );
        self.set_status(message);
    }

    pub(super) fn add_to_selected_node(&mut self) -> Result<()> {
        let rows = self.tree_rows();
        let Some(row) = rows.get(self.tree_selected).cloned() else {
            self.set_status("Select a list or optional field first.");
            return Ok(());
        };
        let document = self.workflows[self.workflow_selected]
            .document
            .clone()
            .unwrap_or(Value::Null);
        let Some(value) = tree::get_at_path(&document, &row.path) else {
            self.set_error("Selected field was not found.");
            return Ok(());
        };
        match value {
            Value::Null
                if tree::optional_field(&row.path, &document)
                    && row.path.last().is_some_and(|field| field == "onError") =>
            {
                self.set_workflow_field(
                    &row.path,
                    Value::Array(Vec::new()),
                    "Recovery steps enabled.",
                )?;
            }
            Value::Array(_) if tree::is_step_list(&row.path) => {
                self.dialog = Some(Dialog::ChooseTemplate {
                    title: "Add workflow step".to_string(),
                    templates: tree::step_templates(),
                    selected: 0,
                    commit: TemplateCommit::AppendStep(row.path.clone()),
                });
            }
            Value::Array(_) if row.path.last().is_some_and(|field| field == "procedures") => {
                self.show_text_dialog(
                    "New procedure · enter a unique name",
                    "",
                    TextCommit::NewProcedure(row.path.clone()),
                );
            }
            Value::Object(_) if tree::json_object_field(&row.path) => {
                self.show_text_dialog(
                    &format!("Add pair to {} · enter key=value", row.label),
                    "",
                    TextCommit::AddKeyValue(row.path.clone()),
                );
            }
            Value::Object(_) => self.set_status(
                "Object shape is fixed. Select a child field to edit it; use t only for variants.",
            ),
            Value::Array(_) => self.set_status("This list has no add action."),
            _ => self.set_status("This field does not accept child items."),
        }
        Ok(())
    }

    pub(super) fn change_selected_variant(&mut self) {
        let rows = self.tree_rows();
        let Some(row) = rows.get(self.tree_selected) else {
            return;
        };
        let Some(document) = self.workflows[self.workflow_selected].document.clone() else {
            return;
        };
        let target_path = if row.path.last().is_some_and(|field| field == "type") {
            &row.path[..row.path.len() - 1]
        } else {
            &row.path
        };
        let templates = tree::variant_templates(target_path, &document)
            .or_else(|| tree::is_step_item(target_path).then(tree::step_templates));
        let Some(templates) = templates else {
            self.set_status("Select an action, condition, or items field to change its variant.");
            return;
        };
        let current_type =
            tree::get_at_path(&document, target_path).and_then(|value| value.get("type"));
        let selected = selected_variant_index(&templates, current_type);
        self.dialog = Some(Dialog::ChooseTemplate {
            title: format!("Choose {} variant", row.label),
            templates,
            selected,
            commit: TemplateCommit::ReplaceVariant(target_path.to_vec()),
        });
    }

    pub(super) async fn commit_text(&mut self, commit: TextCommit, content: String) -> Result<()> {
        match commit {
            TextCommit::EditNode(path) => self.commit_node(&path, &content)?,
            TextCommit::NewProcedure(path) => self.create_procedure(&path, &content)?,
            TextCommit::AddKeyValue(path) => self.add_key_value(&path, &content)?,
            TextCommit::NewFile => self.create_file(&content).await?,
            TextCommit::ConfigField(path) => self.commit_config_field(&path, &content)?,
            TextCommit::ConfigDocument => self.save_manual_config(&content).await?,
        }
        Ok(())
    }

    fn commit_node(&mut self, path: &[String], content: &str) -> Result<()> {
        let current = self
            .workflows
            .get(self.workflow_selected)
            .context("No workflow is selected")?
            .document
            .as_ref()
            .context("Workflow has no valid data")?;
        let current = tree::get_at_path(current, path).context("Field no longer exists")?;
        let updated = if tree::json_object_field(path) {
            parse_json_object_field(content)?
        } else {
            parse_value_for_type(content, current)?
        };
        self.remember_workflow();
        let entry = self
            .workflows
            .get_mut(self.workflow_selected)
            .context("No workflow is selected")?;
        let document = entry
            .document
            .as_mut()
            .context("Workflow has no valid data")?;
        *tree::get_mut_at_path(document, path).context("Field no longer exists")? = updated;
        refresh_validation(entry);
        self.set_status("Field updated. Save to persist the workflow.");
        self.workflow_editing = true;
        Ok(())
    }

    /// Adds a `key=value` pair to a JSON object field (e.g. request headers).
    fn add_key_value(&mut self, path: &[String], content: &str) -> Result<()> {
        let (key, value) = content
            .split_once('=')
            .map(|(key, value)| (key.trim().to_string(), value.to_string()))
            .context("Enter a key and value separated by '='")?;
        if key.is_empty() {
            bail!("Key cannot be empty; enter key=value");
        }
        self.remember_workflow();
        let entry = self
            .workflows
            .get_mut(self.workflow_selected)
            .context("No workflow is selected")?;
        let document = entry
            .document
            .as_mut()
            .context("Workflow has no valid data")?;
        let object = tree::get_mut_at_path(document, path)
            .and_then(Value::as_object_mut)
            .context("Selected field is no longer an object")?;
        object.insert(key, Value::String(value));
        refresh_validation(entry);
        self.set_status("Key-value pair added. Save to persist the workflow.");
        self.workflow_editing = true;
        Ok(())
    }

    fn create_procedure(&mut self, path: &[String], name: &str) -> Result<()> {
        let name = name.trim();
        if name.is_empty() {
            bail!("Procedure name cannot be empty");
        }
        let document = self
            .workflows
            .get(self.workflow_selected)
            .context("No workflow is selected")?
            .document
            .as_ref()
            .context("Workflow has no valid data")?;
        let procedures = tree::get_at_path(document, path)
            .and_then(Value::as_array)
            .context("Selected field is not a procedure list")?;
        if procedures
            .iter()
            .any(|procedure| procedure.get("name").and_then(Value::as_str) == Some(name))
        {
            bail!("A procedure named {name:?} already exists");
        }
        self.remember_workflow();
        let entry = self
            .workflows
            .get_mut(self.workflow_selected)
            .context("No workflow is selected")?;
        let procedures = tree::get_mut_at_path(
            entry
                .document
                .as_mut()
                .context("Workflow has no valid data")?,
            path,
        )
        .and_then(Value::as_array_mut)
        .context("Selected field is not a procedure list")?;
        procedures.push(serde_json::json!({"name": name, "steps": []}));
        refresh_validation(entry);
        self.set_status(format!("Procedure {name:?} added."));
        Ok(())
    }

    pub(super) fn set_workflow_field(
        &mut self,
        path: &[String],
        value: Value,
        status: &str,
    ) -> Result<()> {
        self.remember_workflow();
        let entry = self
            .workflows
            .get_mut(self.workflow_selected)
            .context("No workflow is selected")?;
        let document = entry
            .document
            .as_mut()
            .context("Workflow has no valid data")?;
        *tree::get_mut_at_path(document, path).context("Field no longer exists")? = value;
        refresh_validation(entry);
        self.set_status(status);
        Ok(())
    }

    async fn create_file(&mut self, content: &str) -> Result<()> {
        let name = content.trim();
        let relative_path = Path::new(name);
        if relative_path.as_os_str().is_empty()
            || relative_path.is_absolute()
            || !relative_path
                .components()
                .all(|component| matches!(component, Component::Normal(_)))
            || !matches!(
                Path::new(name)
                    .extension()
                    .and_then(|extension| extension.to_str()),
                Some("js" | "json" | "jsonc")
            )
        {
            bail!("Use a filename with .js, .json, or .jsonc extension");
        }
        let path = self.config.workflows_directory.join(relative_path);
        if path.exists() {
            bail!("File already exists: {}", path.display());
        }
        if let Some(parent) = path.parent() {
            tokio::fs::create_dir_all(parent)
                .await
                .with_context(|| format!("Cannot create directory {}", parent.display()))?;
        }
        tokio::fs::write(&path, "")
            .await
            .with_context(|| format!("Cannot create {}", path.display()))?;
        self.reload_files().await?;
        self.file_selected = self
            .files
            .iter()
            .position(|file| file == &path)
            .unwrap_or(0);
        self.file_scroll = self
            .external_file_rows()
            .iter()
            .position(|row| row.file_index == Some(self.file_selected))
            .unwrap_or(0)
            .saturating_sub(8);
        self.set_status(format!("Created {}", path.display()));
        self.open_selected_file().await
    }

    pub(super) fn commit_template(&mut self, commit: TemplateCommit, value: Value) -> Result<()> {
        let replaced_variant = matches!(&commit, TemplateCommit::ReplaceVariant(_));
        self.remember_workflow();
        let entry = self
            .workflows
            .get_mut(self.workflow_selected)
            .context("No workflow is selected")?;
        let document = entry
            .document
            .as_mut()
            .context("Workflow has no valid data")?;
        let status = match commit {
            TemplateCommit::AppendStep(path) => {
                if !tree::append_at_path(document, &path, value) {
                    bail!("Selected field is no longer an array");
                }
                "Step added. Edit its fields and save the workflow."
            }
            TemplateCommit::ReplaceVariant(path) => {
                *tree::get_mut_at_path(document, &path)
                    .context("Selected field no longer exists")? = value;
                "Variant changed. Review its fields and save."
            }
            TemplateCommit::SetField(path) => {
                *tree::get_mut_at_path(document, &path)
                    .context("Selected field no longer exists")? = value;
                "Field updated. Save to persist the workflow."
            }
            TemplateCommit::SetConfigField(_) => {
                bail!("Config choices must be applied in the config editor")
            }
        };
        refresh_validation(entry);
        if replaced_variant {
            self.collapsed_tree_paths.clear();
        }
        self.set_status(status);
        self.workflow_editing = true;
        Ok(())
    }

    pub(super) fn remember_workflow(&mut self) {
        if let Some(document) = self
            .workflows
            .get(self.workflow_selected)
            .and_then(|entry| entry.document.as_ref())
        {
            self.workflow_undo.push(document.clone());
            if self.workflow_undo.len() > 50 {
                self.workflow_undo.remove(0);
            }
        }
    }

    pub(super) fn undo_workflow_edit(&mut self) {
        let Some(document) = self.workflow_undo.pop() else {
            self.set_status("Nothing to undo.");
            return;
        };
        if let Some(entry) = self.workflows.get_mut(self.workflow_selected) {
            entry.document = Some(document);
            refresh_validation(entry);
        } else {
            self.set_status("No workflow is selected.");
            return;
        }
        let selected = self
            .tree_selected
            .min(self.tree_rows().len().saturating_sub(1));
        self.select_tree_row(selected);
        self.set_status("Last workflow edit undone.");
    }

    pub(super) fn reset_workflow(&mut self, index: usize) -> Result<()> {
        let entry = self
            .workflows
            .get_mut(index)
            .context("No workflow is selected")?;
        if entry.path.is_none() {
            bail!("Only existing workflows can be reset");
        }
        let baseline = entry
            .baseline
            .clone()
            .context("Workflow has no saved state to restore")?;
        entry.document = Some(baseline);
        refresh_validation(entry);
        if index == self.workflow_selected {
            self.workflow_undo.clear();
            self.collapsed_tree_paths.clear();
            self.select_tree_row(self.tree_selected);
        }
        self.set_status("Workflow edits discarded; restored the saved version.");
        Ok(())
    }
}

fn parse_value_for_type(content: &str, current: &Value) -> Result<Value> {
    match current {
        Value::Number(_) => {
            let digits = content.trim().strip_prefix('+').unwrap_or(content.trim());
            let value = digits
                .parse::<u16>()
                .context("Enter a whole number in the supported range")?;
            Ok(Value::Number(value.into()))
        }
        Value::Bool(_) => match content.trim() {
            "true" => Ok(Value::Bool(true)),
            "false" => Ok(Value::Bool(false)),
            _ => bail!("Enter true or false"),
        },
        Value::Null if content.trim().is_empty() => Ok(Value::Null),
        Value::Null | Value::String(_) => Ok(Value::String(content.to_string())),
        Value::Array(_) | Value::Object(_) => {
            bail!("Structured values must be edited with the workflow controls")
        }
    }
}

fn parse_json_object_field(content: &str) -> Result<Value> {
    let trimmed = content.trim();
    let value: Value = if trimmed.is_empty() {
        Value::Object(serde_json::Map::new())
    } else {
        serde_json::from_str(trimmed).context("Enter valid JSON for this field")?
    };
    let Value::Object(object) = &value else {
        bail!("This field expects a JSON object of string key/value pairs");
    };
    if !object.values().all(serde_json::Value::is_string) {
        bail!("Header values must be strings");
    }
    Ok(value)
}

/// Index of the enum choice matching the current value, so the dialog
/// pre-selects the right option.
fn json_choice_selected(choices: &[(&'static str, Value)], value: &Value) -> usize {
    choices
        .iter()
        .position(|(_, choice)| json_choice_matches(choice, value))
        .unwrap_or(0)
}

/// Match a stored enum value to a choice, case-insensitively for strings, so
/// values written with an alias casing (e.g. `"GET"`) still select correctly.
fn json_choice_matches(choice: &Value, value: &Value) -> bool {
    match (choice, value) {
        (Value::String(choice), Value::String(value)) => choice.eq_ignore_ascii_case(value),
        _ => choice == value,
    }
}

fn selected_variant_index(
    templates: &[(&'static str, Value)],
    current_type: Option<&Value>,
) -> usize {
    templates
        .iter()
        .position(|(_, template)| template.get("type") == current_type)
        .unwrap_or(0)
}

pub(super) fn refresh_validation(entry: &mut crate::data::WorkflowEntry) {
    entry.error = entry
        .document
        .as_ref()
        .and_then(|document| {
            serde_json::from_value::<workflow::workflow_data::WorkflowData>(document.clone()).err()
        })
        .map(|error| error.to_string());
    entry.dirty = entry.document.as_ref() != entry.baseline.as_ref();
}
