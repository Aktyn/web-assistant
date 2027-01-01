use agent::PromptMode;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, HashSet},
    path::{Component, Path},
};
use strum::IntoEnumIterator;
use workflow::workflow_data::step::{
    WorkflowStepTypeDiscriminants,
    condition::ConditionDiscriminants,
    iteration::{IterationItemsDiscriminants, IterationOrder},
    page_action::PageActionDiscriminants,
    system_action::{RestRequestMethod, SystemActionDiscriminants},
};

#[derive(Debug, Clone)]
pub(crate) struct TreeRow {
    pub(crate) path: Vec<String>,
    pub(crate) label: String,
    pub(crate) preview: String,
    pub(crate) depth: usize,
    pub(crate) is_container: bool,
    pub(crate) is_collapsed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ExternalFileRow {
    pub(crate) prefix: String,
    pub(crate) label: String,
    pub(crate) file_index: Option<usize>,
    pub(crate) is_directory: bool,
}

#[derive(Default)]
struct ExternalFileNode {
    children: BTreeMap<String, Self>,
    file_index: Option<usize>,
}

pub(crate) fn flatten_collapsed(
    value: &Value,
    collapsed_paths: &HashSet<Vec<String>>,
) -> Vec<TreeRow> {
    let mut rows = Vec::new();
    if let Value::Object(object) = value {
        for key in ordered_object_keys(object) {
            let child = &object[&key];
            flatten_node(
                child,
                std::slice::from_ref(&key),
                &humanize_label(&key),
                0,
                collapsed_paths,
                &mut rows,
            );
        }
    } else {
        flatten_node(value, &[], "Workflow", 0, collapsed_paths, &mut rows);
    }
    rows
}

fn ordered_object_keys(object: &serde_json::Map<String, Value>) -> Vec<String> {
    let mut keys = object.keys().cloned().collect::<Vec<_>>();
    keys.sort_by_key(|key| {
        if key == "type" {
            0
        } else if object
            .get(key)
            .is_some_and(|value| value.is_object() || value.is_array())
        {
            2
        } else {
            1
        }
    });
    keys
}

fn flatten_node(
    value: &Value,
    path: &[String],
    label: &str,
    depth: usize,
    collapsed_paths: &HashSet<Vec<String>>,
    rows: &mut Vec<TreeRow>,
) {
    if rows.len() >= 500 || depth > 30 {
        return;
    }
    let is_container = value.is_object() || value.is_array();
    let preview = match value {
        Value::Object(object) => format!("{{{} fields}}", object.len()),
        Value::Array(array) => format!("[{} items]", array.len()),
        Value::String(string) => string.replace('\n', " ↵ "),
        _ => value.to_string(),
    };
    let is_collapsed = is_container && collapsed_paths.contains(path);
    rows.push(TreeRow {
        path: path.to_vec(),
        label: label.to_string(),
        preview,
        depth,
        is_container,
        is_collapsed,
    });

    if is_collapsed {
        return;
    }

    match value {
        Value::Object(object) => {
            for key in ordered_object_keys(object) {
                let child = &object[&key];
                let mut child_path = path.to_vec();
                child_path.push(key.clone());
                flatten_node(
                    child,
                    &child_path,
                    &humanize_label(&key),
                    depth + 1,
                    collapsed_paths,
                    rows,
                );
            }
        }
        Value::Array(array) => {
            for (index, child) in array.iter().enumerate() {
                let key = index.to_string();
                let mut child_path = path.to_vec();
                child_path.push(key.clone());
                flatten_node(
                    child,
                    &child_path,
                    &format!("[{index}]"),
                    depth + 1,
                    collapsed_paths,
                    rows,
                );
            }
        }
        _ => {}
    }
}

pub(crate) fn external_file_rows(
    files: &[std::path::PathBuf],
    workflows_directory: &Path,
) -> Vec<ExternalFileRow> {
    let mut root = ExternalFileNode::default();
    for (file_index, file) in files.iter().enumerate() {
        let relative = file.strip_prefix(workflows_directory).unwrap_or(file);
        let parts = relative
            .components()
            .filter_map(|component| match component {
                Component::Normal(name) => Some(name.to_string_lossy().into_owned()),
                _ => None,
            })
            .collect::<Vec<_>>();
        let mut node = &mut root;
        for part in parts {
            node = node.children.entry(part).or_default();
        }
        node.file_index = Some(file_index);
    }

    let root_label = workflows_directory.file_name().map_or_else(
        || "./workflows".to_string(),
        |name| format!("./{}", name.to_string_lossy()),
    );
    let mut rows = vec![ExternalFileRow {
        prefix: String::new(),
        label: root_label,
        file_index: None,
        is_directory: true,
    }];
    append_external_file_rows(&root, "  ", &mut rows);
    rows
}

fn append_external_file_rows(
    node: &ExternalFileNode,
    parent_prefix: &str,
    rows: &mut Vec<ExternalFileRow>,
) {
    let mut children = node.children.iter().collect::<Vec<_>>();
    children.sort_by(|(left_label, left), (right_label, right)| {
        let left_is_directory = !left.children.is_empty();
        let right_is_directory = !right.children.is_empty();
        left_is_directory
            .cmp(&right_is_directory)
            .then_with(|| left_label.cmp(right_label))
    });
    let child_count = children.len();
    for (index, (label, child)) in children.into_iter().enumerate() {
        let is_last = index + 1 == child_count;
        let connector = if is_last { "└─ " } else { "├─ " };
        let is_directory = !child.children.is_empty();
        rows.push(ExternalFileRow {
            prefix: format!("{parent_prefix}{connector}"),
            label: label.clone(),
            file_index: child.file_index,
            is_directory,
        });
        if is_directory {
            let child_prefix = if is_last { "   " } else { "│  " };
            append_external_file_rows(child, &format!("{parent_prefix}{child_prefix}"), rows);
        }
    }
}

fn humanize_label(key: &str) -> String {
    let mut label = String::new();
    let mut previous_was_lowercase = false;
    for character in key.chars() {
        if matches!(character, '-' | '_') {
            label.push(' ');
            previous_was_lowercase = false;
        } else {
            if character.is_ascii_uppercase() && previous_was_lowercase {
                label.push(' ');
            }
            label.push(character);
            previous_was_lowercase = character.is_ascii_lowercase() || character.is_ascii_digit();
        }
    }
    let mut characters = label.chars();
    characters.next().map_or_else(String::new, |first| {
        first.to_uppercase().collect::<String>() + characters.as_str()
    })
}

pub(crate) fn get_at_path<'a>(value: &'a Value, path: &[String]) -> Option<&'a Value> {
    path.iter().try_fold(value, |current, key| match current {
        Value::Object(object) => object.get(key),
        Value::Array(array) => key.parse::<usize>().ok().and_then(|index| array.get(index)),
        _ => None,
    })
}

