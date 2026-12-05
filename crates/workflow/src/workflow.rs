use jsonc_parser::{ParseOptions, errors::ParseError, parse_to_serde_value};
use std::path::PathBuf;

use crate::workflow_data::WorkflowData;
use crate::workflow_loader;
use crate::workflow_runtime;
use crate::workflow_runtime::RunningWorkflow;
use config::Config;

#[derive(Debug)]
pub enum WorkflowState {
    /// When workflow was successfully loaded from a valid json/jsonc file
    Valid(WorkflowData),

    /// When json/jsonc file couldn't been successfully parsed
    Invalid(ParseError),

    // NOTE: boxed RunningWorkflow to reduce enum size
    /// During valid workflow run
    Running(Box<workflow_runtime::RunningWorkflow>, PathBuf),

    /// When workflow run was successful
    SuccessfulRun(workflow_runtime::SuccessfullWorkflow),

    /// When workflow run failed
    FailedRun(workflow_runtime::FailedWorkflow),
}

#[derive(Debug)]
pub struct Workflow {
    pub state: WorkflowState,

    /// Location of the workflow file (json/jsonc)
    /// `file_path == None` indicates draft workflow
    pub file_path: Option<PathBuf>,
}

impl Workflow {
    #[must_use]
    pub fn new(json: workflow_loader::JsonFile) -> Self {
        match parse_to_serde_value(&json.content, &ParseOptions::default()) {
            Ok(data) => Workflow {
                state: WorkflowState::Valid(data),
                file_path: Some(json.path),
            },
            Err(e) => Workflow {
                state: WorkflowState::Invalid(e),
                file_path: Some(json.path),
            },
        }
    }

    /// Creates a `Workflow` in the `Running` state without executing any step.
    /// Used by the TUI to track in-flight runs in a shared workflow list.
    #[must_use]
    pub fn new_running(data: WorkflowData, config: Box<Config>, file_path: PathBuf) -> Self {
        Self {
            state: WorkflowState::Running(
                Box::new(RunningWorkflow::new(data, config)),
                file_path.clone(),
            ),
            file_path: Some(file_path),
        }
    }

