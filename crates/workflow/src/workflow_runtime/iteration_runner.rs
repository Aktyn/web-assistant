use anyhow::{Result, anyhow};
use rand::seq::SliceRandom;
use std::ops::ControlFlow;
use std::path::Path;

use super::{ProgressPathSegment, StepProgress, step};
use crate::workflow_data::step::iteration::{IterationOrder, get_iteration_items};

struct IterationExecution<'a> {
    index: usize,
    total_items: usize,
    step: &'a step::ForEachStep,
    workflow_file_path: &'a Path,
    execution_path: &'a [ProgressPathSegment],
    parent_step: &'a step::WorkflowStepType,
}

impl super::RunningWorkflow {
    pub(super) async fn iterate_over_each(
        &self,
        for_each_step: &step::ForEachStep,
        workflow_file_path: &Path,
        execution_path: &[ProgressPathSegment],
        on_step: &mut impl FnMut(super::WorkflowUpdate) -> ControlFlow<()>,
    ) -> Result<ControlFlow<()>> {
        let mut items = get_iteration_items(&for_each_step.items, workflow_file_path).await?;

        if items.is_empty() {
            return Err(anyhow!("No items found to iterate over"));
        }

        let total_items = items.len();
        let parent_step = step::WorkflowStepType::ForEach(for_each_step.clone());

        match for_each_step.order {
            IterationOrder::Default => {}
            IterationOrder::Reversed => {
                items.reverse();
            }
            IterationOrder::Random => {
                let mut rng = rand::rng();
                items.shuffle(&mut rng);
            }
        }

        for (index, item) in items.into_iter().enumerate() {
            let result = self
                .run_iteration(
                    IterationExecution {
                        index,
                        total_items,
                        step: for_each_step,
                        workflow_file_path,
                        execution_path,
                        parent_step: &parent_step,
                    },
                    item,
                    on_step,
                )
                .await?;
            if result.is_break() {
                return Ok(ControlFlow::Break(()));
            }
        }

        Ok(ControlFlow::Continue(()))
    }

    async fn run_iteration(
        &self,
        execution: IterationExecution<'_>,
        item: Box<dyn super::context::WorkflowContextItem>,
        on_step: &mut impl FnMut(super::WorkflowUpdate) -> ControlFlow<()>,
    ) -> Result<ControlFlow<()>> {
        self.logger.lock().await.info(&format!(
            "Starting iteration {} of {}",
            execution.index.saturating_add(1),
            execution.total_items,
        ));
        {
            let mut context = self.context.lock().await;
            if !execution.step.preserve_context && execution.index > 0 {
                context.reset();
            }
            context.set_item(&execution.step.context_name, item);
        }

        let mut iteration_path = execution.execution_path.to_vec();
        iteration_path.push(ProgressPathSegment::Iteration {
            index: execution.index,
            total: execution.total_items,
            context_name: execution.step.context_name.clone(),
        });
        if self
            .notify_group_progress(
                StepProgress::GroupStarted,
                &iteration_path,
                execution.parent_step,
                on_step,
            )
            .await
        {
            return Ok(ControlFlow::Break(()));
        }

        let run_result = Box::pin(self.run_steps(
            &execution.step.steps,
            execution.workflow_file_path,
            &iteration_path,
            on_step,
        ))
        .await;
        match run_result {
            Ok(ControlFlow::Break(())) => return Ok(ControlFlow::Break(())),
            Ok(ControlFlow::Continue(())) => {}
            Err(error) => {
                if let Some(steps_on_error) = &execution.step.on_error {
                    if self
                        .run_error_steps(
                            steps_on_error,
                            execution.workflow_file_path,
                            &iteration_path,
                            execution.parent_step,
                            on_step,
                        )
                        .await?
                        .is_break()
                    {
                        return Ok(ControlFlow::Break(()));
                    }
                } else {
                    self.logger.lock().await.error(&format!(
                        "Error running iteration {}: {}",
                        execution.index.saturating_add(1),
                        error
                    ));
                }
            }
        }

        if self
            .notify_group_progress(
                StepProgress::GroupCompleted,
                &iteration_path,
                execution.parent_step,
                on_step,
            )
            .await
        {
            return Ok(ControlFlow::Break(()));
        }
        Ok(ControlFlow::Continue(()))
    }

    async fn run_error_steps(
        &self,
        steps: &[step::WorkflowStepType],
        workflow_file_path: &Path,
        iteration_path: &[ProgressPathSegment],
        parent_step: &step::WorkflowStepType,
        on_step: &mut impl FnMut(super::WorkflowUpdate) -> ControlFlow<()>,
    ) -> Result<ControlFlow<()>> {
        let mut error_path = iteration_path.to_vec();
        error_path.push(ProgressPathSegment::OnError);
        if self
            .notify_group_progress(
                StepProgress::GroupStarted,
                &error_path,
                parent_step,
                on_step,
            )
            .await
        {
            return Ok(ControlFlow::Break(()));
        }
        let result =
            Box::pin(self.run_steps(steps, workflow_file_path, &error_path, on_step)).await?;
        if result.is_break() {
            return Ok(result);
        }
        if self
            .notify_group_progress(
                StepProgress::GroupCompleted,
                &error_path,
                parent_step,
                on_step,
            )
            .await
        {
            return Ok(ControlFlow::Break(()));
        }
        Ok(ControlFlow::Continue(()))
    }
}