pub(crate) fn get_mut_at_path<'a>(value: &'a mut Value, path: &[String]) -> Option<&'a mut Value> {
    let Some((head, tail)) = path.split_first() else {
        return Some(value);
    };
    match value {
        Value::Object(object) => get_mut_at_path(object.get_mut(head)?, tail),
        Value::Array(array) => {
            let index = head.parse::<usize>().ok()?;
            get_mut_at_path(array.get_mut(index)?, tail)
        }
        _ => None,
    }
}

pub(crate) fn remove_array_item_at_path(value: &mut Value, path: &[String]) -> bool {
    let Some((last, parent_path)) = path.split_last() else {
        return false;
    };
    if last.parse::<usize>().is_err() {
        return false;
    }
    let Some(parent) = get_mut_at_path(value, parent_path) else {
        return false;
    };
    match parent {
        Value::Array(array) => last
            .parse::<usize>()
            .ok()
            .filter(|index| *index < array.len())
            .map(|index| array.remove(index))
            .is_some(),
        _ => false,
    }
}

pub(crate) fn append_at_path(value: &mut Value, path: &[String], child: Value) -> bool {
    match get_mut_at_path(value, path) {
        Some(Value::Array(array)) => {
            array.push(child);
            true
        }
        _ => false,
    }
}

