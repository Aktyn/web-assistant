use anyhow::{Context as _, Result};

use crate::data;

use super::edit;

impl super::App {
    pub(crate) fn can_move_selected_item(&self, offset: isize) -> bool {
        let Some(document) = self
            .workflows
            .get(self.workflow_selected)
            .and_then(|entry| entry.document.as_ref())
        else {
            return false;
        };
        let rows = self.tree_rows();
        let Some(row) = rows.get(self.tree_selected) else {
            return false;
        };
        crate::tree::can_move_array_item(&row.path, document, offset)
    }

    pub(super) fn move_selected_array_item(&mut self, offset: isize) -> Result<()> {
        if !self.can_move_selected_item(offset) {
            self.set_status("No adjacent array item in that direction.");
            return Ok(());
        }
        let path = self
            .tree_rows()
            .get(self.tree_selected)
            .context("No workflow field is selected")?
            .path
            .clone();
        self.remember_workflow();
        let entry = self
            .workflows
            .get_mut(self.workflow_selected)
            .context("No workflow is selected")?;
        let document = entry
            .document
            .as_mut()
            .context("Workflow has no valid data")?;
        let moved_path = crate::tree::move_array_item_at_path(document, &path, offset)
            .context("Could not move selected array item")?;
        edit::refresh_validation(entry);
        self.collapsed_tree_paths.clear();
        let selected = self
            .tree_rows()
            .iter()
            .position(|row| row.path == moved_path)
            .unwrap_or(self.tree_selected);
        self.select_tree_row(selected);
        self.set_status("Array item moved. Save to persist the workflow.");
        Ok(())
    }

    pub(super) async fn reload_workflows(&mut self) -> Result<()> {
        self.reload_workflows_preserving(None).await
    }

    pub(super) async fn reload_workflows_after_file_save(
        &mut self,
        saved_path: &std::path::Path,
    ) -> Result<()> {
        self.reload_workflows_preserving(Some(saved_path)).await
    }

    async fn reload_workflows_preserving(
        &mut self,
        replaced_path: Option<&std::path::Path>,
    ) -> Result<()> {
        let selected_entry = self.workflows.get(self.workflow_selected);
        let selected_path = selected_entry.and_then(|entry| entry.path.clone());
        let selected_draft_document = selected_entry
            .filter(|entry| entry.path.is_none())
            .and_then(|entry| entry.document.clone());
        let selected_index = self.workflow_selected;
        let dirty_entries = self
            .workflows
            .iter()
            .filter(|entry| {
                entry.path.is_none()
                    || (entry.dirty
                        && replaced_path.is_none_or(|path| entry.path.as_deref() != Some(path)))
            })
            .cloned()
            .collect::<Vec<_>>();
        let mut workflows = data::load_workflows(&self.config.workflows_directory).await?;
        for dirty in dirty_entries {
            if let Some(path) = &dirty.path {
                if let Some(index) = workflows
                    .iter()
                    .position(|entry| entry.path.as_ref() == Some(path))
                {
                    workflows[index] = dirty;
                } else {
                    workflows.push(dirty);
                }
            } else {
                workflows.push(dirty);
            }
        }
        workflows.sort_by(|left, right| left.path.cmp(&right.path));
        self.workflows = workflows;
        self.workflow_selected = selected_path
            .as_ref()
            .and_then(|path| {
                self.workflows
                    .iter()
                    .position(|entry| entry.path.as_ref() == Some(path))
            })
            .or_else(|| {
                selected_draft_document.as_ref().and_then(|document| {
                    self.workflows.iter().position(|entry| {
                        entry.path.is_none() && entry.document.as_ref() == Some(document)
                    })
                })
            })
            .unwrap_or(selected_index)
            .min(self.workflows.len().saturating_sub(1));
        self.tree_selected = self
            .tree_selected
            .min(self.tree_rows().len().saturating_sub(1));
        self.keep_tree_selection_visible();
        Ok(())
    }
}
