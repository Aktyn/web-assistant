use super::{
    App,
    dialog::{ConfirmAction, Dialog, TemplateCommit, TextCommit, TextInputKind},
    editor,
};
use crate::tree;
use anyhow::{Context, Result, bail};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use std::sync::atomic::Ordering;

impl App {
    pub(super) async fn handle_key(&mut self, key: KeyEvent) -> Result<bool> {
        self.process_run_events();
        if self.dialog.is_some() {
            self.handle_dialog_key(key).await?;
            return Ok(false);
        }
        if self.open_file.is_some() {
            return self.handle_file_key(key).await;
        }
        if key.code == KeyCode::Char('q') {
            return Ok(true);
        }
        if key.code == KeyCode::Char('w') {
            self.reload_workflows().await?;
            self.screen = super::Screen::Workflows;
            self.set_status("Workflow list.");
            return Ok(false);
        }
        if key.code == KeyCode::Char('f') {
            self.screen = super::Screen::Files;
            self.reload_files().await?;
            self.set_status("External files: JavaScript and JSON/JSONC data.");
            return Ok(false);
        }
        if key.code == KeyCode::Char('m') {
            self.screen = super::Screen::Monitor;
            return Ok(false);
        }
        if key.code == KeyCode::Char('g') {
            self.screen = super::Screen::Config;
            self.set_status("Config editor. Changes are saved with Ctrl+S.");
            return Ok(false);
        }
        match self.screen {
            super::Screen::Workflows => self.handle_workflow_key(key).await?,
            super::Screen::Files => self.handle_files_key(key).await?,
            super::Screen::Monitor => self.handle_monitor_key(key).await?,
            super::Screen::Config => self.handle_config_key(key).await?,
        }
        Ok(false)
    }

    async fn handle_dialog_key(&mut self, key: KeyEvent) -> Result<()> {
        let Some(dialog) = self.dialog.take() else {
            return Ok(());
        };
        match dialog {
            Dialog::Text {
                title,
                editor,
                commit,
                input_kind,
            } => {
                self.handle_text_dialog(title, editor, commit, input_kind, key)
                    .await?;
            }
            Dialog::ChooseTemplate {
                templates,
                selected,
                commit,
                title,
            } => {
                if key.code == KeyCode::Esc {
                    self.set_status("Selection cancelled.");
                    return Ok(());
                }
                if key.code == KeyCode::Enter {
                    if let Some((_, value)) = templates.get(selected) {
                        match commit {
                            TemplateCommit::SetConfigField(path) => {
                                self.commit_config_template(
                                    TemplateCommit::SetConfigField(path),
                                    value.clone(),
                                )?;
                            }
                            commit => self.commit_template(commit, value.clone())?,
                        }
                    }
                    return Ok(());
                }
                let selected = match key.code {
                    KeyCode::Up | KeyCode::Char('k') => selected.saturating_sub(1),
                    KeyCode::Down | KeyCode::Char('j') => {
                        (selected + 1).min(templates.len().saturating_sub(1))
                    }
                    _ => selected,
                };
                self.dialog = Some(Dialog::ChooseTemplate {
                    title,
                    templates,
                    selected,
                    commit,
                });
            }
            Dialog::Confirm { message, action } => match key.code {
                KeyCode::Esc | KeyCode::Char('n') => {
                    self.set_status("Cancelled.");
                    return Ok(());
                }
                KeyCode::Char('y') | KeyCode::Enter => {
                    self.apply_confirm(action).await?;
                    return Ok(());
                }
                _ => self.dialog = Some(Dialog::Confirm { message, action }),
            },
        }
        Ok(())
    }

