use anyhow::{Context, Result, bail};
use jsonc_parser::{ParseOptions, parse_to_serde_value};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub(crate) struct WorkflowEntry {
    pub(crate) path: Option<PathBuf>,
    pub(crate) document: Option<Value>,
    pub(crate) baseline: Option<Value>,
    pub(crate) error: Option<String>,
    pub(crate) dirty: bool,
}

impl WorkflowEntry {
    pub(crate) fn name(&self) -> &str {
        self.document
            .as_ref()
            .and_then(|value| value.get("name"))
            .and_then(Value::as_str)
            .or_else(|| {
                self.path
                    .as_ref()
                    .and_then(|path| path.file_name())
                    .and_then(|name| name.to_str())
            })
            .unwrap_or("Invalid workflow")
    }

    pub(crate) fn draft() -> Self {
        let document = json!({
            "name": "New workflow",
            "description": null,
            "procedures": [],
            "steps": [],
            "networkConnectionTimeout": 600
        });
        Self {
            path: None,
            document: Some(document.clone()),
            baseline: Some(document),
            error: None,
            dirty: false,
        }
    }
}

pub(crate) async fn load_workflows(directory: &Path) -> Result<Vec<WorkflowEntry>> {
    tokio::fs::create_dir_all(directory)
        .await
        .with_context(|| format!("Cannot create workflows directory {}", directory.display()))?;
    let mut read_dir = tokio::fs::read_dir(directory)
        .await
        .with_context(|| format!("Cannot read workflows directory {}", directory.display()))?;
    let mut paths = Vec::new();
    while let Some(entry) = read_dir.next_entry().await? {
        let path = entry.path();
        if entry.file_type().await?.is_file()
            && matches!(
                path.extension().and_then(|extension| extension.to_str()),
                Some("json" | "jsonc")
            )
        {
            paths.push(path);
        }
    }
    paths.sort();

    let mut workflows = Vec::with_capacity(paths.len());
    for path in paths {
        let content = match tokio::fs::read_to_string(&path).await {
            Ok(content) => content,
            Err(error) => {
                workflows.push(WorkflowEntry {
                    path: Some(path),
                    document: None,
                    baseline: None,
                    error: Some(format!("Cannot read file: {error}")),
                    dirty: false,
                });
                continue;
            }
        };
        let parsed = parse_to_serde_value::<Value>(&content, &ParseOptions::default());
        match parsed {
            Ok(mut document) => {
                let parsed_workflow = serde_json::from_value::<workflow::workflow_data::WorkflowData>(
                    document.clone(),
                );
                let error = parsed_workflow.as_ref().err().map(ToString::to_string);
                if let Ok(workflow_data) = parsed_workflow {
                    let defaults = serde_json::to_value(workflow_data)?;
                    fill_missing_fields(&mut document, &defaults);
                }
                workflows.push(WorkflowEntry {
                    path: Some(path),
                    baseline: Some(document.clone()),
                    document: Some(document),
                    error,
                    dirty: false,
                });
            }
            Err(error) => workflows.push(WorkflowEntry {
                path: Some(path),
                document: None,
                baseline: None,
                error: Some(error.to_string()),
                dirty: false,
            }),
        }
    }
    Ok(workflows)
}

pub(crate) async fn save_workflow(directory: &Path, entry: &mut WorkflowEntry) -> Result<PathBuf> {
    let document = entry
        .document
        .as_ref()
        .context("Workflow document cannot be edited until its JSON is valid")?;
    let data: workflow::workflow_data::WorkflowData = serde_json::from_value(document.clone())
        .context("Workflow fields are invalid; fix the highlighted workflow before saving")?;
    if data.name.trim().is_empty() {
        bail!("Workflow name cannot be empty");
    }
    let path = if let Some(path) = entry.path.clone() {
        path
    } else {
        directory.join(format!("{}.json", slugify(&data.name)))
    };
    if path.exists() && entry.path.as_deref() != Some(path.as_path()) {
        bail!("A workflow file already exists at {}", path.display());
    }
    let content = serde_json::to_string_pretty(document)?;
    tokio::fs::write(&path, format!("{content}\n"))
        .await
        .with_context(|| format!("Cannot write workflow file {}", path.display()))?;
    entry.path = Some(path.clone());
    entry.error = None;
    entry.dirty = false;
    entry.baseline.clone_from(&entry.document);
    Ok(path)
}

