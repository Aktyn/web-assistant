use anyhow::Result;
use std::ops::ControlFlow;
use std::path::Path;

use super::{ProgressPathSegment, StepProgress, step};

impl super::RunningWorkflow {
    #[allow(clippy::unused_self)]
    pub(super) async fn run_procedure(
        &self,
        step: &step::RunProcedureStep,
        workflow_file_path: &Path,
        execution_path: &[ProgressPathSegment],
        on_step: &mut impl FnMut(super::WorkflowUpdate) -> ControlFlow<()>,
    ) -> Result<ControlFlow<()>> {
        if let Some(procedure) = self
            .data
            .procedures
            .iter()
            .find(|p| p.name == step.procedure)
        {
            let parent_step = step::WorkflowStepType::RunProcedure(step.clone());
            let mut procedure_path = execution_path.to_vec();
            procedure_path.push(ProgressPathSegment::Procedure {
                name: procedure.name.clone(),
            });
            if self
                .notify_group_progress(
                    StepProgress::GroupStarted,
                    &procedure_path,
                    &parent_step,
                    on_step,
                )
                .await
            {
                return Ok(ControlFlow::Break(()));
            }
            let result = Box::pin(self.run_steps(
                &procedure.steps,
                workflow_file_path,
                &procedure_path,
                on_step,
            ))
            .await?;
            if result.is_break() {
                return Ok(result);
            }
            if self
                .notify_group_progress(
                    StepProgress::GroupCompleted,
                    &procedure_path,
                    &parent_step,
                    on_step,
                )
                .await
            {
                return Ok(ControlFlow::Break(()));
            }
            return Ok(ControlFlow::Continue(()));
        }

        Err(anyhow::anyhow!(
            "Procedure not found: \"{}\"",
            step.procedure
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workflow_data::{WorkflowData, WorkflowProcedure};
    use crate::workflow_runtime::RunningWorkflow;
    use config::Config;

    use anyhow::Result;

    fn default_config() -> Config {
        Config::default()
    }

    fn make_runner_with_procedures(procedures: Vec<WorkflowProcedure>) -> RunningWorkflow {
        RunningWorkflow::new(
            WorkflowData {
                name: "Test".to_string(),
                description: None,
                procedures,
                steps: vec![],
                network_connection_timeout_sec: 0,
            },
            Box::new(default_config()),
        )
    }

    #[tokio::test]
    async fn test_run_procedure_missing_returns_error() -> Result<()> {
        let runner = make_runner_with_procedures(vec![]);
        let step = step::RunProcedureStep {
            procedure: "nonexistent".to_string(),
        };
        let result = runner
            .run_procedure(&step, Path::new("/tmp/test.json"), &[], &mut |_| {
                ControlFlow::Continue(())
            })
            .await;
        assert!(result.is_err());
        let error_text = result.err().map(|error| error.to_string());
        let err = error_text.as_deref();
        assert!(err.is_some_and(|message| message.contains("Procedure not found")));
        assert!(err.is_some_and(|message| message.contains("nonexistent")));
        Ok(())
    }

    #[tokio::test]
    async fn test_run_procedure_empty_name_not_found() -> Result<()> {
        let runner = make_runner_with_procedures(vec![]);
        let step = step::RunProcedureStep {
            procedure: String::new(),
        };
        let result = runner
            .run_procedure(&step, Path::new("/tmp/test.json"), &[], &mut |_| {
                ControlFlow::Continue(())
            })
            .await;
        assert!(result.is_err());
        assert!(
            result
                .err()
                .map(|error| error.to_string())
                .is_some_and(|message| message.contains("Procedure not found"))
        );
        Ok(())
    }

    #[tokio::test]
    async fn test_run_procedure_finds_matching_procedure() {
        let procedure = WorkflowProcedure {
            name: "my_proc".to_string(),
            steps: vec![],
        };
        let runner = make_runner_with_procedures(vec![procedure]);
        let step = step::RunProcedureStep {
            procedure: "my_proc".to_string(),
        };
        // Should succeed (empty steps list) even though we can't exercise browser steps
        let result = runner
            .run_procedure(&step, Path::new("/tmp/test.json"), &[], &mut |_| {
                ControlFlow::Continue(())
            })
            .await;
        assert!(result.is_ok());
    }

    #[tokio::test]
    async fn test_run_procedure_selects_correct_one_of_many() {
        let proc_a = WorkflowProcedure {
            name: "proc_a".to_string(),
            steps: vec![],
        };
        let proc_b = WorkflowProcedure {
            name: "proc_b".to_string(),
            steps: vec![],
        };
        let runner = make_runner_with_procedures(vec![proc_a, proc_b]);

        let step = step::RunProcedureStep {
            procedure: "proc_b".to_string(),
        };
        let result = runner
            .run_procedure(&step, Path::new("/tmp/test.json"), &[], &mut |_| {
                ControlFlow::Continue(())
            })
            .await;
        assert!(result.is_ok());
    }
}
