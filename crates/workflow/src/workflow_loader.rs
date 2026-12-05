use anyhow::{Context as _, Result, anyhow, bail};
use std::path::{Path, PathBuf};

use crate::workflow::{Workflow, WorkflowState};

pub struct JsonFile {
    pub path: PathBuf,
    pub content: String,
}

/// Accepts also jsonc files
impl JsonFile {
    async fn new(path: &Path) -> Result<Self> {
        if !path.exists() {
            bail!("File does not exist: \"{}\"", path.display());
        }
        if !path.is_file() {
            bail!("Given path doesn't point to a file: \"{}\"", path.display());
        }

        let extension = path.extension().and_then(|ext| ext.to_str());
        if extension == Some("json") || extension == Some("jsonc") {
            let content = tokio::fs::read_to_string(path).await?;
            return Ok(Self {
                path: path.to_path_buf(),
                content,
            });
        }

        Err(anyhow!("Wrong file extension: \"{}\"", path.display()))
    }

    #[must_use]
    pub fn from_raw(path: PathBuf, content: String) -> Self {
        Self { path, content }
    }
}

/// # Errors
/// This function will return an error if the file does not exist or is not a valid json file.
pub async fn load_from_file(workflow_file: &Path) -> Result<Workflow> {
    let json = JsonFile::new(workflow_file).await?;
    Ok(Workflow::new(json))
}

pub async fn load_by_name_or_path(
    workflow_name_or_path: &str,
    config: &config::Config,
) -> Result<Workflow> {
    let possible_path = PathBuf::from(workflow_name_or_path);
    if possible_path.exists() && possible_path.is_file() {
        return load_from_file(&possible_path)
            .await
            .context("Couldn't load workflow from file");
    }

    // Load all workflows from config.workflowsDirectory and find the one with matching name
    let directory_workflows = load_from_directory(&config.workflows_directory).await?;
    let matching_workflow = directory_workflows.into_iter().find(|workflow| {
        matches!(
            &workflow.state,
            WorkflowState::Valid(data) if data.name.eq_ignore_ascii_case(workflow_name_or_path)
        )
    });

    if let Some(matching) = matching_workflow {
        Ok(matching)
    } else {
        let mut workflow_names = load_from_directory(&config.workflows_directory)
            .await?
            .iter()
            .filter_map(|workflow| {
                if let WorkflowState::Valid(data) = &workflow.state {
                    Some(format!("- {}", data.name.clone()))
                } else {
                    None
                }
            })
            .collect::<Vec<String>>()
            .join("\n");

        if workflow_names.is_empty() {
            workflow_names = String::from("No workflows found");
        }

        bail!(
            "No workflow found matching name \"{workflow_name_or_path}\"\nAvailable workflows:\n{workflow_names}"
        )
    }
}