    async fn handle_text_dialog(
        &mut self,
        title: String,
        mut editor: editor::TextArea,
        commit: TextCommit,
        input_kind: TextInputKind,
        key: KeyEvent,
    ) -> Result<()> {
        if key.code == KeyCode::Esc {
            self.set_status("Edit cancelled.");
            return Ok(());
        }
        let accept = (key.modifiers.contains(KeyModifiers::CONTROL)
            && matches!(key.code, KeyCode::Enter | KeyCode::Char('s')))
            || (input_kind == TextInputKind::Number
                && key.code == KeyCode::Enter
                && !key.modifiers.contains(KeyModifiers::CONTROL));
        if accept {
            if let Err(error) = self.commit_text(commit.clone(), editor.value()).await {
                self.set_error(format!("{error:#}"));
                self.dialog = Some(Dialog::Text {
                    title,
                    editor,
                    commit,
                    input_kind,
                });
            }
            return Ok(());
        }
        if self.reset_config_editor(&mut editor, &commit, key)? {
            self.dialog = Some(Dialog::Text {
                title,
                editor,
                commit,
                input_kind,
            });
            return Ok(());
        }
        edit_key(&mut editor, key, input_kind);
        self.dialog = Some(Dialog::Text {
            title,
            editor,
            commit,
            input_kind,
        });
        Ok(())
    }

    fn reset_config_editor(
        &mut self,
        editor: &mut editor::TextArea,
        commit: &TextCommit,
        key: KeyEvent,
    ) -> Result<bool> {
        if !key.modifiers.contains(KeyModifiers::CONTROL)
            || key.code != KeyCode::Char('r')
            || !matches!(commit, TextCommit::ConfigDocument)
        {
            return Ok(false);
        }
        *editor = editor::TextArea::new(&serde_json::to_string_pretty(&config::Config::default())?);
        self.set_status("Raw editor reset to default config. Save to persist it.");
        Ok(true)
    }

    async fn apply_confirm(&mut self, action: ConfirmAction) -> Result<()> {
        match action {
            ConfirmAction::DeleteWorkflow(index) => {
                let path = self
                    .workflows
                    .get(index)
                    .and_then(|entry| entry.path.as_ref())
                    .context("Draft workflows cannot be deleted from disk")?
                    .clone();
                tokio::fs::remove_file(&path)
                    .await
                    .with_context(|| format!("Cannot delete {}", path.display()))?;
                self.workflow_selected = index.saturating_sub(1);
                self.reload_workflows().await?;
                self.set_status(format!("Deleted {}", path.display()));
            }
            ConfirmAction::DiscardDraft(index) => {
                if self
                    .workflows
                    .get(index)
                    .is_some_and(|entry| entry.path.is_none())
                {
                    self.workflows.remove(index);
                    self.workflow_selected = index.saturating_sub(1);
                    self.workflow_editing = false;
                    self.set_status("Draft discarded.");
                }
            }
            ConfirmAction::ResetWorkflow(index) => self.reset_workflow(index)?,
            ConfirmAction::RemoveArrayItem(path) => {
                self.remember_workflow();
                let entry = self
                    .workflows
                    .get_mut(self.workflow_selected)
                    .context("No workflow is selected")?;
                if !tree::remove_array_item_at_path(
                    entry
                        .document
                        .as_mut()
                        .context("Workflow has no valid data")?,
                    &path,
                ) {
                    bail!("Could not remove selected workflow field");
                }
                super::edit::refresh_validation(entry);
                self.collapsed_tree_paths.clear();
                self.select_tree_row(self.tree_selected.saturating_sub(1));
                self.set_status("Workflow item removed. Save to persist the workflow.");
            }
            ConfirmAction::DeleteFile(index) => {
                let path = self
                    .files
                    .get(index)
                    .context("No file is selected")?
                    .clone();
                tokio::fs::remove_file(&path)
                    .await
                    .with_context(|| format!("Cannot delete {}", path.display()))?;
                self.file_selected = index.saturating_sub(1);
                self.reload_files().await?;
                self.reload_workflows().await?;
                self.set_status(format!("Deleted {}", path.display()));
            }
            ConfirmAction::DiscardFile => {
                self.open_file = None;
                self.refresh_file_preview().await?;
                self.set_status("Closed file without saving.");
            }
            ConfirmAction::ResetConfig => self.reset_config().await?,
        }
        Ok(())
    }

