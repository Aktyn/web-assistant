use documented::{Documented, DocumentedFields};
use serde::{Deserialize, Serialize};
use strum::{EnumDiscriminants, EnumIter};

use super::WorkflowString;

/// `SystemActionStep` - performs system actions
#[derive(Debug, Serialize, Deserialize, Clone, DocumentedFields, Documented)]
#[documented_fields(default = "Missing documentation", rename_all = "camelCase")]
pub struct SystemActionStep {
    /// Object describing the system action
    /// Contains "type" property (enum)
    /// See specific fields for each type:
    /// "notify" --> `NotifyAction`
    /// "open-url" --> `OpenUrlAction`
    pub action: SystemAction,
}

#[derive(Debug, Deserialize, Serialize, Clone, EnumDiscriminants)]
#[strum_discriminants(derive(EnumIter))]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum SystemAction {
    #[serde(alias = "open-url", rename = "open-url")]
    OpenUrl(OpenUrlAction),
    Notify(NotifyAction),
    #[serde(alias = "run-command", rename = "run-command")]
    RunCommand(RunCommandAction),
    //TODO: REST API calls
}

/// `NotifyAction` - sends system notification
#[derive(Debug, Deserialize, Serialize, Clone, DocumentedFields, Documented)]
#[documented_fields(default = "Missing documentation", rename_all = "camelCase")]
pub struct NotifyAction {
    /// Message to notify
    pub message: WorkflowString,
}

/// `OpenUrlAction` - opens given url in default browser
#[derive(Debug, Deserialize, Serialize, Clone, DocumentedFields, Documented)]
#[documented_fields(default = "Missing documentation", rename_all = "camelCase")]
pub struct OpenUrlAction {
    /// URL to open in default browser
    /// or file to open in default application
    pub url: WorkflowString,
}

/// `RunCommandAction` - runs a command
#[derive(Debug, Deserialize, Serialize, Clone, DocumentedFields, Documented)]
#[documented_fields(default = "Missing documentation", rename_all = "camelCase")]
pub struct RunCommandAction {
    /// Command to run
    pub command: WorkflowString,

    /// Upserts context with the value returned from evaluated code
    /// If not provided, the context will not be created/updated
    /// This context will be set to null in `detached` mode, i.e., unused
    /// Command output will be stored in the context as the following JSON:
    /// ```json
    /// {
    ///     "exit_code": <exit_code>,
    ///     "stdout": <stdout>,
    ///     "stderr": <stderr>
    /// }
    /// ```
    #[serde(default, alias = "contextName", rename = "contextName")]
    pub context_name: Option<String>,

    /// Whether to run the command in detached mode
    /// Command output will not be captured,
    /// therefore given context will be set to null
    pub detached: Option<bool>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_system_action_notify_deserialize() -> anyhow::Result<()> {
        let json = r#"{"type":"notify","message":"Hello world"}"#;
        let action: SystemAction = serde_json::from_str(json)?;
        assert!(matches!(action, SystemAction::Notify(_)));
        Ok(())
    }

    #[test]
    fn test_system_action_open_url_deserialize() -> anyhow::Result<()> {
        let json = r#"{"type":"open-url","url":"https://example.com"}"#;
        let action: SystemAction = serde_json::from_str(json)?;
        assert!(matches!(action, SystemAction::OpenUrl(_)));
        Ok(())
    }

    #[test]
    fn test_system_action_open_url_alias_deserialize() -> anyhow::Result<()> {
        let json = r#"{"type":"open-url","url":"https://example.com"}"#;
        let action: SystemAction = serde_json::from_str(json)?;
        assert!(matches!(action, SystemAction::OpenUrl(_)));
        Ok(())
    }

    #[test]
    fn test_system_action_serialization_roundtrip() -> anyhow::Result<()> {
        let action = SystemAction::Notify(NotifyAction {
            message: WorkflowString::new("Test notification"),
        });
        let json = serde_json::to_string(&action)?;
        let parsed: SystemAction = serde_json::from_str(&json)?;
        match &parsed {
            SystemAction::Notify(n) => {
                assert_eq!(n.message, WorkflowString::new("Test notification"));
            }
            SystemAction::OpenUrl(other) => {
                return Err(anyhow::anyhow!("Expected Notify, got {other:?}"));
            }
            SystemAction::RunCommand(other) => {
                return Err(anyhow::anyhow!("Expected Notify, got {other:?}"));
            }
        }
        Ok(())
    }

    #[test]
    fn test_system_action_step_deserialization() -> anyhow::Result<()> {
        let json = r#"{"action":{"type":"notify","message":"remind me"}}"#;
        let step: SystemActionStep = serde_json::from_str(json)?;
        assert!(matches!(step.action, SystemAction::Notify(_)));
        Ok(())
    }

    #[test]
    fn test_system_action_unknown_type_fails() {
        let json = r#"{"type":"unknown-action","data":"x"}"#;
        let result: Result<SystemAction, _> = serde_json::from_str(json);
        assert!(result.is_err());
    }

    #[test]
    fn test_open_url_action_roundtrip() -> anyhow::Result<()> {
        let action = OpenUrlAction {
            url: WorkflowString::new("https://rust-lang.org"),
        };
        let json = serde_json::to_string(&action)?;
        let parsed: OpenUrlAction = serde_json::from_str(&json)?;
        assert_eq!(parsed.url, WorkflowString::new("https://rust-lang.org"));
        Ok(())
    }

    #[test]
    fn test_notify_action_roundtrip() -> anyhow::Result<()> {
        let action = NotifyAction {
            message: WorkflowString::new("Click here!"),
        };
        let json = serde_json::to_string(&action)?;
        let parsed: NotifyAction = serde_json::from_str(&json)?;
        assert_eq!(parsed.message, WorkflowString::new("Click here!"));
        Ok(())
    }

    #[test]
    fn test_system_action_clone() {
        let action = SystemAction::OpenUrl(OpenUrlAction {
            url: WorkflowString::new("https://example.com"),
        });
        let cloned = action.clone();
        assert!(matches!(cloned, SystemAction::OpenUrl(_)));
    }
}