/// # Errors
/// This function will return an error if the directory does not exist or is not a directory.
pub async fn load_from_directory(workflows_directory: &Path) -> Result<Vec<Workflow>> {
    if workflows_directory.exists() && !workflows_directory.is_dir() {
        bail!(
            "Workflows path exists but is not a directory: \"{}\"",
            workflows_directory.display()
        );
    }

    let json_files = utils::json::read_json_files(workflows_directory).await?;
    let mut workflows = Vec::with_capacity(json_files.len());
    for entry in &json_files {
        match JsonFile::new(&entry.path()).await {
            Ok(json) => workflows.push(Workflow::new(json)),
            Err(e) => log::error!(
                "Error loading workflow from file: \"{}\": {}",
                entry.path().display(),
                e
            ),
        }
    }
    Ok(workflows)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workflow::WorkflowState;

    #[tokio::test]
    async fn test_load_from_directory_with_valid_json_file() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let workflow_path = tmp.path().join("test.json");
        tokio::fs::write(
            &workflow_path,
            r#"{"name": "Test Workflow", "description": "A test", "steps":[]}"#,
        )
        .await?;
        let workflows = load_from_directory(tmp.path()).await?;
        assert_eq!(workflows.len(), 1);
        match &workflows[0].state {
            WorkflowState::Valid(data) => {
                assert_eq!(data.name, "Test Workflow");
                assert_eq!(data.description.as_deref(), Some("A test"));
            }
            _ => bail!("Expected Valid variant"),
        }
        Ok(())
    }

    #[tokio::test]
    async fn test_load_from_directory_ignores_non_json_files() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        tokio::fs::write(tmp.path().join("readme.txt"), "hello")
            .await?;
        tokio::fs::write(tmp.path().join("config.yaml"), "key: value")
            .await?;
        let workflows = load_from_directory(tmp.path()).await?;
        assert!(workflows.is_empty());
        Ok(())
    }

    #[tokio::test]
    async fn test_load_from_directory_with_invalid_json_reports_error() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        tokio::fs::write(tmp.path().join("bad.json"), "{invalid json!!!")
            .await?;
        let workflows = load_from_directory(tmp.path()).await?;
        assert_eq!(workflows.len(), 1);
        match &workflows[0].state {
            WorkflowState::Invalid(_) => {} // expected
            _ => bail!("Expected Error variant"),
        }
        Ok(())
    }

    #[tokio::test]
    async fn test_load_from_directory_nonexistent_returns_empty() -> Result<()> {
        let nonexistent = PathBuf::from("/tmp/nonexistent_dir_for_tests_xyz");
        let result = load_from_directory(&nonexistent).await;
        assert!(result.is_err());
        assert!(
            result
                .err()
                .map(|error| error.to_string())
                .is_some_and(|message| message.contains("directory does not exist"))
        );
        Ok(())
    }

    #[tokio::test]
    async fn test_load_from_directory_path_is_file_not_dir() -> Result<()> {
        let tmp = tempfile::NamedTempFile::new()?;
        let result = load_from_directory(tmp.path()).await;
        assert!(result.is_err());
        assert!(
            result
                .err()
                .map(|error| error.to_string())
                .is_some_and(|message| {
                    message.contains("Workflows path exists but is not a directory")
                })
        );
        Ok(())
    }

    #[tokio::test]
    async fn test_load_from_directory_nested_dirs_only_scans_top_level() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let subdir = tmp.path().join("subdir");
        tokio::fs::create_dir(&subdir).await?;
        tokio::fs::write(
            subdir.join("nested.json"),
            r#"{"name": "Nested","steps":[]}"#,
        )
        .await?;
        // Only top-level files should be loaded, not nested ones.
        tokio::fs::write(tmp.path().join("top.json"), r#"{"name": "Top","steps":[]}"#)
            .await?;
        let workflows = load_from_directory(tmp.path()).await?;
        assert_eq!(workflows.len(), 1);
        match &workflows[0].state {
            WorkflowState::Valid(data) => assert_eq!(data.name, "Top"),
            _ => bail!("Expected Valid variant"),
        }
        Ok(())
    }

    #[test]
    fn test_workflow_data_json_from_raw() {
        let json = JsonFile::from_raw(
            PathBuf::from("/tmp/raw-test.json"),
            "{\"name\": \"Raw\"}".to_string(),
        );
        assert_eq!(json.path, PathBuf::from("/tmp/raw-test.json"));
        assert_eq!(json.content, "{\"name\": \"Raw\"}");
    }

    #[tokio::test]
    async fn test_load_from_file_with_valid_workflow() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("workflow.json");
        tokio::fs::write(
            &path,
            r#"{"name":"FromFile","description":"desc","steps":[]}"#,
        )
        .await?;
        let workflow = load_from_file(&path).await?;
        assert!(workflow.file_path.is_some());
        match &workflow.state {
            WorkflowState::Valid(data) => {
                assert_eq!(data.name, "FromFile");
                assert_eq!(data.description.as_deref(), Some("desc"));
            }
            _ => bail!("Expected Valid variant"),
        }
        Ok(())
    }

    #[tokio::test]
    async fn test_load_from_file_with_invalid_json() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("bad.json");
        tokio::fs::write(&path, "{invalid json!!!").await?;
        let workflow = load_from_file(&path).await?;
        assert!(matches!(workflow.state, WorkflowState::Invalid(_)));
        Ok(())
    }

    #[tokio::test]
    async fn test_load_from_file_with_nonexistent_path() -> Result<()> {
        let nonexistent = PathBuf::from("/tmp/does_not_exist_for_loader_xyz.json");
        let result = load_from_file(&nonexistent).await;
        assert!(result.is_err());
        assert!(
            result
                .err()
                .map(|error| error.to_string())
                .is_some_and(|message| message.contains("File does not exist"))
        );
        Ok(())
    }

    #[tokio::test]
    async fn test_load_from_file_wrong_extension() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("workflow.txt");
        tokio::fs::write(&path, r#"{"name":"WrongExt"}"#)
            .await?;
        let result = load_from_file(&path).await;
        assert!(result.is_err());
        assert!(
            result
                .err()
                .map(|error| error.to_string())
                .is_some_and(|message| message.contains("Wrong file extension"))
        );
        Ok(())
    }
}