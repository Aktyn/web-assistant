use super::{App, ProgressStep, RunEvent, RunProgressEntry, RunState};
use anyhow::{Context, Result};
use serde_json::Value;
use std::ops::ControlFlow;
use std::sync::{Arc, atomic::Ordering};
use tokio::sync::mpsc;
use workflow::{StepProgress, WorkflowState, WorkflowUpdate};

use workflow::workflow_data::step;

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
            events: vec![RunProgressEntry::message("Run started")],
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
                                start_step(run, index, &step_label(&update.step));
                            }
                            StepProgress::StepCompleted { index } => {
                                run.current_step = format!(
                                    "Completed step {} · {}",
                                    index + 1,
                                    step_label(&update.step)
                                );
                                complete_step(run, index, &step_label(&update.step));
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
                                run.events.push(RunProgressEntry::message(
                                    "Workflow finished successfully",
                                ));
                            }
                            Ok(false) => {
                                run.state = "Stopped".to_string();
                                finish_pending_step(run, "stopped", false);
                                run.events.push(RunProgressEntry::message(
                                    "Run stopped at a step boundary",
                                ));
                            }
                            Err(error) => {
                                run.state = "Failed".to_string();
                                run.error = Some(error.clone());
                                finish_pending_step(run, "failed", true);
                                let mut event =
                                    RunProgressEntry::message(format!("Run failed: {error}"));
                                event.is_error = true;
                                run.events.push(event);
                            }
                        }
                        trim_events(&mut run.events);
                    }
                    self.run_receiver = None;
                    self.run_stop = None;
                }
            }
        }
    }
}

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

fn start_step(run: &mut RunState, index: usize, label: &str) {
    run.current_step = format!("Step {} · {label}", index + 1);
    run.events.push(RunProgressEntry {
        text: format!("▶ Step {} · {label} (running)", index + 1),
        is_error: false,
        step: Some(ProgressStep {
            index,
            label: label.to_string(),
        }),
        in_progress: true,
    });
}

fn complete_step(run: &mut RunState, index: usize, label: &str) {
    let matching_event = run.events.iter_mut().rev().find(|event| {
        event.in_progress
            && event
                .step
                .as_ref()
                .is_some_and(|step| step.index == index && step.label == label)
    });
    if let Some(event) = matching_event {
        event.text = format!("✓ Step {} · {label}", index + 1);
        event.in_progress = false;
    } else {
        run.events.push(RunProgressEntry::message(format!(
            "✓ Step {} · {label}",
            index + 1
        )));
    }
}

fn finish_pending_step(run: &mut RunState, result: &str, is_error: bool) {
    if let Some(event) = run.events.iter_mut().rev().find(|event| event.in_progress) {
        if let Some(step) = &event.step {
            event.text = format!(
                "{} Step {} · {} ({result})",
                if is_error { "✗" } else { "■" },
                step.index + 1,
                step.label
            );
        }
        event.in_progress = false;
        event.is_error = is_error;
    }
}

fn trim_events(events: &mut Vec<RunProgressEntry>) {
    if events.len() > 100 {
        let remove_count = events.len() - 100;
        events.drain(..remove_count);
    }
}

#[cfg(test)]
mod tests {
    use super::{RunProgressEntry, RunState, complete_step, start_step};
    use serde_json::Value;

    fn test_run() -> RunState {
        RunState {
            name: "Test".to_string(),
            current_step: String::new(),
            state: "Running".to_string(),
            context: Value::Null,
            events: Vec::new(),
            error: None,
        }
    }

    #[test]
    fn completing_a_step_updates_its_existing_history_line() {
        let mut run = test_run();
        start_step(&mut run, 0, "wait");
        assert_eq!(run.events.len(), 1);
        assert_eq!(run.events[0].text, "▶ Step 1 · wait (running)");

        complete_step(&mut run, 0, "wait");

        assert_eq!(run.events.len(), 1);
        assert_eq!(run.events[0].text, "✓ Step 1 · wait");
        assert!(!run.events[0].in_progress);
    }

    #[test]
    fn nested_identical_steps_update_their_matching_pending_entries() {
        let mut run = test_run();
        start_step(&mut run, 0, "wait");
        start_step(&mut run, 0, "wait");

        complete_step(&mut run, 0, "wait");
        assert_eq!(run.events[0].text, "▶ Step 1 · wait (running)");
        assert_eq!(run.events[1].text, "✓ Step 1 · wait");
        complete_step(&mut run, 0, "wait");

        assert!(run.events.iter().all(|event| !event.in_progress));
        assert_eq!(run.events.len(), 2);
    }

    #[test]
    fn message_entries_are_not_marked_as_steps_or_errors() {
        let event = RunProgressEntry::message("Run started");
        assert!(event.step.is_none());
        assert!(!event.in_progress);
        assert!(!event.is_error);
    }
}