    async fn handle_workflow_key(&mut self, key: KeyEvent) -> Result<()> {
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('s') {
            if let Err(error) = self.save_workflow().await {
                self.set_error(format!("{error:#}"));
            }
            return Ok(());
        }
        if self.handle_workflow_edit_shortcut(key) {
            return Ok(());
        }
        match key.code {
            KeyCode::Up if self.workflow_editing && key.modifiers.contains(KeyModifiers::ALT) => {
                self.move_selected_array_item(-1)?;
            }
            KeyCode::Down if self.workflow_editing && key.modifiers.contains(KeyModifiers::ALT) => {
                self.move_selected_array_item(1)?;
            }
            KeyCode::Up | KeyCode::Char('k') if self.workflow_editing => {
                self.select_tree_row(self.tree_selected.saturating_sub(1));
                self.show_selected_field_hint();
            }
            KeyCode::Down | KeyCode::Char('j') if self.workflow_editing => {
                self.select_tree_row(self.tree_selected.saturating_add(1));
                self.show_selected_field_hint();
            }
            KeyCode::Up | KeyCode::Char('k') => self.select_workflow(-1),
            KeyCode::Down | KeyCode::Char('j') => self.select_workflow(1),
            KeyCode::Char('n') if !self.workflow_editing => {
                self.workflows.push(crate::data::WorkflowEntry::draft());
                self.workflow_selected = self.workflows.len().saturating_sub(1);
                self.workflow_editing = true;
                self.workflow_undo.clear();
                self.collapsed_tree_paths.clear();
                self.tree_selected = self
                    .tree_rows()
                    .iter()
                    .position(|row| row.path.len() == 1 && row.path[0] == "name")
                    .unwrap_or(0);
                self.tree_scroll = 0;
                self.set_status("Draft created. Edit fields, then Ctrl+S to save.");
            }
            KeyCode::Char('u') if self.workflow_editing => self.undo_workflow_edit(),
            KeyCode::Char('e') if self.workflow_editing => self.edit_selected_node(),
            KeyCode::Char('e') => {
                if !self.is_selected_workflow_invalid() {
                    self.workflow_editing = true;
                    self.tree_selected = 0;
                    self.tree_scroll = 0;
                    self.set_status("Workflow field editor. Select a field, then press e.");
                }
            }
            KeyCode::Esc if self.workflow_editing => {
                self.workflow_editing = false;
                self.collapsed_tree_paths.clear();
                self.set_status("Workflow view.");
            }
            KeyCode::Char('a') if self.workflow_editing => self.add_to_selected_node()?,
            KeyCode::Char('t') if self.workflow_editing => self.change_selected_variant(),
            KeyCode::Char('d') if self.workflow_editing => {
                self.delete_selected_workflow_item()?;
            }
            KeyCode::Char('d') => {
                if let Some(entry) = self.workflows.get(self.workflow_selected) {
                    if entry.path.is_none() {
                        self.dialog = Some(Dialog::Confirm {
                            message: format!("Discard draft {}?", entry.name()),
                            action: ConfirmAction::DiscardDraft(self.workflow_selected),
                        });
                    } else {
                        self.dialog = Some(Dialog::Confirm {
                            message: format!("Delete workflow {}?", entry.name()),
                            action: ConfirmAction::DeleteWorkflow(self.workflow_selected),
                        });
                    }
                }
            }
            KeyCode::Char('s') => {
                if let Err(error) = self.save_workflow().await {
                    self.set_error(format!("{error:#}"));
                }
            }
            KeyCode::Char('r') => {
                if let Err(error) = self.start_run().await {
                    self.set_error(format!("{error:#}"));
                }
            }
            _ => {}
        }
        self.workflow_scroll = self.workflow_selected.saturating_sub(8);
        Ok(())
    }

    fn handle_workflow_edit_shortcut(&mut self, key: KeyEvent) -> bool {
        if !self.workflow_editing {
            return false;
        }
        match key.code {
            KeyCode::Char('c') => {
                self.toggle_selected_collapse();
                true
            }
            KeyCode::Char('R') => {
                if self.can_reset_workflow()
                    && let Some(entry) = self.workflows.get(self.workflow_selected)
                {
                    self.dialog = Some(Dialog::Confirm {
                        message: format!("Discard all edits to {}?", entry.name()),
                        action: ConfirmAction::ResetWorkflow(self.workflow_selected),
                    });
                }
                true
            }
            _ => false,
        }
    }