/// Templates for every workflow step type.
///
/// Iterates over the step type discriminants (and the discriminants of the
/// nested action/condition/iterator enums) so the compiler rejects a new
/// enum variant until a template for it is provided here.
pub(crate) fn step_templates() -> Vec<(&'static str, Value)> {
    let mut templates = Vec::new();
    for step_type in WorkflowStepTypeDiscriminants::iter() {
        match step_type {
            WorkflowStepTypeDiscriminants::PageAction => {
                templates.extend(page_action_templates());
            }
            WorkflowStepTypeDiscriminants::Agent => templates.push((
                "Agent",
                json!({"type":"agent","task":"","maxSteps":64,"historyOutput":null,"promptMode":"standard"}),
            )),
            WorkflowStepTypeDiscriminants::SystemAction => {
                templates.extend(system_action_templates());
            }
            WorkflowStepTypeDiscriminants::Condition => {
                templates.extend(condition_templates());
            }
            WorkflowStepTypeDiscriminants::ForEach => templates.extend(for_each_templates()),
            WorkflowStepTypeDiscriminants::RunProcedure => templates.push((
                "Run procedure",
                json!({"type":"run-procedure","procedure":""}),
            )),
            WorkflowStepTypeDiscriminants::UpdateContext => templates.push((
                "Update context",
                json!({"type":"update-context","key":"","value":null}),
            )),
            WorkflowStepTypeDiscriminants::Wait => {
                templates.push(("Wait", json!({"type":"wait","duration":1000})));
            }
            WorkflowStepTypeDiscriminants::Abort => {
                templates.push(("Abort", json!({"type":"abort","message":""})));
            }
        }
    }
    templates
}

fn page_action_templates() -> Vec<(&'static str, Value)> {
    PageActionDiscriminants::iter()
        .map(|action| match action {
            PageActionDiscriminants::Navigate => (
                "Page action · Navigate",
                json!({"type":"page-action","pageIndex":0,"action":{"type":"navigate","url":""}}),
            ),
            PageActionDiscriminants::Input => (
                "Page action · Input",
                json!({"type":"page-action","pageIndex":0,"action":{"type":"input","selector":"","value":""}}),
            ),
            PageActionDiscriminants::Click => (
                "Page action · Click",
                json!({"type":"page-action","pageIndex":0,"action":{"type":"click","selector":"","waitForNavigation":false}}),
            ),
            PageActionDiscriminants::Evaluate => (
                "Page action · Evaluate JavaScript",
                json!({"type":"page-action","pageIndex":0,"action":{"type":"evaluate","script":"","contextName":null}}),
            ),
        })
        .collect()
}

fn system_action_templates() -> Vec<(&'static str, Value)> {
    SystemActionDiscriminants::iter()
        .map(|action| match action {
            SystemActionDiscriminants::OpenUrl => (
                "System action · Open URL",
                json!({"type":"system-action","action":{"type":"open-url","url":""}}),
            ),
            SystemActionDiscriminants::Notify => (
                "System action · Notify",
                json!({"type":"system-action","action":{"type":"notify","message":""}}),
            ),
            SystemActionDiscriminants::RunCommand => (
                "System action · Run command",
                json!({"type":"system-action","action":{"type":"run-command","command":"","contextName":"","detached":false}}),
            ),
            SystemActionDiscriminants::RestRequest => (
                "System action · REST request",
                json!({"type":"system-action","action":{"type":"rest-request","url":"","method":"GET","headers":{},"body":"","contextName":""}}),
            ),
        })
        .collect()
}

fn condition_templates() -> Vec<(&'static str, Value)> {
    ConditionDiscriminants::iter()
        .map(|condition| match condition {
            ConditionDiscriminants::MatchRegex => (
                "Condition · Match regex",
                json!({"type":"condition","condition":{"type":"match-regex","value":"","pattern":""},"then":[],"else":[]}),
            ),
            ConditionDiscriminants::Truthy => (
                "Condition · Truthy",
                json!({"type":"condition","condition":{"type":"truthy","value":""},"then":[],"else":[]}),
            ),
            ConditionDiscriminants::Equal => (
                "Condition · Equal",
                json!({"type":"condition","condition":{"type":"equal","left":"","right":""},"then":[],"else":[]}),
            ),
            ConditionDiscriminants::HasElement => (
                "Condition · Has element",
                json!({"type":"condition","condition":{"type":"has-element","selector":""},"then":[],"else":[]}),
            ),
        })
        .collect()
}

