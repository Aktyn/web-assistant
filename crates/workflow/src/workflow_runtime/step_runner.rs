use anyhow::Result;
use std::ops::ControlFlow;
use std::path::Path;

use super::{ProgressPathSegment, RunningWorkflow, StepProgress, WorkflowUpdate, step};

impl RunningWorkflow {
    pub(super) async fn run_steps(
        &self,
        steps: &[step::WorkflowStepType],
        workflow_file_path: &Path,
        execution_path: &[ProgressPathSegment],
        on_step: &mut impl FnMut(WorkflowUpdate) -> ControlFlow<()>,
    ) -> Result<ControlFlow<()>> {
        for (index, step) in steps.iter().enumerate() {
            let mut step_path = execution_path.to_vec();
            step_path.push(ProgressPathSegment::Step { index });
            if on_step(WorkflowUpdate {
                progress: StepProgress::StepStarted { index },
                path: step_path.clone(),
                step: step.clone(),
                context: self.context_snapshot().await,
            })
            .is_break()
            {
                return Ok(ControlFlow::Break(()));
            }
            let result = self
                .execute_step(step, workflow_file_path, &step_path, on_step)
                .await;
            let result = match result {
                Ok(result) => result,
                Err(error) => {
                    let _ = on_step(WorkflowUpdate {
                        progress: StepProgress::StepFailed {
                            index,
                            error: format!("{error:#}"),
                        },
                        path: step_path,
                        step: step.clone(),
                        context: self.context_snapshot().await,
                    });
                    return Err(error);
                }
            };
            if result.is_break() {
                return Ok(ControlFlow::Break(()));
            }
            if on_step(WorkflowUpdate {
                progress: StepProgress::StepCompleted { index },
                path: step_path,
                step: step.clone(),
                context: self.context_snapshot().await,
            })
            .is_break()
            {
                return Ok(ControlFlow::Break(()));
            }
        }

        Ok(ControlFlow::Continue(()))
    }

    async fn execute_step(
        &self,
        step: &step::WorkflowStepType,
        workflow_file_path: &Path,
        step_path: &[ProgressPathSegment],
        on_step: &mut impl FnMut(WorkflowUpdate) -> ControlFlow<()>,
    ) -> Result<ControlFlow<()>> {
        let result = match step {
            step::WorkflowStepType::PageAction(page_action_step) => {
                self.browser.lock().await.start().await?;
                self.run_page_action(page_action_step, workflow_file_path)
                    .await?;
                ControlFlow::Continue(())
            }
            step::WorkflowStepType::Agent(agent_step) => {
                self.run_agent(agent_step, workflow_file_path).await?;
                ControlFlow::Continue(())
            }
            step::WorkflowStepType::SystemAction(system_action_step) => {
                self.run_system_action(system_action_step).await?;
                ControlFlow::Continue(())
            }
            step::WorkflowStepType::Condition(condition_step) => {
                self.check_condition(condition_step, workflow_file_path, step_path, on_step)
                    .await?
            }
            step::WorkflowStepType::ForEach(for_each_step) => {
                self.iterate_over_each(for_each_step, workflow_file_path, step_path, on_step)
                    .await?
            }
            step::WorkflowStepType::RunProcedure(run_procedure_step) => {
                self.run_procedure(run_procedure_step, workflow_file_path, step_path, on_step)
                    .await?
            }
            step::WorkflowStepType::UpdateContext(update_context_step) => {
                self.update_context(update_context_step).await?;
                ControlFlow::Continue(())
            }
            step::WorkflowStepType::Wait(wait_step) => {
                self.wait(wait_step).await?;
                ControlFlow::Continue(())
            }
            step::WorkflowStepType::Abort(abort_step) => {
                self.abort_workflow(abort_step).await?;
                ControlFlow::Continue(())
            }
        };
        Ok(result)
    }

    pub(super) async fn notify_group_progress(
        &self,
        progress: StepProgress,
        path: &[ProgressPathSegment],
        step: &step::WorkflowStepType,
        on_step: &mut impl FnMut(WorkflowUpdate) -> ControlFlow<()>,
    ) -> bool {
        on_step(WorkflowUpdate {
            progress,
            path: path.to_vec(),
            step: step.clone(),
            context: self.context_snapshot().await,
        })
        .is_break()
    }

    async fn context_snapshot(&self) -> serde_json::Value {
        self.context.lock().await.snapshot()
    }
}
