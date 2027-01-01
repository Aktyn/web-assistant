use super::{App, RunState};
use serde_json::Value;
use workflow::{
    ProgressPathSegment, StepProgress, WorkflowUpdate,
    workflow_data::step::{self, WorkflowStepType},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ProgressStatus {
    Running,
    Completed,
    Failed,
    Stopped,
}

#[derive(Debug)]
pub(crate) struct ProgressNode {
    segment: ProgressPathSegment,
    pub(crate) title: String,
    pub(crate) detail: String,
    pub(crate) status: ProgressStatus,
    pub(crate) step: Option<Value>,
    pub(crate) context: Value,
    pub(crate) collapsed: bool,
    children: Vec<ProgressNode>,
}

#[derive(Debug)]
pub(crate) struct ProgressRow {
    pub(crate) path: Vec<ProgressPathSegment>,
    pub(crate) depth: usize,
    pub(crate) title: String,
    pub(crate) detail: String,
    pub(crate) status: ProgressStatus,
    pub(crate) has_children: bool,
    pub(crate) collapsed: bool,
}

impl ProgressNode {
    fn new(segment: ProgressPathSegment) -> Self {
        Self {
            title: segment_title(&segment),
            detail: String::new(),
            segment,
            status: ProgressStatus::Running,
            step: None,
            context: Value::Null,
            collapsed: false,
            children: Vec::new(),
        }
    }

    fn update(&mut self, step: &WorkflowStepType, context: &Value, progress: &StepProgress) {
        if let ProgressPathSegment::Step { index } = &self.segment {
            self.title = step_title(step, *index);
            self.detail = step_detail(step);
        }
        self.step = serde_json::to_value(step).ok();
        self.context.clone_from(context);
        self.status = match progress {
            StepProgress::StepStarted { .. } | StepProgress::GroupStarted => {
                ProgressStatus::Running
            }
            StepProgress::StepCompleted { .. } | StepProgress::GroupCompleted => {
                ProgressStatus::Completed
            }
            StepProgress::StepFailed { error, .. } => {
                self.detail = format!("{} · Failed: {error}", self.detail);
                ProgressStatus::Failed
            }
        };
    }
}

pub(super) fn apply_update(run: &mut RunState, update: &WorkflowUpdate) {
    if update.path.is_empty() {
        return;
    }
    let Some(node) = ensure_node(&mut run.progress, &update.path) else {
        return;
    };
    node.update(&update.step, &update.context, &update.progress);
    if matches!(
        &update.progress,
        StepProgress::StepStarted { .. } | StepProgress::GroupStarted
    ) {
        run.selected_progress = Some(update.path.clone());
    }
    if let Some(ProgressPathSegment::Step { index }) = update.path.last()
        && matches!(&update.progress, StepProgress::StepStarted { .. })
    {
        run.current_step = step_title(&update.step, *index);
    }
}

fn ensure_node<'a>(
    nodes: &'a mut Vec<ProgressNode>,
    path: &[ProgressPathSegment],
) -> Option<&'a mut ProgressNode> {
    let segment = path.first()?;
    let index = nodes
        .iter()
        .position(|node| node.segment == *segment)
        .unwrap_or_else(|| {
            nodes.push(ProgressNode::new(segment.clone()));
            nodes.len() - 1
        });
    let node = &mut nodes[index];
    if path.len() > 1 {
        ensure_node(&mut node.children, &path[1..])
    } else {
        Some(node)
    }
}

pub(super) fn mark_running(run: &mut RunState, status: ProgressStatus) {
    mark_running_nodes(&mut run.progress, status);
}

fn mark_running_nodes(nodes: &mut [ProgressNode], status: ProgressStatus) {
    for node in nodes {
        if node.status == ProgressStatus::Running {
            node.status = status;
        }
        mark_running_nodes(&mut node.children, status);
    }
}

impl App {
    pub(super) fn move_progress_selection(&mut self, offset: isize) {
        let Some(run) = &mut self.run else {
            return;
        };
        let mut rows = Vec::new();
        let mut path = Vec::new();
        flatten_nodes(&run.progress, 0, &mut path, &mut rows);
        if rows.is_empty() {
            return;
        }
        let current = run
            .selected_progress
            .as_ref()
            .and_then(|selected| rows.iter().position(|row| row.path == *selected))
            .unwrap_or(rows.len() - 1);
        let selected = current
            .checked_add_signed(offset)
            .unwrap_or(0)
            .min(rows.len() - 1);
        run.selected_progress = Some(rows[selected].path.clone());
        self.detail_scroll = 0;
        self.context_scroll = 0;
    }

    pub(super) fn toggle_progress_collapse(&mut self) -> bool {
        let Some(run) = &mut self.run else {
            return false;
        };
        let Some(selected) = run.selected_progress.as_ref() else {
            return false;
        };
        let Some(node) = find_node_mut(&mut run.progress, selected) else {
            return false;
        };
        if node.children.is_empty() {
            return false;
        }
        node.collapsed = !node.collapsed;
        true
    }

