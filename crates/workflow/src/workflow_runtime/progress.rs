use crate::workflow_data::step;

/// A segment in the nested execution path of a workflow update.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ProgressPathSegment {
    Step {
        index: usize,
    },
    Procedure {
        name: String,
    },
    ConditionBranch {
        then_branch: bool,
    },
    Iteration {
        index: usize,
        total: usize,
        context_name: String,
    },
    OnError,
}

/// Progress update emitted while a workflow runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StepProgress {
    StepStarted { index: usize },
    StepCompleted { index: usize },
    StepFailed { index: usize, error: String },
    GroupStarted,
    GroupCompleted,
}

#[derive(Debug, Clone)]
pub struct WorkflowUpdate {
    pub progress: StepProgress,
    pub path: Vec<ProgressPathSegment>,
    pub step: step::WorkflowStepType,
    pub context: serde_json::Value,
}