    fn select_workflow(&mut self, offset: isize) {
        self.workflow_selected = self
            .workflow_selected
            .checked_add_signed(offset)
            .unwrap_or(0)
            .min(self.workflows.len().saturating_sub(1));
        self.tree_selected = 0;
        self.tree_scroll = 0;
        self.workflow_undo.clear();
        self.collapsed_tree_paths.clear();
    }

    fn delete_selected_workflow_item(&mut self) -> Result<()> {
        let rows = self.tree_rows();
        let Some(row) = rows.get(self.tree_selected).cloned() else {
            return Ok(());
        };
        let (is_optional, is_array_item) = {
            let document = self
                .workflows
                .get(self.workflow_selected)
                .and_then(|entry| entry.document.as_ref())
                .context("Workflow has no valid data")?;
            (
                tree::optional_field(&row.path, document),
                tree::is_array_item(&row.path, document),
            )
        };
        if is_optional {
            self.set_workflow_field(
                &row.path,
                serde_json::Value::Null,
                "Optional field set to null.",
            )?;
        } else if is_array_item {
            self.dialog = Some(Dialog::Confirm {
                message: format!("Remove workflow item {}?", row.label),
                action: ConfirmAction::RemoveArrayItem(row.path.clone()),
            });
        } else {
            self.set_status(
                "Workflow fields cannot be removed. Optional fields can be set to null.",
            );
        }
        Ok(())
    }

    async fn handle_files_key(&mut self, key: KeyEvent) -> Result<()> {
        let previous_selection = self.file_selected;
        match key.code {
            KeyCode::Up | KeyCode::Char('k') => self.move_file_selection(-1),
            KeyCode::Down | KeyCode::Char('j') => self.move_file_selection(1),
            KeyCode::Char('e') => {
                if let Err(error) = self.open_selected_file().await {
                    self.set_error(format!("{error:#}"));
                }
            }
            KeyCode::Char('n') => self.show_text_dialog(
                "Create file · path under workflows (scripts/task.js / data.json)",
                "data.json",
                TextCommit::NewFile,
            ),
            KeyCode::Char('d') => {
                if let Some(path) = self.files.get(self.file_selected) {
                    self.dialog = Some(Dialog::Confirm {
                        message: format!("Delete external file {}?", path.display()),
                        action: ConfirmAction::DeleteFile(self.file_selected),
                    });
                }
            }
            _ => {}
        }
        let selected_row = self
            .external_file_rows()
            .iter()
            .position(|row| row.file_index == Some(self.file_selected))
            .unwrap_or(0);
        self.file_scroll = selected_row.saturating_sub(8);
        if self.file_selected != previous_selection {
            self.refresh_file_preview().await?;
        }
        Ok(())
    }

    fn move_file_selection(&mut self, offset: isize) {
        let file_indexes = self
            .external_file_rows()
            .iter()
            .filter_map(|row| row.file_index)
            .collect::<Vec<_>>();
        let Some(position) = file_indexes
            .iter()
            .position(|index| *index == self.file_selected)
        else {
            return;
        };
        let selected = position
            .checked_add_signed(offset)
            .unwrap_or(0)
            .min(file_indexes.len().saturating_sub(1));
        self.file_selected = file_indexes[selected];
    }