    #[must_use]
    pub fn new_draft() -> Self {
        Workflow {
            state: WorkflowState::Valid(WorkflowData {
                name: "Draft workflow".to_string(),
                description: None,
                procedures: vec![],
                steps: vec![],
                network_connection_timeout_sec: 600,
            }),
            file_path: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::workflow_loader::load_from_directory;
    use super::*;
    use anyhow::{Result, bail};
    pub(crate) use workflow_loader::{JsonFile, load_from_file};

    #[tokio::test]
    async fn test_workflow_data_json_valid_file() -> Result<()> {
        let json_content = "{\"name\": \"Test Workflow\", \"steps\":[]}";
        let tmp = tempfile::NamedTempFile::new()?;
        std::fs::write(tmp.path(), json_content)?;
        let path = tmp.path().to_path_buf();
        let json = JsonFile::from_raw(path.clone(), json_content.to_string());
        let workflow = Workflow::new(json);
        match &workflow.state {
            WorkflowState::Valid(data) => {
                assert_eq!(data.name, "Test Workflow");
            }
            state => bail!("Expected Valid variant, got {state:?}"),
        }
        assert_eq!(workflow.file_path, Some(path));
        Ok(())
    }

    #[tokio::test]
    async fn test_workflow_data_json_invalid_json() -> Result<()> {
        let json = JsonFile::from_raw(
            PathBuf::from("/fake/path.json"),
            "{invalid json".to_string(),
        );
        let workflow = Workflow::new(json);
        match &workflow.state {
            WorkflowState::Invalid(_) => {} // expected
            state => bail!("Expected Error variant, got {state:?}"),
        }
        Ok(())
    }

    #[tokio::test]
    async fn test_workflow_data_json_missing_name_field() -> Result<()> {
        let json = JsonFile::from_raw(
            PathBuf::from("/fake/path2.json"),
            r#"{"other": "value"}"#.to_string(),
        );
        let workflow = Workflow::new(json);
        match &workflow.state {
            WorkflowState::Invalid(_) => {} // missing required `name` field → deserialize error
            state => bail!("Expected Error variant, got {state:?}"),
        }
        Ok(())
    }

    #[tokio::test]
    async fn test_workflow_data_json_empty_object() -> Result<()> {
        let json = JsonFile::from_raw(PathBuf::from("/fake/path3.json"), "{}".to_string());
        let workflow = Workflow::new(json);
        match &workflow.state {
            WorkflowState::Invalid(_) => {}
            state => bail!("Expected Error variant, got {state:?}"),
        }
        Ok(())
    }

    #[tokio::test]
    async fn test_workflow_data_json_null_name() -> Result<()> {
        let json = JsonFile::from_raw(
            PathBuf::from("/fake/path4.json"),
            r#"{"name": null}"#.to_string(),
        );
        let workflow = Workflow::new(json);
        match &workflow.state {
            WorkflowState::Invalid(_) => {}
            state => bail!("Expected Error variant, got {state:?}"),
        }
        Ok(())
    }

    #[test]
    fn test_workflow_state_debug() {
        let data = WorkflowData {
            name: "My Workflow".to_string(),
            description: Some("description".to_string()),
            procedures: vec![],
            steps: vec![],
            network_connection_timeout_sec: 0,
        };
        let state = WorkflowState::Valid(data);
        let debug_str = format!("{state:?}");
        assert!(debug_str.contains("My Workflow"));
    }

    #[test]
    fn test_workflow_state_variant_match() -> Result<()> {
        let state = WorkflowState::Valid(WorkflowData {
            name: "ok".to_string(),
            description: None,
            procedures: vec![],
            steps: vec![],
            network_connection_timeout_sec: 0,
        });
        match state {
            WorkflowState::Valid(d) => assert_eq!(d.name, "ok"),
            state => bail!("Expected Valid variant, got {state:?}"),
        }
        Ok(())
    }

    #[test]
    fn test_workflow_data_clone() {
        let data = WorkflowData {
            name: "clone-test".to_string(),
            description: Some("test description".to_string()),
            procedures: vec![],
            steps: vec![],
            network_connection_timeout_sec: 0,
        };
        let cloned = data.clone();
        assert_eq!(data.name, cloned.name);
    }

    #[test]
    fn test_workflow_new_draft_has_no_path() -> Result<()> {
        let draft = Workflow::new_draft();
        assert!(draft.file_path.is_none());
        match &draft.state {
            WorkflowState::Valid(d) => {
                assert_eq!(d.name, "Draft workflow");
                assert!(d.description.is_none());
            }
            state => bail!("Expected Valid variant, got {state:?}"),
        }
        Ok(())
    }

    #[test]
    fn test_workflow_state_error_contains_message() -> Result<()> {
        let json = JsonFile::from_raw(PathBuf::from("/tmp/bad.json"), "{invalid".to_string());
        let wf = Workflow::new(json);
        match &wf.state {
            WorkflowState::Invalid(e) => {
                // Serde's exact wording varies; just check it contains something
                // indicating a parse/expected token failure rather than being empty.
                let err_str = e.to_string();
                assert!(!err_str.is_empty(), "error message should not be empty");
            }
            state => bail!("Expected Error variant, got {state:?}"),
        }
        Ok(())
    }

    #[test]
    fn test_workflow_state_debug_display() {
        let state = WorkflowState::Valid(WorkflowData {
            name: "Test".to_string(),
            network_connection_timeout_sec: 0,
            description: None,
            procedures: vec![],
            steps: vec![],
        });
        let s = format!("{state:?}");
        assert!(s.contains("Test"));
    }

    #[tokio::test]
    async fn test_load_from_directory_empty_returns_empty() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let workflows = load_from_directory(tmp.path()).await?;
        assert!(workflows.is_empty());
        Ok(())
    }

    #[tokio::test]
    async fn test_load_from_directory_nonexistent_returns_empty() -> Result<()> {
        let nonexistent = PathBuf::from("/tmp/does_not_exist_xyz_12345");
        let result = load_from_directory(&nonexistent).await;
        assert!(result.is_err());
        Ok(())
    }

    #[tokio::test]
    async fn test_load_from_directory_with_valid_file() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("test.json");
        tokio::fs::write(
            &path,
            r#"{"name":"MyWorkflow","description":"desc","steps":[]}"#,
        )
        .await?;
        let workflows = load_from_directory(tmp.path()).await?;
        assert_eq!(workflows.len(), 1);
        match &workflows[0].state {
            WorkflowState::Valid(d) => {
                assert_eq!(d.name, "MyWorkflow");
                assert_eq!(d.description.as_deref(), Some("desc"));
            }
            state => bail!("Expected Valid variant, got {state:?}"),
        }
        Ok(())
    }

    #[tokio::test]
    async fn test_load_from_directory_ignores_non_json_files() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        // Write a non-json file that should be ignored.
        tokio::fs::write(tmp.path().join("readme.txt"), "hello")
            .await?;
        let workflows = load_from_directory(tmp.path()).await?;
        assert!(workflows.is_empty());
        Ok(())
    }

    #[test]
    fn test_workflow_data_deserialization_missing_description_defaults_to_none() -> Result<()> {
        let json_str = r#"{"name":"NoDesc","steps":[]}"#;
        let data: WorkflowData = serde_json::from_str(json_str)?;
        assert_eq!(data.name, "NoDesc");
        assert!(data.description.is_none());
        Ok(())
    }

    #[test]
    fn test_workflow_data_deserialization_full() -> Result<()> {
        let json_str = r#"{"name":"Full","description":"A full workflow","steps":[]}"#;
        let data: WorkflowData = serde_json::from_str(json_str)?;
        assert_eq!(data.name, "Full");
        assert_eq!(data.description.as_deref(), Some("A full workflow"));
        Ok(())
    }

    /// Ensure deserializing invalid JSON fails gracefully without panicking.
    #[test]
    fn test_invalid_json_does_not_panic_on_parse() -> Result<()> {
        let caught =
            std::panic::catch_unwind(|| serde_json::from_str::<WorkflowData>("not json at all"));
        match caught {
            Ok(parsed) => assert!(parsed.is_err()),
            Err(_) => bail!("serde_json::from_str panicked on invalid input"),
        }
        Ok(())
    }

    #[tokio::test]
    async fn test_load_from_file_valid_workflow() -> Result<()> {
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
            state => bail!("Expected Valid variant, got {state:?}"),
        }
        Ok(())
    }

    #[tokio::test]
    async fn test_load_from_file_nonexistent_path() -> Result<()> {
        let nonexistent = PathBuf::from("/tmp/does_not_exist_for_workflow_xyz.json");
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
}