    pub(crate) fn can_toggle_progress_collapse(&self) -> bool {
        self.monitor_focus == super::MonitorFocus::Progress
            && self
                .run
                .as_ref()
                .and_then(selected_node)
                .is_some_and(|node| !node.children.is_empty())
    }

    pub(crate) fn progress_rows(&self) -> Vec<ProgressRow> {
        let mut rows = Vec::new();
        if let Some(run) = &self.run {
            let mut path = Vec::new();
            flatten_nodes(&run.progress, 0, &mut path, &mut rows);
        }
        rows
    }

    pub(crate) fn selected_progress_node(&self) -> Option<&ProgressNode> {
        self.run.as_ref().and_then(selected_node)
    }
}

fn flatten_nodes(
    nodes: &[ProgressNode],
    depth: usize,
    path: &mut Vec<ProgressPathSegment>,
    rows: &mut Vec<ProgressRow>,
) {
    for node in nodes {
        path.push(node.segment.clone());
        rows.push(ProgressRow {
            path: path.clone(),
            depth,
            title: node.title.clone(),
            detail: node.detail.clone(),
            status: node.status,
            has_children: !node.children.is_empty(),
            collapsed: node.collapsed,
        });
        if !node.collapsed {
            flatten_nodes(&node.children, depth + 1, path, rows);
        }
        path.pop();
    }
}

fn find_node_mut<'a>(
    nodes: &'a mut [ProgressNode],
    path: &[ProgressPathSegment],
) -> Option<&'a mut ProgressNode> {
    let (segment, remainder) = path.split_first()?;
    let node = nodes.iter_mut().find(|node| node.segment == *segment)?;
    if remainder.is_empty() {
        Some(node)
    } else {
        find_node_mut(&mut node.children, remainder)
    }
}

pub(super) fn segment_title(segment: &ProgressPathSegment) -> String {
    match segment {
        ProgressPathSegment::Step { index } => format!("Step {}", index + 1),
        ProgressPathSegment::Procedure { name } => format!("Procedure · {name}"),
        ProgressPathSegment::ConditionBranch { then_branch: true } => "Then branch".to_string(),
        ProgressPathSegment::ConditionBranch { then_branch: false } => "Else branch".to_string(),
        ProgressPathSegment::Iteration {
            index,
            total,
            context_name,
        } => format!(
            "Iteration {} of {total} · {context_name}",
            index.saturating_add(1)
        ),
        ProgressPathSegment::OnError => "On error".to_string(),
    }
}

pub(super) fn step_title(step: &WorkflowStepType, index: usize) -> String {
    let number = format!("Step {}", index + 1);
    format!("{number} · {}", step_kind(step))
}

pub(super) fn step_kind(step: &WorkflowStepType) -> &'static str {
    match step {
        WorkflowStepType::PageAction(action) => match action.action {
            step::PageAction::Navigate(_) => "Navigate",
            step::PageAction::Input(_) => "Input",
            step::PageAction::Click(_) => "Click",
            step::PageAction::Evaluate(_) => "Evaluate JavaScript",
        },
        WorkflowStepType::Agent(_) => "Agent",
        WorkflowStepType::SystemAction(action) => match action.action {
            step::SystemAction::Notify(_) => "Notify",
            step::SystemAction::OpenUrl(_) => "Open URL",
            step::SystemAction::RunCommand(_) => "Run command",
            step::SystemAction::RestRequest(_) => "Send REST request",
        },
        WorkflowStepType::Condition(_) => "Condition",
        WorkflowStepType::ForEach(_) => "For each",
        WorkflowStepType::RunProcedure(_) => "Run procedure",
        WorkflowStepType::UpdateContext(_) => "Update context",
        WorkflowStepType::Wait(_) => "Wait",
        WorkflowStepType::Abort(_) => "Abort",
    }
}

fn step_detail(step: &WorkflowStepType) -> String {
    match step {
        WorkflowStepType::PageAction(action) => match &action.action {
            step::PageAction::Navigate(action) => format!("URL: {}", action.url),
            step::PageAction::Input(action) => format!("Input · {}", action.selector),
            step::PageAction::Click(action) => format!("Click · {}", action.selector),
            step::PageAction::Evaluate(action) => action.context_name.as_deref().map_or_else(
                || "Evaluate page script".to_string(),
                |name| format!("Context: {name}"),
            ),
        },
        WorkflowStepType::Agent(step) => format!("Task: {}", step.task),
        WorkflowStepType::SystemAction(action) => match &action.action {
            step::SystemAction::Notify(action) => format!("Message: {}", action.message),
            step::SystemAction::OpenUrl(action) => format!("URL: {}", action.url),
            step::SystemAction::RunCommand(action) => format!("Command: {}", action.command),
            step::SystemAction::RestRequest(action) => {
                format!("Rest request: {} {}", action.method, action.url)
            }
        },
        WorkflowStepType::Condition(step) => format!("Condition: {:?}", step.condition),
        WorkflowStepType::ForEach(step) => {
            let source = match &step.items {
                step::iteration::IterationItems::File(file) => {
                    file.source_file.display().to_string()
                }
            };
            format!("Items: {source} · Context: {}", step.context_name)
        }
        WorkflowStepType::RunProcedure(step) => format!("Procedure: {}", step.procedure),
        WorkflowStepType::UpdateContext(_) => "Update workflow context".to_string(),
        WorkflowStepType::Wait(step) => format!("Duration: {} ms", step.duration),
        WorkflowStepType::Abort(step) => format!("Message: {}", step.message),
    }
}