    async fn handle_monitor_key(&mut self, key: KeyEvent) -> Result<()> {
        use super::MonitorFocus;

        match key.code {
            KeyCode::Char('r') => {
                if self.run.as_ref().is_some_and(|run| run.state == "Running") {
                    self.set_status("A workflow is already running.");
                } else if let Err(error) = self.start_run().await {
                    self.set_error(format!("{error:#}"));
                }
            }
            KeyCode::Char('x') => {
                if let Some(stop) = &self.run_stop {
                    stop.store(true, Ordering::Relaxed);
                    if let Some(run) = &mut self.run {
                        run.state = "Stopping…".to_string();
                    }
                    self.set_status(
                        "Stop requested; execution stops at the current step boundary.",
                    );
                }
            }
            KeyCode::Tab => {
                self.monitor_focus = match self.monitor_focus {
                    MonitorFocus::Progress => MonitorFocus::Details,
                    MonitorFocus::Details => MonitorFocus::Context,
                    MonitorFocus::Context => MonitorFocus::Progress,
                };
                self.set_status(match self.monitor_focus {
                    MonitorFocus::Progress => "Progress history focused; use ↑/↓ to select items.",
                    MonitorFocus::Details => "Selected step details focused; use ↑/↓ to scroll.",
                    MonitorFocus::Context => {
                        "Selected context snapshot focused; use ↑/↓ to scroll."
                    }
                });
            }
            KeyCode::Up | KeyCode::Char('k') => match self.monitor_focus {
                MonitorFocus::Progress => self.move_progress_selection(-1),
                MonitorFocus::Details => {
                    self.detail_scroll = self.detail_scroll.saturating_sub(1);
                }
                MonitorFocus::Context => {
                    self.context_scroll = self.context_scroll.saturating_sub(1);
                }
            },
            KeyCode::Down | KeyCode::Char('j') => match self.monitor_focus {
                MonitorFocus::Progress => self.move_progress_selection(1),
                MonitorFocus::Details => {
                    self.detail_scroll = self.detail_scroll.saturating_add(1);
                }
                MonitorFocus::Context => {
                    self.context_scroll = self.context_scroll.saturating_add(1);
                }
            },
            KeyCode::Char('c') | KeyCode::Enter
                if self.monitor_focus == MonitorFocus::Progress
                    && !self.toggle_progress_collapse() =>
            {
                self.set_status("Selected progress item has no collapsible children.");
            }
            _ => {}
        }
        Ok(())
    }

    async fn handle_file_key(&mut self, key: KeyEvent) -> Result<bool> {
        if key.modifiers.contains(KeyModifiers::CONTROL)
            && matches!(key.code, KeyCode::Char('s') | KeyCode::Enter)
        {
            if let Err(error) = self.save_open_file().await {
                self.set_error(format!("{error:#}"));
            }
            return Ok(false);
        }
        if key.code == KeyCode::Esc {
            if self.open_file.as_ref().is_some_and(|file| file.dirty) {
                self.dialog = Some(Dialog::Confirm {
                    message: "Discard unsaved file changes?".to_string(),
                    action: ConfirmAction::DiscardFile,
                });
            } else {
                self.open_file = None;
                self.set_status("File editor closed.");
            }
            return Ok(false);
        }
        if key.code == KeyCode::F(1) {
            if let Err(error) = self.format_json_file() {
                self.set_error(format!("{error:#}"));
            }
            return Ok(false);
        }
        let Some(file) = &mut self.open_file else {
            return Ok(false);
        };
        // Cursor movement only; the view scroll is synced at render time in
        // `overlay::draw_file_editor` (which knows the real viewport height).
        if edit_key(&mut file.editor, key, TextInputKind::Text) {
            file.dirty = true;
        }
        Ok(false)
    }
}

fn edit_key(editor: &mut editor::TextArea, key: KeyEvent, input_kind: TextInputKind) -> bool {
    match key.code {
        KeyCode::Char(character)
            if !key.modifiers.contains(KeyModifiers::CONTROL)
                && (input_kind == TextInputKind::Text
                    || character.is_ascii_digit()
                    || matches!(character, '+' | '-' | '.')) =>
        {
            editor.insert(character);
            true
        }
        KeyCode::Enter if input_kind == TextInputKind::Text => {
            editor.insert('\n');
            true
        }
        KeyCode::Backspace => {
            editor.backspace();
            true
        }
        KeyCode::Delete => {
            editor.delete();
            true
        }
        KeyCode::Left => {
            editor.left();
            false
        }
        KeyCode::Right => {
            editor.right();
            false
        }
        KeyCode::Up => {
            editor.up();
            false
        }
        KeyCode::Down => {
            editor.down();
            false
        }
        KeyCode::PageUp => {
            editor.page_up();
            false
        }
        KeyCode::PageDown => {
            editor.page_down();
            false
        }
        KeyCode::Home => {
            editor.home();
            false
        }
        KeyCode::End => {
            editor.end();
            false
        }
        _ => false,
    }
}
