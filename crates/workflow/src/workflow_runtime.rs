mod agent_runner;
mod condition_runner;
mod context_runner;
mod iteration_runner;
mod misc_runner;
mod page_action_runner;
mod procedure_runner;
mod system_action_runner;

use anyhow::{Context as _, Result, bail};
use scopeguard::defer;
use std::mem;
use std::ops::ControlFlow;
use std::path::Path;
use tokio::sync::Mutex;

use crate::context;
use crate::workflow::{Workflow, WorkflowState};
use crate::workflow_data::{WorkflowData, step};
use browser::Browser;
use config::Config;

/// Step progress update emitted while a workflow runs
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepProgress {
    StepStarted { index: usize },
    StepCompleted { index: usize },
}

#[derive(Debug, Clone, PartialEq)]
pub struct WorkflowUpdate {
    pub progress: StepProgress,
    pub step_label: String,
    pub context: serde_json::Value,
}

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

    async fn run_steps(
        &self,
        steps: &[step::WorkflowStepType],
        workflow_file_path: &Path,
        on_step: &mut impl FnMut(WorkflowUpdate) -> ControlFlow<()>,
    ) -> Result<ControlFlow<()>> {
        for (index, step) in steps.iter().enumerate() {
            let step_label = step_label(step);
            if on_step(WorkflowUpdate {
                progress: StepProgress::StepStarted { index },
                step_label: step_label.clone(),
                context: self.context_snapshot().await,
            })
            .is_break()
            {
                return Ok(ControlFlow::Break(()));
            }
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
                    self.check_condition(condition_step, workflow_file_path, on_step)
                        .await?
                }
                step::WorkflowStepType::ForEach(for_each_step) => {
                    self.iterate_over_each(for_each_step, workflow_file_path, on_step)
                        .await?
                }
                step::WorkflowStepType::RunProcedure(run_procedure_step) => {
                    self.run_procedure(run_procedure_step, workflow_file_path, on_step)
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
            if result.is_break() {
                return Ok(ControlFlow::Break(()));
            }
            if on_step(WorkflowUpdate {
                progress: StepProgress::StepCompleted { index },
                step_label,
                context: self.context_snapshot().await,
            })
            .is_break()
            {
                return Ok(ControlFlow::Break(()));
            }
        }

        Ok(ControlFlow::Continue(()))
    }

    async fn context_snapshot(&self) -> serde_json::Value {
        self.context.lock().await.snapshot()
    }
}

//TODO: belongs to the TUI crate
fn step_label(step: &step::WorkflowStepType) -> String {
    match step {
        step::WorkflowStepType::PageAction(action) => {
            let action = match &action.action {
                step::PageAction::Navigate(_) => "navigate",
                step::PageAction::Input(_) => "input",
                step::PageAction::Click(_) => "click",
                step::PageAction::Evaluate(_) => "evaluate",
            };
            format!("page action · {action}")
        }
        step::WorkflowStepType::Agent(_) => "agent".to_string(),
        step::WorkflowStepType::SystemAction(action) => {
            let action = match &action.action {
                step::SystemAction::Notify(_) => "notify",
                step::SystemAction::OpenUrl(_) => "open URL",
            };
            format!("system action · {action}")
        }
        step::WorkflowStepType::Condition(_) => "condition".to_string(),
        step::WorkflowStepType::ForEach(_) => "for-each".to_string(),
        step::WorkflowStepType::RunProcedure(procedure) => {
            format!("procedure · {}", procedure.procedure)
        }
        step::WorkflowStepType::UpdateContext(_) => "update context".to_string(),
        step::WorkflowStepType::Wait(_) => "wait".to_string(),
        step::WorkflowStepType::Abort(_) => "abort".to_string(),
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

            //TODO: this doesn't seem to be used anymore
            let mut tracking = |update: WorkflowUpdate| on_update(update);
            let result = running_workflow
                .run_steps(
                    &running_workflow.data.steps,
                    workflow_file_path,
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
    async fn test_run_draft_workflow_bails() {
        let mut draft = Workflow::new_draft();
        let result = draft.run(Box::new(default_config())).await;
        assert!(result.is_err());
        assert!(
            result
                .unwrap_err()
                .to_string()
                .contains("Cannot run a draft workflow")
        );
    }

    #[tokio::test]
    async fn test_run_invalid_state_bails() {
        let mut workflow = workflow_with_error_state();
        assert!(matches!(workflow.state, WorkflowState::Invalid(_)));
        let result = workflow.run(Box::new(default_config())).await;
        assert!(result.is_err());
        assert!(
            result
                .unwrap_err()
                .to_string()
                .contains("Cannot run invalid Workflow")
        );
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
            .run_steps(&Vec::new(), Path::new("/tmp/test.json"), &mut |_| {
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
            .run_steps(&steps, Path::new("/tmp/nested.json"), &mut |update| {
                updates.push((update.step_label, update.progress));
                ControlFlow::Continue(())
            })
            .await;

        assert!(result.is_ok());
        assert_eq!(updates.len(), 4);
        assert_eq!(updates[0].0, "procedure · inner");
        assert_eq!(updates[1].0, "wait");
        assert_eq!(updates[2].0, "wait");
        assert_eq!(updates[3].0, "procedure · inner");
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
        let mut contexts = Vec::new();
        let result = runner
            .run_steps(&steps, &workflow_path, &mut |update| {
                contexts.push(update.context);
                ControlFlow::Continue(())
            })
            .await;

        assert!(result.is_ok());
        assert_eq!(contexts.len(), 4);
        assert_eq!(contexts[1]["item"]["name"], "Ada");
        assert_eq!(contexts[2]["item"]["name"], "Ada");
        Ok(())
    }

    #[tokio::test]
    async fn test_run_steps_with_navigate_attempts_browser_interaction() {
        // Test that workflow.run() with a navigate step attempts browser interaction
        let tmp = tempfile::tempdir().unwrap();
        let wf_path = tmp.path().join("navigate.json");
        std::fs::write(
            &wf_path,
            r#"{"name":"Test","steps":[{"type":"page-action","action":{"type":"navigate","url":"about:blank"}}]}"#,
        )
        .unwrap();

        let config = Box::new(config::Config {
            browser: config::BrowserConfig {
                headless: true,
                ..Default::default()
            },
            ..Default::default()
        });
        let mut workflow = load_from_file(&wf_path).await.unwrap();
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
    }
}
