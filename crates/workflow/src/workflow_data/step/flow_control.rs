use documented::{Documented, DocumentedFields};
use serde::{Deserialize, Serialize};

use super::WorkflowString;

/// `WaitStep` - pauses the workflow for given time
#[derive(Debug, Serialize, Deserialize, Clone, DocumentedFields, Documented)]
#[documented_fields(default = "Missing documentation", rename_all = "camelCase")]
pub struct WaitStep {
    /// Number of milliseconds to wait
    #[serde(default = "u16::default")]
    pub duration: u16,
}

/// `AbortStep` - aborts the workflow with error message
#[derive(Debug, Serialize, Deserialize, Clone, DocumentedFields, Documented)]
#[documented_fields(default = "Missing documentation", rename_all = "camelCase")]
pub struct AbortStep {
    /// Error message to display
    pub message: WorkflowString,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_wait_step_default_duration() -> anyhow::Result<()> {
        let json = r"{}";
        let step: WaitStep = serde_json::from_str(json)?;
        assert_eq!(step.duration, 0);
        Ok(())
    }

    #[test]
    fn test_wait_step_explicit_duration() -> anyhow::Result<()> {
        let json = r#"{"duration":5000}"#;
        let step: WaitStep = serde_json::from_str(json)?;
        assert_eq!(step.duration, 5000);
        Ok(())
    }

    #[test]
    fn test_wait_step_serde_roundtrip() -> anyhow::Result<()> {
        let step = WaitStep { duration: 1000 };
        let json = serde_json::to_string(&step)?;
        let parsed: WaitStep = serde_json::from_str(&json)?;
        assert_eq!(parsed.duration, step.duration);
        Ok(())
    }

    #[test]
    fn test_abort_step_message() -> anyhow::Result<()> {
        let step = AbortStep {
            message: WorkflowString::new("Workflow aborted"),
        };
        let json = serde_json::to_string(&step)?;
        assert!(json.contains("Workflow aborted"));
        Ok(())
    }

    #[test]
    fn test_abort_step_clone() {
        let step = AbortStep {
            message: WorkflowString::new("abort msg"),
        };
        let cloned = step.clone();
        assert_eq!(cloned.message, step.message);
    }

    #[test]
    fn test_wait_step_max_u16() -> anyhow::Result<()> {
        let step = WaitStep { duration: u16::MAX };
        let json = serde_json::to_string(&step)?;
        let parsed: WaitStep = serde_json::from_str(&json)?;
        assert_eq!(parsed.duration, u16::MAX);
        Ok(())
    }
}