fn for_each_templates() -> Vec<(&'static str, Value)> {
    IterationItemsDiscriminants::iter()
        .map(|items| match items {
            IterationItemsDiscriminants::File => (
                "For each · file iterator",
                json!({"type":"for-each","contextName":"item","items":{"type":"file","sourceFile":"data.json"},"order":"default","preserveContext":false,"steps":[],"onError":null}),
            ),
        })
        .collect()
}

pub(crate) fn enum_choices(path: &[String]) -> Option<Vec<(&'static str, Value)>> {
    match path.last()?.as_str() {
        "promptMode" => Some(
            PromptMode::iter()
                .map(|mode| match mode {
                    PromptMode::Standard => ("Standard", json!("standard")),
                    PromptMode::NoThinking => ("No thinking", json!("no-thinking")),
                    PromptMode::Flash => ("Flash", json!("flash")),
                })
                .collect(),
        ),
        "order" => Some(
            IterationOrder::iter()
                .map(|order| match order {
                    IterationOrder::Default => ("Default", json!("default")),
                    IterationOrder::Reversed => ("Reversed", json!("reversed")),
                    IterationOrder::Random => ("Random", json!("random")),
                })
                .collect(),
        ),
        "method" => Some(
            RestRequestMethod::iter()
                .map(|method| match method {
                    RestRequestMethod::GET => ("GET", json!("get")),
                    RestRequestMethod::DELETE => ("DELETE", json!("delete")),
                    RestRequestMethod::POST => ("POST", json!("post")),
                    RestRequestMethod::PUT => ("PUT", json!("put")),
                    RestRequestMethod::PATCH => ("PATCH", json!("patch")),
                })
                .collect(),
        ),
        _ => None,
    }
}

pub(crate) fn optional_field(path: &[String], document: &Value) -> bool {
    let Some((field, parent_path)) = path.split_last() else {
        return false;
    };
    let Some(parent) = get_at_path(document, parent_path) else {
        return false;
    };
    match field.as_str() {
        "description" => path.len() == 1,
        "historyOutput" => parent.get("type").and_then(Value::as_str) == Some("agent"),
        "contextName" => matches!(
            parent.get("type").and_then(Value::as_str),
            Some("evaluate" | "run-command")
        ),
        "onError" => parent.get("type").and_then(Value::as_str) == Some("for-each"),
        "value" => parent.get("type").and_then(Value::as_str) == Some("update-context"),
        _ => false,
    }
}

pub(crate) fn is_step_list(path: &[String]) -> bool {
    path.last()
        .is_some_and(|name| matches!(name.as_str(), "steps" | "then" | "else" | "onError"))
}

pub(crate) fn is_step_item(path: &[String]) -> bool {
    path.last()
        .is_some_and(|index| index.parse::<usize>().is_ok())
        && path
            .get(path.len().saturating_sub(2))
            .is_some_and(|field| matches!(field.as_str(), "steps" | "then" | "else" | "onError"))
}

pub(crate) fn is_array_item(path: &[String], document: &Value) -> bool {
    let Some((index, parent_path)) = path.split_last() else {
        return false;
    };
    index.parse::<usize>().is_ok()
        && get_at_path(document, parent_path).is_some_and(Value::is_array)
}

pub(crate) fn can_move_array_item(path: &[String], document: &Value, offset: isize) -> bool {
    let Some((item_path, item_index_position, index)) = array_item_location(path, document) else {
        return false;
    };
    let Some(array) =
        get_at_path(document, &item_path[..item_index_position]).and_then(Value::as_array)
    else {
        return false;
    };
    index < array.len()
        && index
            .checked_add_signed(offset)
            .is_some_and(|target| target < array.len())
}

