mod agent_runner;
mod condition_runner;
mod context_runner;
mod iteration_runner;
mod misc_runner;
mod page_action_runner;
mod procedure_runner;
mod progress;
mod step_runner;
mod system_action_runner;

pub use progress::{ProgressPathSegment, StepProgress, WorkflowUpdate};

use anyhow::{Context as _, Result, bail};
use scopeguard::defer;
use std::mem;
use std::ops::ControlFlow;
#[cfg(test)]
use std::path::Path;
use tokio::sync::Mutex;

use crate::context;
use crate::workflow::{Workflow, WorkflowState};
use crate::workflow_data::{WorkflowData, step};
use browser::Browser;
use config::Config;

pub struct RunningWorkflow {
    pub data: WorkflowData,
    config: Box<Config>,
    pub(crate) browser: Mutex<Browser>,
    pub(crate) logger: Mutex<utils::logger::CliLogger>,
    pub(crate) context: Mutex<context::WorkflowContext>,
}

impl std::fmt::Debug for RunningWorkflow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RunningWorkflow")
            .field("data", &self.data)
            .finish_non_exhaustive()
    }
}

impl RunningWorkflow {
    pub(crate) fn new(data: WorkflowData, config: Box<Config>) -> Self {
        Self::new_with_logging(data, config, false)
    }

    fn new_with_logging(data: WorkflowData, config: Box<Config>, silent: bool) -> Self {
        let browser = Mutex::new(Browser::new(&config.browser));
        let logger = if silent {
            utils::logger::CliLogger::silent()
        } else {
            utils::logger::CliLogger::default()
        };

        Self {
            data,
            config,
            browser,
            logger: Mutex::new(logger),
            context: Mutex::new(super::context::WorkflowContext::new()),
        }
    }
}

#[derive(Debug)]
pub struct SuccessfullWorkflow {
    pub data: WorkflowData,
}

#[derive(Debug)]
pub struct FailedWorkflow {
    pub data: WorkflowData,
    pub error: anyhow::Error,
}

impl Workflow {
    /// # Errors
    /// This function returns an error if the workflow fails to run.
    pub async fn run(&mut self, config: Box<Config>) -> Result<()> {
        self.run_with_updates_mode(config, &mut |_| std::ops::ControlFlow::Continue(()), false)
            .await
    }

    /// Runs a workflow without writing logger output to the terminal.
    ///
    /// # Errors
    /// This function returns an error if the workflow fails to run.
    pub async fn run_with_updates_quiet(
        &mut self,
        config: Box<Config>,
        on_update: &mut impl FnMut(WorkflowUpdate) -> std::ops::ControlFlow<()>,
    ) -> Result<()> {
        self.run_with_updates_mode(config, on_update, true).await
    }

