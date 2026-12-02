use super::{App, RunEvent, RunState};
use anyhow::{Context, Result};
use serde_json::Value;
use std::ops::ControlFlow;
use std::sync::{Arc, atomic::Ordering};
use tokio::sync::mpsc;
use workflow::{StepProgress, WorkflowState, WorkflowUpdate};

impl App {
    pub(super) async fn start_run(&mut self) -> Result<()> {
        if self
            .run
            .as_ref()
            .is_some_and(|run| matches!(run.state.as_str(), "Running" | "Stopping…"))
        {
            anyhow::bail!("A workflow is already running");
        }
        let Some(entry) = self.workflows.get(self.workflow_selected) else {
            anyhow::bail!("Select a workflow to run");
        };
        let mut entry = entry.clone();
        if entry.path.is_none() {
            crate::data::save_workflow(&self.config.workflows_directory, &mut entry).await?;
            self.workflow_undo.clear();
            self.reload_workflows().await?;
            self.workflow_selected = self
                .workflows
                .iter()
                .position(|workflow| workflow.path == entry.path)
                .unwrap_or(self.workflow_selected);
        }
        let path = entry
            .path
            .context("Workflow must be saved before it can run")?;
        let document = entry.document.context("Invalid workflow cannot be run")?;
        let workflow_data =
            serde_json::from_value::<workflow::workflow_data::WorkflowData>(document)
                .context("Workflow fields are invalid")?;
        let name = workflow_data.name.clone();
        let mut workflow = workflow::Workflow {
            state: WorkflowState::Valid(workflow_data),
            file_path: Some(path),
        };
        let (sender, receiver) = mpsc::unbounded_channel();
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let task_stop = Arc::clone(&stop);
        let config = self.config.clone();
        tokio::spawn(async move {
            let mut callback = |update: WorkflowUpdate| {
                if sender.send(RunEvent::Update(update)).is_err() {
                    return ControlFlow::Break(());
                }
                if task_stop.load(Ordering::Relaxed) {
                    ControlFlow::Break(())
                } else {
                    ControlFlow::Continue(())
                }
            };
            let result = workflow
                .run_with_updates_quiet(Box::new(config), &mut callback)
                .await
                .map_err(|error| format!("{error:#}"));
            let successful = matches!(workflow.state, WorkflowState::SuccessfulRun(_));
            let finished = result.map(|()| successful);
            let _ = sender.send(RunEvent::Finished(finished));
        });
        self.run = Some(RunState {
            name,
            current_step: "Preparing workflow run…".to_string(),
            state: "Running".to_string(),
            context: Value::Object(serde_json::Map::new()),
            events: vec!["Run started".to_string()],
            error: None,
        });
        self.progress_scroll = 0;
        self.context_scroll = 0;
        self.context_focused = false;
        self.run_receiver = Some(receiver);
        self.run_stop = Some(stop);
        self.screen = super::Screen::Monitor;
        self.set_status("Workflow started; progress and context update at each step boundary.");
        Ok(())
    }

    pub(super) fn process_run_events(&mut self) {
        let mut received = Vec::new();
        if let Some(receiver) = &mut self.run_receiver {
            while let Ok(event) = receiver.try_recv() {
                received.push(event);
            }
        }
        for event in received {
            match event {
                RunEvent::Update(update) => {
                    if let Some(run) = &mut self.run {
                        run.context = update.context;
                        match update.progress {
                            StepProgress::StepStarted { index } => {
                                run.state = "Running".to_string();
                                run.current_step =
                                    format!("Starting step {} · {}", index + 1, update.step_label);
                                run.events.push(format!(
                                    "▶ Step {} started · {}",
                                    index + 1,
                                    update.step_label
                                ));
                            }
                            StepProgress::StepCompleted { index } => {
                                run.current_step =
                                    format!("Completed step {} · {}", index + 1, update.step_label);
                                run.events.push(format!(
                                    "✓ Step {} completed · {}",
                                    index + 1,
                                    update.step_label
                                ));
                            }
                        }
                        trim_events(&mut run.events);
                    }
                }
                RunEvent::Finished(result) => {
                    if let Some(run) = &mut self.run {
                        match result {
                            Ok(true) => {
                                run.state = "Succeeded".to_string();
                                run.events
                                    .push("Workflow finished successfully".to_string());
                            }
                            Ok(false) => {
                                run.state = "Stopped".to_string();
                                run.events
                                    .push("Run stopped at a step boundary".to_string());
                            }
                            Err(error) => {
                                run.state = "Failed".to_string();
                                run.error = Some(error.clone());
                                run.events.push(format!("Run failed: {error}"));
                            }
                        }
                        trim_events(&mut run.events);
                    }
                    self.run_receiver = None;
                    self.run_stop = None;
                }
            }
        }
        let maximum_scroll = self
            .run
            .as_ref()
            .map_or(0, |run| run.events.len().saturating_sub(1));
        self.progress_scroll = self
            .progress_scroll
            .min(u16::try_from(maximum_scroll).unwrap_or(u16::MAX));
    }
}

fn trim_events(events: &mut Vec<String>) {
    if events.len() > 100 {
        let remove_count = events.len() - 100;
        events.drain(..remove_count);
    }
}