pub(crate) fn move_array_item_at_path(
    document: &mut Value,
    path: &[String],
    offset: isize,
) -> Option<Vec<String>> {
    let (item_path, item_index_position, index) = array_item_location(path, document)?;
    let array = get_mut_at_path(document, &item_path[..item_index_position])?.as_array_mut()?;
    if index >= array.len() {
        return None;
    }
    let target = index
        .checked_add_signed(offset)
        .filter(|target| *target < array.len())?;
    array.swap(index, target);
    let mut moved_path = path.to_vec();
    moved_path[item_index_position] = target.to_string();
    Some(moved_path)
}

fn array_item_location(path: &[String], document: &Value) -> Option<(Vec<String>, usize, usize)> {
    let mut location = None;
    for (position, segment) in path.iter().enumerate() {
        if get_at_path(document, &path[..position]).is_some_and(Value::is_array)
            && let Ok(index) = segment.parse::<usize>()
        {
            let mut item_path = path.to_vec();
            item_path.truncate(position + 1);
            location = Some((item_path, position, index));
        }
    }
    location
}

/// Free-form key/value maps that are edited as raw JSON rather than through
/// the interactive field controls.
pub(crate) fn json_object_field(path: &[String]) -> bool {
    path.last().is_some_and(|field| field == "headers")
}

pub(crate) fn field_hint(path: &[String]) -> Option<&'static str> {
    match path.last()?.as_str() {
        "networkConnectionTimeout" => {
            Some("Seconds to wait for a network connection before starting; 0 skips the wait.")
        }
        "duration" => Some("Wait duration in milliseconds."),
        "pageIndex" => Some("Zero-based page index for workflows with multiple pages."),
        "maxSteps" => Some("Maximum number of actions the agent may take."),
        "historyOutput" => Some("Optional history file path, relative to the workflow file."),
        "promptMode" => Some("Controls the agent's prompt style."),
        "script" => Some("JavaScript source code or a path to a .js file under workflows."),
        "sourceFile" => Some("JSON file containing the array of items to iterate over."),
        "contextName" => Some("Optional name for the value returned by the script."),
        "preserveContext" => Some("Keep context changes from one iteration for the next."),
        "onError" => Some("Optional steps to run if an iteration fails; null disables recovery."),
        "order" => Some("Order for processing file entries."),
        "description" => Some("Optional workflow description; leave empty to set it to null."),
        "value" => Some("Value to assign; leave empty to set it to null."),
        "headers" => Some("JSON object of header name/value pairs; leave empty for none."),
        _ => None,
    }
}

/// Variant choices for a nested enum field ("action", "condition", "items").
///
/// Each list is built by iterating over the corresponding discriminant enum
/// so the compiler rejects a new variant until a choice is provided here.
pub(crate) fn variant_templates(
    path: &[String],
    value: &Value,
) -> Option<Vec<(&'static str, Value)>> {
    let field = path.last()?;
    if field == "action" {
        let parent_type = get_at_path(value, &path[..path.len().saturating_sub(1)])
            .and_then(|parent| parent.get("type"))
            .and_then(Value::as_str);
        return match parent_type {
            Some("page-action") => Some(page_action_variant_templates()),
            Some("system-action") => Some(system_action_variant_templates()),
            _ => None,
        };
    }
    match field.as_str() {
        "condition" => Some(condition_variant_templates()),
        "items" => Some(iteration_items_variant_templates()),
        _ => None,
    }
}

fn page_action_variant_templates() -> Vec<(&'static str, Value)> {
    PageActionDiscriminants::iter()
        .map(|action| match action {
            PageActionDiscriminants::Navigate => ("Navigate", json!({"type":"navigate","url":""})),
            PageActionDiscriminants::Input => {
                ("Input", json!({"type":"input","selector":"","value":""}))
            }
            PageActionDiscriminants::Click => (
                "Click",
                json!({"type":"click","selector":"","waitForNavigation":false}),
            ),
            PageActionDiscriminants::Evaluate => (
                "Evaluate",
                json!({"type":"evaluate","script":"","contextName":null}),
            ),
        })
        .collect()
}