    async fn run_with_updates_mode(
        &mut self,
        config: Box<Config>,
        on_update: &mut impl FnMut(WorkflowUpdate) -> std::ops::ControlFlow<()>,
        quiet: bool,
    ) -> Result<()> {
        defer! {
            if !quiet {
                utils::logger::CliLogger::default().reset();
            }
        }

        let get_running_state = |data: &mut WorkflowData| -> Result<WorkflowState> {
            let workflow_file_path = self
                .file_path
                .as_ref()
                .context("Cannot run a draft workflow")?;

            Ok(WorkflowState::Running(
                Box::new(RunningWorkflow::new_with_logging(
                    mem::take(data),
                    config,
                    quiet,
                )),
                workflow_file_path.clone(),
            ))
        };

        self.state = match &mut self.state {
            WorkflowState::SuccessfulRun(run) => get_running_state(&mut run.data)?,
            WorkflowState::FailedRun(run) => get_running_state(&mut run.data)?,
            WorkflowState::Valid(data) => get_running_state(data)?,
            WorkflowState::Running(..) => bail!("Workflow is already running"),
            WorkflowState::Invalid(error) => bail!("Cannot run invalid Workflow: {error}"),
        };

        if let WorkflowState::Running(running_workflow, workflow_file_path) = &mut self.state {
            if running_workflow.data.steps.is_empty() {
                bail!("Workflow has no steps");
            }

            running_workflow.logger.lock().await.info(&format!(
                "Running workflow: \"{}\"",
                running_workflow.data.name
            ));

            if running_workflow.data.network_connection_timeout_sec > 0 {
                log::info!("Awaiting network connection...");
                utils::network::check_network_connection(
                    running_workflow.data.network_connection_timeout_sec,
                )
                .await?;
            }

            let mut tracking = |update: WorkflowUpdate| on_update(update);
            let result = running_workflow
                .run_steps(
                    &running_workflow.data.steps,
                    workflow_file_path,
                    &[],
                    &mut tracking,
                )
                .await;
            if matches!(&result, Ok(ControlFlow::Break(()))) {
                // Interrupted by the caller: leave the state as `Running`.
                return Ok(());
            }
            match result {
                Ok(ControlFlow::Continue(())) => {
                    self.state = WorkflowState::SuccessfulRun(SuccessfullWorkflow {
                        data: mem::take(&mut running_workflow.data),
                    });
                }
                Ok(ControlFlow::Break(())) => {}
                Err(error) => {
                    self.state = WorkflowState::FailedRun(FailedWorkflow {
                        data: mem::take(&mut running_workflow.data),
                        error,
                    });
                }
            }
        } else {
            bail!("Workflow failed to start");
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::JsonFile;
    use crate::load_from_file;
    use crate::workflow::{Workflow, WorkflowState};

    fn default_config() -> Config {
        Config::default()
    }

    /// Build a workflow whose state is Error (invalid JSON).
    fn workflow_with_error_state() -> Workflow {
        Workflow::new(JsonFile::from_raw(
            std::path::PathBuf::from("/tmp/invalid-for-run-test.json"),
            "{invalid json".to_string(),
        ))
    }

    #[tokio::test]
    async fn test_run_draft_workflow_bails() -> Result<()> {
        let mut draft = Workflow::new_draft();
        let result = draft.run(Box::new(default_config())).await;
        assert!(result.is_err());
        assert!(
            result
                .err()
                .map(|error| error.to_string())
                .is_some_and(|message| message.contains("Cannot run a draft workflow"))
        );
        Ok(())
    }

    #[tokio::test]
    async fn test_run_invalid_state_bails() -> Result<()> {
        let mut workflow = workflow_with_error_state();
        assert!(matches!(workflow.state, WorkflowState::Invalid(_)));
        let result = workflow.run(Box::new(default_config())).await;
        assert!(result.is_err());
        assert!(
            result
                .err()
                .map(|error| error.to_string())
                .is_some_and(|message| message.contains("Cannot run invalid Workflow"))
        );
        Ok(())
    }

    #[tokio::test]
    async fn test_run_steps_empty_returns_ok() {
        let runner = RunningWorkflow::new(
            WorkflowData {
                name: "Test".to_string(),
                description: None,
                procedures: vec![],
                steps: vec![],
                network_connection_timeout_sec: 0,
            },
            Box::new(default_config()),
        );
        let result = runner
            .run_steps(&[], Path::new("/tmp/test.json"), &[], &mut |_| {
                ControlFlow::Continue(())
            })
            .await;
        assert!(result.is_ok());
    }

    #[tokio::test]
    async fn test_nested_procedure_steps_emit_progress_updates() {
        let runner = RunningWorkflow::new(
            WorkflowData {
                name: "Nested progress".to_string(),
                description: None,
                procedures: vec![crate::workflow_data::WorkflowProcedure {
                    name: "inner".to_string(),
                    steps: vec![step::WorkflowStepType::Wait(step::WaitStep { duration: 0 })],
                }],
                steps: vec![],
                network_connection_timeout_sec: 0,
            },
            Box::new(default_config()),
        );
        let steps = vec![step::WorkflowStepType::RunProcedure(
            step::RunProcedureStep {
                procedure: "inner".to_string(),
            },
        )];
        let mut updates = Vec::new();
        let result = runner
            .run_steps(&steps, Path::new("/tmp/nested.json"), &[], &mut |update| {
                updates.push(update);
                ControlFlow::Continue(())
            })
            .await;

        assert!(result.is_ok());
        assert_eq!(updates.len(), 6);
        assert!(matches!(
            &updates[0].progress,
            StepProgress::StepStarted { index: 0 }
        ));
        assert_eq!(
            updates[1].path,
            vec![
                ProgressPathSegment::Step { index: 0 },
                ProgressPathSegment::Procedure {
                    name: "inner".to_string()
                }
            ]
        );
        assert_eq!(updates[1].progress, StepProgress::GroupStarted);
        assert!(matches!(&updates[2].step, step::WorkflowStepType::Wait(_)));
        assert_eq!(
            updates[2].path.last(),
            Some(&ProgressPathSegment::Step { index: 0 })
        );
        assert_eq!(
            updates[3].progress,
            StepProgress::StepCompleted { index: 0 }
        );
        assert_eq!(updates[4].progress, StepProgress::GroupCompleted);
        assert_eq!(
            updates[5].progress,
            StepProgress::StepCompleted { index: 0 }
        );
    }

    #[tokio::test]
    async fn test_nested_iteration_updates_include_current_context() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let data_path = directory.path().join("items.json");
        let workflow_path = directory.path().join("workflow.json");
        tokio::fs::write(&data_path, r#"[{"name":"Ada"}]"#).await?;

        let runner = RunningWorkflow::new(
            WorkflowData {
                name: "Iteration context".to_string(),
                description: None,
                procedures: vec![],
                steps: vec![],
                network_connection_timeout_sec: 0,
            },
            Box::new(default_config()),
        );
        let steps = vec![step::WorkflowStepType::ForEach(step::ForEachStep {
            context_name: "item".to_string(),
            items: step::iteration::IterationItems::File(step::iteration::FileIterator {
                source_file: data_path,
            }),
            order: step::iteration::IterationOrder::Default,
            preserve_context: false,
            steps: vec![step::WorkflowStepType::Wait(step::WaitStep { duration: 0 })],
            on_error: None,
        })];
        let mut updates = Vec::new();
        let result = runner
            .run_steps(&steps, &workflow_path, &[], &mut |update| {
                updates.push(update);
                ControlFlow::Continue(())
            })
            .await;

        assert!(result.is_ok());
        assert_eq!(updates.len(), 6);
        assert_eq!(updates[1].context["item"]["name"], "Ada");
        assert_eq!(updates[2].context["item"]["name"], "Ada");
        assert!(updates[1].path.iter().any(|segment| matches!(
            segment,
            ProgressPathSegment::Iteration {
                index: 0,
                total: 1,
                context_name
            } if context_name == "item"
        )));
        Ok(())
    }

    #[tokio::test]
    async fn condition_progress_identifies_the_selected_branch() {
        let runner = RunningWorkflow::new(
            WorkflowData {
                name: "Condition progress".to_string(),
                description: None,
                procedures: vec![],
                steps: vec![],
                network_connection_timeout_sec: 0,
            },
            Box::new(default_config()),
        );
        let steps = vec![step::WorkflowStepType::Condition(step::ConditionStep {
            condition: step::Condition::Truthy(step::condition::TruthyCondition {
                value: "enabled".into(),
            }),
            then: vec![step::WorkflowStepType::Wait(step::WaitStep { duration: 0 })],
            else_: vec![],
        })];
        let mut updates = Vec::new();
        let result = runner
            .run_steps(
                &steps,
                Path::new("/tmp/condition.json"),
                &[],
                &mut |update| {
                    updates.push(update);
                    ControlFlow::Continue(())
                },
            )
            .await;

        assert!(result.is_ok());
        assert_eq!(updates.len(), 6);
        assert!(updates[1].path.iter().any(|segment| matches!(
            segment,
            ProgressPathSegment::ConditionBranch { then_branch: true }
        )));
        assert_eq!(updates[1].progress, StepProgress::GroupStarted);
        assert_eq!(updates[4].progress, StepProgress::GroupCompleted);
    }

    #[tokio::test]
    async fn failed_steps_emit_their_path_and_error() {
        let runner = RunningWorkflow::new(
            WorkflowData {
                name: "Failed step".to_string(),
                description: None,
                procedures: vec![],
                steps: vec![],
                network_connection_timeout_sec: 0,
            },
            Box::new(default_config()),
        );
        let steps = vec![step::WorkflowStepType::Abort(step::AbortStep {
            message: "stop here".into(),
        })];
        let mut updates = Vec::new();
        let result = runner
            .run_steps(
                &steps,
                Path::new("/tmp/failed-step.json"),
                &[],
                &mut |update| {
                    updates.push(update);
                    ControlFlow::Continue(())
                },
            )
            .await;

        assert!(result.is_err());
        assert!(matches!(
            &updates[1].progress,
            StepProgress::StepFailed { index: 0, error } if error.contains("stop here")
        ));
        assert_eq!(
            updates[1].path,
            vec![ProgressPathSegment::Step { index: 0 }]
        );
    }

    #[tokio::test]
    async fn test_run_steps_with_navigate_attempts_browser_interaction() -> Result<()> {
        // Test that workflow.run() with a navigate step attempts browser interaction
        let tmp = tempfile::tempdir()?;
        let wf_path = tmp.path().join("navigate.json");
        std::fs::write(
            &wf_path,
            r#"{"name":"Test","steps":[{"type":"page-action","action":{"type":"navigate","url":"about:blank"}}]}"#,
        )?;

        let config = Box::new(config::Config {
            browser: config::BrowserConfig {
                headless: true,
                ..Default::default()
            },
            ..Default::default()
        });
        let mut workflow = load_from_file(&wf_path).await?;
        let result = workflow.run(config).await;
        // The only acceptable failure is browser-related (no Chrome in CI)
        if let Err(e) = result {
            let err_str = e.to_string();
            assert!(
                err_str.contains("Chrome")
                    || err_str.contains("chromium")
                    || err_str.contains("DevTools")
                    || err_str.contains("browser"),
                "Unexpected error: {err_str}"
            );
        }
        Ok(())
    }
}
