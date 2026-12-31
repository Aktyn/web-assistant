mod agent;
pub mod condition;
pub mod context;
mod flow_control;
pub mod iteration;
pub mod page_action;
mod procedure;
pub mod system_action;

use serde::{Deserialize, Serialize};
use strum::{EnumDiscriminants, EnumIter};

pub(crate) use super::WorkflowString;
pub use agent::AgentStep;
pub use condition::{Condition, ConditionStep};
pub use context::UpdateContextStep;
pub use flow_control::{AbortStep, WaitStep};
pub use iteration::ForEachStep;
pub use page_action::{PageAction, PageActionStep};
pub use procedure::RunProcedureStep;
pub use system_action::{SystemAction, SystemActionStep};

#[derive(Debug, Deserialize, Serialize, Clone, EnumDiscriminants)]
#[strum_discriminants(derive(EnumIter))]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum WorkflowStepType {
    #[serde(alias = "page-action", rename = "page-action")]
    PageAction(page_action::PageActionStep),
    Agent(agent::AgentStep),
    #[serde(alias = "system-action", rename = "system-action")]
    SystemAction(system_action::SystemActionStep),

    Condition(condition::ConditionStep),
    #[serde(alias = "for-each", rename = "for-each")]
    ForEach(iteration::ForEachStep),
    #[serde(alias = "run-procedure", rename = "run-procedure")]
    RunProcedure(procedure::RunProcedureStep),

    #[serde(alias = "update-context", rename = "update-context")]
    UpdateContext(context::UpdateContextStep),

    Wait(flow_control::WaitStep),
    Abort(flow_control::AbortStep),
}

#[cfg(test)]
mod tests {
    use super::super::workflow_string::WorkflowString;
    use super::*;
    use anyhow::{Result, bail};

    #[test]
    fn test_navigate_step_serde_roundtrip() -> Result<()> {
        let step = page_action::NavigateAction {
            url: "https://example.com".into(),
        };
        let json = serde_json::to_string(&step)?;
        let parsed: page_action::NavigateAction = serde_json::from_str(&json)?;
        assert_eq!(parsed.url, step.url);
        Ok(())
    }

    #[test]
    fn test_workflow_step_navigate_deserialization() -> Result<()> {
        let json = r#"{"type":"page-action","pageIndex":0,"action":{"type":"navigate","url":"https://example.com"}}"#;
        let step: WorkflowStepType = serde_json::from_str(json)?;
        match step {
            WorkflowStepType::PageAction(page_action_step) => {
                assert_eq!(page_action_step.page_index, 0);
                assert!(matches!(page_action_step.action, PageAction::Navigate(_)));
            }
            step => bail!("Expected PageAction variant, got {step:?}"),
        }
        Ok(())
    }

    #[test]
    fn test_workflow_step_unknown_type_fails() {
        let json = r#"{"type":"unknown","url":"https://example.com"}"#;
        let result: Result<WorkflowStepType, _> = serde_json::from_str(json);
        assert!(result.is_err());
    }

    #[test]
    fn test_workflow_step_missing_type_fails() {
        let json = r#"{"url":"https://example.com"}"#;
        let result: Result<WorkflowStepType, _> = serde_json::from_str(json);
        assert!(result.is_err());
    }

    #[test]
    fn test_step_type_serde_roundtrip() -> Result<()> {
        let step = WorkflowStepType::PageAction(page_action::PageActionStep {
            page_index: 0,
            action: PageAction::Navigate(page_action::NavigateAction {
                url: "https://example.com".into(),
            }),
        });
        let json = serde_json::to_string(&step)?;
        let parsed: WorkflowStepType = serde_json::from_str(&json)?;
        assert!(matches!(parsed, WorkflowStepType::PageAction(_)));
        Ok(())
    }

    #[test]
    fn test_workflow_step_agent_deserialization() -> Result<()> {
        let json = r#"{"type":"agent","task":"do something","maxSteps":8}"#;
        let step: WorkflowStepType = serde_json::from_str(json)?;
        match step {
            WorkflowStepType::Agent(agent_step) => {
                assert_eq!(agent_step.task, WorkflowString::new("do something"));
                assert_eq!(agent_step.max_steps, 8);
            }
            step => bail!("Expected Agent variant, got {step:?}"),
        }
        Ok(())
    }

    #[test]
    fn test_agent_step_default_max_steps() -> Result<()> {
        let json = r#"{"type":"agent","task":"do something"}"#;
        let step: WorkflowStepType = serde_json::from_str(json)?;
        match step {
            WorkflowStepType::Agent(agent_step) => {
                assert_eq!(agent_step.max_steps, 64);
            }
            step => bail!("Expected Agent variant, got {step:?}"),
        }
        Ok(())
    }
}