fn system_action_variant_templates() -> Vec<(&'static str, Value)> {
    SystemActionDiscriminants::iter()
        .map(|action| match action {
            SystemActionDiscriminants::OpenUrl => ("Open URL", json!({"type":"open-url","url":""})),
            SystemActionDiscriminants::Notify => ("Notify", json!({"type":"notify","message":""})),
            SystemActionDiscriminants::RunCommand => (
                "Run command",
                json!({"type":"run-command","command":"","contextName":"","detached":false}),
            ),
            SystemActionDiscriminants::RestRequest => (
                "REST request",
                json!({"type":"rest-request","url":"","method":"GET","headers":{},"body":"","contextName":""}),
            ),
        })
        .collect()
}

fn condition_variant_templates() -> Vec<(&'static str, Value)> {
    ConditionDiscriminants::iter()
        .map(|condition| match condition {
            ConditionDiscriminants::MatchRegex => (
                "Match regex",
                json!({"type":"match-regex","value":"","pattern":""}),
            ),
            ConditionDiscriminants::Truthy => ("Truthy", json!({"type":"truthy","value":""})),
            ConditionDiscriminants::Equal => {
                ("Equal", json!({"type":"equal","left":"","right":""}))
            }
            ConditionDiscriminants::HasElement => {
                ("Has element", json!({"type":"has-element","selector":""}))
            }
        })
        .collect()
}

