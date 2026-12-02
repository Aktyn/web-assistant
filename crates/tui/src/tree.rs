use serde_json::{Value, json};

#[derive(Debug, Clone)]
pub(crate) struct TreeRow {
    pub(crate) path: Vec<String>,
    pub(crate) label: String,
    pub(crate) preview: String,
    pub(crate) depth: usize,
    pub(crate) is_container: bool,
}

pub(crate) fn flatten(value: &Value) -> Vec<TreeRow> {
    let mut rows = Vec::new();
    if let Value::Object(object) = value {
        for (key, child) in object {
            flatten_node(
                child,
                std::slice::from_ref(key),
                &humanize_label(key),
                0,
                &mut rows,
            );
        }
    } else {
        flatten_node(value, &[], "Workflow", 0, &mut rows);
    }
    rows
}

fn flatten_node(
    value: &Value,
    path: &[String],
    label: &str,
    depth: usize,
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
    rows.push(TreeRow {
        path: path.to_vec(),
        label: label.to_string(),
        preview,
        depth,
        is_container,
    });

    match value {
        Value::Object(object) => {
            for (key, child) in object {
                let mut child_path = path.to_vec();
                child_path.push(key.clone());
                flatten_node(child, &child_path, &humanize_label(key), depth + 1, rows);
            }
        }
        Value::Array(array) => {
            for (index, child) in array.iter().enumerate() {
                let key = index.to_string();
                let mut child_path = path.to_vec();
                child_path.push(key.clone());
                flatten_node(child, &child_path, &format!("[{index}]"), depth + 1, rows);
            }
        }
        _ => {}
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

pub(crate) fn step_templates() -> [(&'static str, Value); 16] {
    [
        (
            "Page action · Navigate",
            json!({"type":"page-action","pageIndex":0,"action":{"type":"navigate","url":""}}),
        ),
        (
            "Page action · Input",
            json!({"type":"page-action","pageIndex":0,"action":{"type":"input","selector":"","value":""}}),
        ),
        (
            "Page action · Click",
            json!({"type":"page-action","pageIndex":0,"action":{"type":"click","selector":"","waitForNavigation":false}}),
        ),
        (
            "Page action · Evaluate JavaScript",
            json!({"type":"page-action","pageIndex":0,"action":{"type":"evaluate","script":"","contextName":null}}),
        ),
        (
            "Agent",
            json!({"type":"agent","task":"","maxSteps":64,"historyOutput":null,"promptMode":"standard"}),
        ),
        (
            "System action · Notify",
            json!({"type":"system-action","action":{"type":"notify","message":""}}),
        ),
        (
            "System action · Open URL",
            json!({"type":"system-action","action":{"type":"open-url","url":""}}),
        ),
        (
            "Condition · Truthy",
            json!({"type":"condition","condition":{"type":"truthy","value":""},"then":[],"else":[]}),
        ),
        (
            "Condition · Equal",
            json!({"type":"condition","condition":{"type":"equal","left":"","right":""},"then":[],"else":[]}),
        ),
        (
            "Condition · Match regex",
            json!({"type":"condition","condition":{"type":"match-regex","value":"","pattern":""},"then":[],"else":[]}),
        ),
        (
            "Condition · Has element",
            json!({"type":"condition","condition":{"type":"has-element","selector":""},"then":[],"else":[]}),
        ),
        (
            "For each · file iterator",
            json!({"type":"for-each","contextName":"item","items":{"type":"file","sourceFile":"data.json"},"order":"default","preserveContext":false,"steps":[],"onError":null}),
        ),
        (
            "Run procedure",
            json!({"type":"run-procedure","procedure":""}),
        ),
        (
            "Update context",
            json!({"type":"update-context","key":"","value":null}),
        ),
        ("Wait", json!({"type":"wait","duration":1000})),
        ("Abort", json!({"type":"abort","message":""})),
    ]
}

pub(crate) fn enum_choices(path: &[String]) -> Option<Vec<(&'static str, Value)>> {
    match path.last()?.as_str() {
        "promptMode" => Some(vec![
            ("Standard", json!("standard")),
            ("No thinking", json!("no-thinking")),
            ("Flash", json!("flash")),
        ]),
        "order" => Some(vec![
            ("Default", json!("default")),
            ("Reversed", json!("reversed")),
            ("Random", json!("random")),
        ]),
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
        "contextName" => parent.get("type").and_then(Value::as_str) == Some("evaluate"),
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
        _ => None,
    }
}

pub(crate) fn variant_templates(
    path: &[String],
    value: &Value,
) -> Option<Vec<(&'static str, Value)>> {
    let field = path.last()?;
    if field == "action" {
        let parent = get_at_path(value, &path[..path.len().saturating_sub(1)])?;
        if parent.get("type").and_then(Value::as_str) == Some("page-action") {
            return Some(vec![
                ("Navigate", json!({"type":"navigate","url":""})),
                ("Input", json!({"type":"input","selector":"","value":""})),
                (
                    "Click",
                    json!({"type":"click","selector":"","waitForNavigation":false}),
                ),
                (
                    "Evaluate",
                    json!({"type":"evaluate","script":"","contextName":null}),
                ),
            ]);
        }
        return Some(vec![
            ("Notify", json!({"type":"notify","message":""})),
            ("Open URL", json!({"type":"open-url","url":""})),
        ]);
    }
    match field.as_str() {
        "condition" => Some(vec![
            ("Truthy", json!({"type":"truthy","value":""})),
            ("Equal", json!({"type":"equal","left":"","right":""})),
            (
                "Match regex",
                json!({"type":"match-regex","value":"","pattern":""}),
            ),
            ("Has element", json!({"type":"has-element","selector":""})),
        ]),
        "items" => Some(vec![(
            "File iterator",
            json!({"type":"file","sourceFile":"data.json"}),
        )]),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::{
        append_at_path, flatten, get_at_path, move_array_item_at_path, remove_array_item_at_path,
    };
    use serde_json::json;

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
}