pub(crate) async fn load_external_files(directory: &Path) -> Result<Vec<PathBuf>> {
    tokio::fs::create_dir_all(directory)
        .await
        .with_context(|| format!("Cannot create workflows directory {}", directory.display()))?;
    let mut files = Vec::new();
    let mut pending = vec![directory.to_path_buf()];
    while let Some(current) = pending.pop() {
        let mut read_dir = tokio::fs::read_dir(current).await?;
        while let Some(entry) = read_dir.next_entry().await? {
            let path = entry.path();
            let file_type = entry.file_type().await?;
            if file_type.is_dir() {
                pending.push(path);
            } else if file_type.is_file()
                && matches!(
                    path.extension().and_then(|extension| extension.to_str()),
                    Some("js" | "json" | "jsonc")
                )
            {
                files.push(path);
            }
        }
    }
    files.sort();
    Ok(files)
}

fn fill_missing_fields(document: &mut Value, defaults: &Value) {
    match (document, defaults) {
        (Value::Object(document), Value::Object(defaults)) => {
            for (key, default) in defaults {
                if let Some(value) = document.get_mut(key) {
                    fill_missing_fields(value, default);
                } else {
                    document.insert(key.clone(), default.clone());
                }
            }
        }
        (Value::Array(document), Value::Array(defaults)) => {
            for (value, default) in document.iter_mut().zip(defaults) {
                fill_missing_fields(value, default);
            }
        }
        _ => {}
    }
}

fn slugify(name: &str) -> String {
    let slug = name
        .trim()
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || character == '-' || character == '_' {
                character.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect::<String>()
        .trim_matches('-')
        .to_string();
    if slug.is_empty() {
        "workflow".to_string()
    } else {
        slug
    }
}

#[cfg(test)]
mod tests {
    use super::{WorkflowEntry, load_external_files, load_workflows, save_workflow};
    use serde_json::{Value, json};

    #[tokio::test]
    async fn save_draft_creates_named_workflow_and_reloads() -> anyhow::Result<()> {
        let directory = tempfile::tempdir()?;
        let mut workflow = WorkflowEntry::draft();
        workflow.document = Some(json!({
            "name":"My workflow",
            "steps":[],
            "vendorExtension":{"enabled":true}
        }));
        let path = save_workflow(directory.path(), &mut workflow).await?;
        assert_eq!(
            path.file_name().and_then(|name| name.to_str()),
            Some("my-workflow.json")
        );
        let loaded = load_workflows(directory.path()).await?;
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].name(), "My workflow");
        assert_eq!(
            loaded[0]
                .document
                .as_ref()
                .and_then(|value| value.get("vendorExtension")),
            Some(&json!({"enabled":true}))
        );
        Ok(())
    }

    #[tokio::test]
    async fn discovers_external_files_in_nested_workflow_folders() -> anyhow::Result<()> {
        let directory = tempfile::tempdir()?;
        let scripts = directory.path().join("scripts");
        tokio::fs::create_dir(&scripts).await?;
        tokio::fs::write(scripts.join("evaluate.js"), "return 1;").await?;
        tokio::fs::write(scripts.join("ignore.txt"), "not editable").await?;

        let files = load_external_files(directory.path()).await?;
        assert_eq!(files, vec![scripts.join("evaluate.js")]);
        Ok(())
    }

    #[tokio::test]
    async fn loaded_workflows_include_optional_fields_and_model_defaults() -> anyhow::Result<()> {
        let directory = tempfile::tempdir()?;
        tokio::fs::write(
            directory.path().join("minimal.json"),
            r#"{"name":"Minimal","steps":[{"type":"agent","task":"do it"}]}"#,
        )
        .await?;

        let loaded = load_workflows(directory.path()).await?;
        let document = loaded[0]
            .document
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("Workflow document should load"))?;
        assert_eq!(document["description"], Value::Null);
        assert_eq!(document["procedures"], json!([]));
        assert_eq!(document["steps"][0]["maxSteps"], 64);
        assert_eq!(document["steps"][0]["historyOutput"], Value::Null);
        assert_eq!(document["steps"][0]["promptMode"], "standard");
        Ok(())
    }
}