fn iteration_items_variant_templates() -> Vec<(&'static str, Value)> {
    IterationItemsDiscriminants::iter()
        .map(|items| match items {
            IterationItemsDiscriminants::File => (
                "File iterator",
                json!({"type":"file","sourceFile":"data.json"}),
            ),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use crate::tree::TreeRow;

    use super::{
        ConditionDiscriminants, IterationItemsDiscriminants, PageActionDiscriminants,
        SystemActionDiscriminants, WorkflowStepTypeDiscriminants, append_at_path, enum_choices,
        external_file_rows, field_hint, flatten_collapsed, get_at_path, json_object_field,
        move_array_item_at_path, remove_array_item_at_path, step_templates, variant_templates,
    };
    use serde_json::{Value, json};
    use std::{collections::HashSet, path::PathBuf};
    use strum::IntoEnumIterator;

    fn flatten(value: &serde_json::Value) -> Vec<TreeRow> {
        flatten_collapsed(value, &HashSet::new())
    }

    #[test]
    fn flattens_nested_workflow_fields_with_paths() {
        let value = json!({"steps":[{"type":"condition","then":[{"type":"wait"}]}]});
        let rows = flatten(&value);
        assert!(rows.iter().any(|row| {
            row.path
                == vec![
                    "steps".to_string(),
                    "0".to_string(),
                    "then".to_string(),
                    "0".to_string(),
                    "type".to_string(),
                ]
        }));
        assert_eq!(
            get_at_path(&value, &["steps".into(), "0".into(), "type".into()])
                .and_then(serde_json::Value::as_str),
            Some("condition")
        );
    }

    #[test]
    fn nested_arrays_can_add_and_remove_items() {
        let mut value = json!({"steps":[]});
        let steps = vec!["steps".to_string()];
        assert!(append_at_path(&mut value, &steps, json!({"type":"wait"})));
        assert!(remove_array_item_at_path(
            &mut value,
            &["steps".into(), "0".into()]
        ));
        assert_eq!(value, json!({"steps":[]}));
    }

    #[test]
    fn array_items_can_be_reordered_without_changing_other_fields() {
        let mut value =
            json!({"steps":[{"type":"wait","duration":1},{"type":"abort","message":"stop"}]});
        let moved = move_array_item_at_path(&mut value, &["steps".into(), "0".into()], 1);
        assert_eq!(moved, Some(vec!["steps".into(), "1".into()]));
        assert_eq!(value["steps"][0]["type"], "abort");
        assert_eq!(value["steps"][1]["duration"], 1);
        assert_eq!(
            move_array_item_at_path(&mut value, &["steps".into(), "0".into()], -1),
            None
        );
    }

    #[test]
    fn workflow_type_is_first_and_nested_values_are_last() {
        let value = json!({
            "steps": [{
                "action": {"type":"navigate","url":"/"},
                "pageIndex": 0,
                "type": "page-action"
            }]
        });
        let rows = flatten(&value);
        let root_children = rows
            .iter()
            .filter(|row| row.path.len() == 3 && row.path[..2] == ["steps", "0"])
            .map(|row| row.path[2].as_str())
            .collect::<Vec<_>>();
        assert_eq!(root_children, ["type", "pageIndex", "action"]);
    }

    #[test]
    fn collapsing_an_array_hides_its_descendants_until_expanded() {
        let value = json!({"steps":[{"type":"wait","duration":10}]});
        let collapsed_path = vec!["steps".to_string()];
        let collapsed = HashSet::from([collapsed_path.clone()]);
        let rows = flatten_collapsed(&value, &collapsed);

        assert!(
            rows.iter()
                .any(|row| row.path == collapsed_path && row.is_collapsed)
        );
        assert!(!rows.iter().any(|row| row.path == ["steps", "0"]));
        assert!(
            flatten_collapsed(&value, &HashSet::new())
                .iter()
                .any(|row| row.path == ["steps", "0", "duration"])
        );
    }

    #[test]
    fn external_files_are_grouped_as_a_directory_tree() {
        let root = PathBuf::from("workflows");
        let files = vec![
            root.join("scripts").join("task.js"),
            root.join("scripts").join("nested").join("shared.js"),
            root.join("data.json"),
        ];
        let rows = external_file_rows(&files, &root);

        assert_eq!(
            rows.iter()
                .map(|row| (row.label.as_str(), row.file_index, row.is_directory))
                .collect::<Vec<_>>(),
            [
                ("./workflows", None, true),
                ("data.json", Some(2), false),
                ("scripts", None, true),
                ("task.js", Some(0), false),
                ("nested", None, true),
                ("shared.js", Some(1), false),
            ]
        );
        assert_eq!(rows[1].prefix, "  ├─ ");
        assert_eq!(rows[4].prefix, "     └─ ");
    }

    #[test]
    fn method_field_offers_all_http_methods_as_choices() -> anyhow::Result<()> {
        let path = vec![
            "steps".to_string(),
            "0".to_string(),
            "action".to_string(),
            "method".to_string(),
        ];
        let Some(choices) = enum_choices(&path) else {
            anyhow::bail!("Method should offer enum choices");
        };
        assert_eq!(
            choices,
            vec![
                ("GET", json!("get")),
                ("DELETE", json!("delete")),
                ("POST", json!("post")),
                ("PUT", json!("put")),
                ("PATCH", json!("patch"))
            ]
        );
        let url_path = vec![
            "steps".to_string(),
            "0".to_string(),
            "action".to_string(),
            "url".to_string(),
        ];
        assert!(enum_choices(&url_path).is_none());
        Ok(())
    }

    #[test]
    fn json_object_field_flags_only_the_headers_map() {
        assert!(json_object_field(&[
            "steps".into(),
            "0".into(),
            "action".into(),
            "headers".into()
        ]));
        assert!(!json_object_field(&["steps".into(), "0".into()]));
        assert!(!json_object_field(&[
            "steps".into(),
            "0".into(),
            "action".into(),
            "url".into()
        ]));
        assert!(
            field_hint(&[
                "steps".into(),
                "0".into(),
                "action".into(),
                "headers".into()
            ])
            .is_some()
        );
    }

    // The matches below are intentionally exhaustive: adding a variant to any
    // of the workflow enum types breaks compilation until the templates and
    // these expectations are updated as well.

    fn step_type_names() -> Vec<&'static str> {
        WorkflowStepTypeDiscriminants::iter()
            .map(|step| match step {
                WorkflowStepTypeDiscriminants::PageAction => "page-action",
                WorkflowStepTypeDiscriminants::Agent => "agent",
                WorkflowStepTypeDiscriminants::SystemAction => "system-action",
                WorkflowStepTypeDiscriminants::Condition => "condition",
                WorkflowStepTypeDiscriminants::ForEach => "for-each",
                WorkflowStepTypeDiscriminants::RunProcedure => "run-procedure",
                WorkflowStepTypeDiscriminants::UpdateContext => "update-context",
                WorkflowStepTypeDiscriminants::Wait => "wait",
                WorkflowStepTypeDiscriminants::Abort => "abort",
            })
            .collect()
    }

    fn page_action_type_names() -> Vec<&'static str> {
        PageActionDiscriminants::iter()
            .map(|action| match action {
                PageActionDiscriminants::Navigate => "navigate",
                PageActionDiscriminants::Input => "input",
                PageActionDiscriminants::Click => "click",
                PageActionDiscriminants::Evaluate => "evaluate",
            })
            .collect()
    }

    fn system_action_type_names() -> Vec<&'static str> {
        SystemActionDiscriminants::iter()
            .map(|action| match action {
                SystemActionDiscriminants::OpenUrl => "open-url",
                SystemActionDiscriminants::Notify => "notify",
                SystemActionDiscriminants::RunCommand => "run-command",
                SystemActionDiscriminants::RestRequest => "rest-request",
            })
            .collect()
    }

    fn condition_type_names() -> Vec<&'static str> {
        ConditionDiscriminants::iter()
            .map(|condition| match condition {
                ConditionDiscriminants::MatchRegex => "match-regex",
                ConditionDiscriminants::Truthy => "truthy",
                ConditionDiscriminants::Equal => "equal",
                ConditionDiscriminants::HasElement => "has-element",
            })
            .collect()
    }

    fn iteration_items_type_names() -> Vec<&'static str> {
        IterationItemsDiscriminants::iter()
            .map(|items| match items {
                IterationItemsDiscriminants::File => "file",
            })
            .collect()
    }

    #[test]
    fn step_templates_cover_every_step_and_nested_variant() {
        let templates = step_templates();
        let nested_types = [
            page_action_type_names(),
            system_action_type_names(),
            condition_type_names(),
            iteration_items_type_names(),
        ];

        for step_type in step_type_names() {
            assert!(
                templates.iter().any(|(_, template)| {
                    template.get("type").and_then(Value::as_str) == Some(step_type)
                }),
                "Missing step template for {step_type}"
            );
        }
        for nested_types in &nested_types {
            for nested_type in nested_types {
                assert!(
                    templates.iter().any(|(_, template)| {
                        template
                            .get("action")
                            .or_else(|| template.get("condition"))
                            .or_else(|| template.get("items"))
                            .and_then(|nested| nested.get("type"))
                            .and_then(Value::as_str)
                            == Some(nested_type)
                    }),
                    "Missing template for nested type {nested_type}"
                );
            }
        }
    }

    #[test]
    fn variant_templates_cover_every_nested_variant() {
        let document = json!({
            "steps": [
                {"type":"page-action","pageIndex":0,"action":{"type":"navigate","url":""}},
                {"type":"system-action","action":{"type":"notify","message":""}},
                {"type":"condition","condition":{"type":"truthy","value":""},"then":[],"else":[]},
                {"type":"for-each","contextName":"item","items":{"type":"file","sourceFile":"data.json"},"order":"default","preserveContext":false,"steps":[],"onError":null}
            ]
        });

        assert_template_types(
            variant_templates(&["steps".into(), "0".into(), "action".into()], &document).as_ref(),
            &page_action_type_names(),
            "page-action action",
        );
        assert_template_types(
            variant_templates(&["steps".into(), "1".into(), "action".into()], &document).as_ref(),
            &system_action_type_names(),
            "system-action action",
        );
        assert_template_types(
            variant_templates(&["steps".into(), "2".into(), "condition".into()], &document)
                .as_ref(),
            &condition_type_names(),
            "condition",
        );
        assert_template_types(
            variant_templates(&["steps".into(), "3".into(), "items".into()], &document).as_ref(),
            &iteration_items_type_names(),
            "items",
        );
    }

    fn assert_template_types(
        templates: Option<&Vec<(&'static str, Value)>>,
        expected_types: &[&'static str],
        field: &str,
    ) {
        assert!(
            templates.is_some(),
            "No variant templates offered for {field}"
        );
        let Some(templates) = templates else {
            return;
        };
        let offered_types: Vec<&str> = templates
            .iter()
            .filter_map(|(_, template)| template.get("type").and_then(Value::as_str))
            .collect();
        for expected in expected_types {
            assert!(
                offered_types.contains(expected),
                "Missing {field} template for {expected}"
            );
        }
        assert_eq!(offered_types.len(), templates.len());
    }
}