pub(super) fn selected_node(run: &RunState) -> Option<&ProgressNode> {
    find_node(&run.progress, run.selected_progress.as_deref()?)
}

fn find_node<'a>(
    nodes: &'a [ProgressNode],
    path: &[ProgressPathSegment],
) -> Option<&'a ProgressNode> {
    let (segment, remainder) = path.split_first()?;
    let node = nodes.iter().find(|node| node.segment == *segment)?;
    if remainder.is_empty() {
        Some(node)
    } else {
        find_node(&node.children, remainder)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn run_state() -> RunState {
        RunState {
            name: "test".to_string(),
            current_step: String::new(),
            state: "Running".to_string(),
            context: Value::Null,
            progress: Vec::new(),
            selected_progress: None,
            error: None,
        }
    }

    fn update(
        progress: StepProgress,
        path: Vec<ProgressPathSegment>,
        step: WorkflowStepType,
        context: Value,
    ) -> WorkflowUpdate {
        WorkflowUpdate {
            progress,
            path,
            step,
            context,
        }
    }

    #[test]
    fn nested_branch_steps_keep_their_path_and_context_snapshot() {
        let root = ProgressPathSegment::Step { index: 0 };
        let branch = ProgressPathSegment::ConditionBranch { then_branch: true };
        let child = ProgressPathSegment::Step { index: 0 };
        let condition = WorkflowStepType::Condition(step::ConditionStep {
            condition: step::Condition::Truthy(step::condition::TruthyCondition {
                value: "enabled".into(),
            }),
            then: vec![],
            else_: vec![],
        });
        let wait = WorkflowStepType::Wait(step::WaitStep { duration: 250 });
        let mut run = run_state();

        apply_update(
            &mut run,
            &update(
                StepProgress::StepStarted { index: 0 },
                vec![root.clone()],
                condition.clone(),
                json!({"enabled": true}),
            ),
        );
        apply_update(
            &mut run,
            &update(
                StepProgress::GroupStarted,
                vec![root.clone(), branch.clone()],
                condition.clone(),
                json!({"enabled": true}),
            ),
        );
        apply_update(
            &mut run,
            &update(
                StepProgress::StepStarted { index: 0 },
                vec![root, branch, child],
                wait,
                json!({"enabled": true, "result": "started"}),
            ),
        );

        let mut rows = Vec::new();
        flatten_nodes(&run.progress, 0, &mut Vec::new(), &mut rows);
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].title, "Step 1 · Condition");
        assert_eq!(rows[1].title, "Then branch");
        assert_eq!(rows[2].title, "Step 1 · Wait");
        assert_eq!(
            selected_node(&run).map(|node| node.context["result"].as_str()),
            Some(Some("started"))
        );
    }

    #[test]
    fn collapsing_a_branch_hides_its_descendant_rows() {
        let branch = ProgressPathSegment::ConditionBranch { then_branch: false };
        let child = ProgressPathSegment::Step { index: 2 };
        let mut nodes = vec![ProgressNode::new(branch)];
        nodes[0].children.push(ProgressNode::new(child));
        nodes[0].collapsed = true;

        let mut rows = Vec::new();
        flatten_nodes(&nodes, 0, &mut Vec::new(), &mut rows);

        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].title, "Else branch");
        assert!(rows[0].collapsed);
    }

    #[test]
    fn navigation_steps_include_url_in_history_summary_and_full_json() {
        let step = WorkflowStepType::PageAction(step::PageActionStep {
            page_index: 0,
            action: step::PageAction::Navigate(step::page_action::NavigateAction {
                url: "https://example.com/long/path".into(),
            }),
        });

        assert_eq!(step_title(&step, 1), "Step 2 · Navigate");
        assert_eq!(step_detail(&step), "URL: https://example.com/long/path");
        assert_eq!(
            serde_json::to_value(step)
                .ok()
                .and_then(|value| value["action"]["url"].as_str().map(str::to_string)),
            Some("https://example.com/long/path".to_string())
        );
    }
}
