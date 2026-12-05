#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use agent::{
    Action, AgentHistoryItem, AgentHistoryList, AgentOutput, AgentStepState,
    InteractedElementMetadata, substitute_variables_in_history,
};
use std::collections::HashMap;

#[test]
fn test_all_input_types_detection() {
    let types = [
        ("email", "test@example.com", "email", Some("email")),
        ("tel", "+1234567890", "phone", Some("phone")),
        ("date", "2025-01-01", "date", Some("date")),
        ("number", "42", "number", Some("number")),
        ("url", "https://example.com", "url", Some("url")),
    ];

    for (input_type, val, expected_name, expected_fmt) in types {
        let mut attrs = HashMap::new();
        attrs.insert("type".into(), input_type.into());

        let history = AgentHistoryList {
            items: vec![AgentHistoryItem {
                model_output: Some(AgentOutput {
                    action: vec![Action::Input {
                        index: 1,
                        text: val.into(),
                    }],
                    ..Default::default()
                }),
                state: Some(AgentStepState {
                    interacted_element: Some(vec![InteractedElementMetadata {
                        index: 1,
                        tag: "input".into(),
                        attributes: attrs,
                    }]),
                    ..Default::default()
                }),
                ..Default::default()
            }],
        };

        let vars = history.detect_variables();
        assert!(
            vars.contains_key(expected_name),
            "Expected variable {expected_name} for type {input_type}"
        );
        let var = vars.get(expected_name).expect("variable should exist");
        assert_eq!(var.original_value, val);
        assert_eq!(var.format.as_deref(), expected_fmt);
    }
}

#[test]
fn test_semantic_attributes_detection() {
    let cases = [
        ("shipping_street_addr", "123 Main St", "shipping_address"),
        ("billing_address_line1", "456 Oak Ave", "billing_address"),
        ("customer_first_name", "Alice", "first_name"),
        ("customer_last_name", "Smith", "last_name"),
        ("postal_code", "90210", "zip_code"),
        ("company_name", "Acme Corp", "company"),
        ("order_comment", "Leave at porch", "comment"),
    ];

    for (id_attr, val, expected_name) in cases {
        let mut attrs = HashMap::new();
        attrs.insert("id".into(), id_attr.into());

        let history = AgentHistoryList {
            items: vec![AgentHistoryItem {
                model_output: Some(AgentOutput {
                    action: vec![Action::Input {
                        index: 1,
                        text: val.into(),
                    }],
                    ..Default::default()
                }),
                state: Some(AgentStepState {
                    interacted_element: Some(vec![InteractedElementMetadata {
                        index: 1,
                        tag: "input".into(),
                        attributes: attrs,
                    }]),
                    ..Default::default()
                }),
                ..Default::default()
            }],
        };

        let vars = history.detect_variables();
        assert!(
            vars.contains_key(expected_name),
            "Expected {expected_name} for attr {id_attr}"
        );
    }
}

#[test]
fn test_duplicate_variable_naming() {
    let mut attrs1 = HashMap::new();
    attrs1.insert("name".into(), "first_name".into());

    let mut attrs2 = HashMap::new();
    attrs2.insert("name".into(), "first_name".into());

    let history = AgentHistoryList {
        items: vec![
            AgentHistoryItem {
                model_output: Some(AgentOutput {
                    action: vec![Action::Input {
                        index: 1,
                        text: "Bob".into(),
                    }],
                    ..Default::default()
                }),
                state: Some(AgentStepState {
                    interacted_element: Some(vec![InteractedElementMetadata {
                        index: 1,
                        tag: "input".into(),
                        attributes: attrs1,
                    }]),
                    ..Default::default()
                }),
                ..Default::default()
            },
            AgentHistoryItem {
                model_output: Some(AgentOutput {
                    action: vec![Action::Input {
                        index: 2,
                        text: "Charlie".into(),
                    }],
                    ..Default::default()
                }),
                state: Some(AgentStepState {
                    interacted_element: Some(vec![InteractedElementMetadata {
                        index: 2,
                        tag: "input".into(),
                        attributes: attrs2,
                    }]),
                    ..Default::default()
                }),
                ..Default::default()
            },
        ],
    };

    let vars = history.detect_variables();
    assert_eq!(vars.len(), 2);
    assert!(vars.contains_key("first_name"));
    assert!(vars.contains_key("first_name_2"));
    assert_eq!(vars.get("first_name").expect("first_name should exist").original_value, "Bob");
    assert_eq!(vars.get("first_name_2").expect("first_name_2 should exist").original_value, "Charlie");
}

#[test]
fn test_substitute_variables_partial_and_nested() {
    let history = AgentHistoryList {
        items: vec![AgentHistoryItem {
            model_output: Some(AgentOutput {
                action: vec![
                    Action::Input {
                        index: 1,
                        text: "user@example.com".into(),
                    },
                    Action::Input {
                        index: 2,
                        text: "1990-05-20".into(),
                    },
                    Action::Custom(serde_json::json!({
                        "query": "user@example.com",
                        "nested": { "text": "user@example.com" }
                    })),
                ],
                ..Default::default()
            }),
            ..Default::default()
        }],
    };

    let mut subs = HashMap::new();
    subs.insert("email".into(), "newuser@domain.org".into());

    let modified = substitute_variables_in_history(&history, &subs);
    let actions = &modified.items[0].model_output.as_ref().expect("model_output should exist").action;

    match &actions[0] {
        Action::Input { text, .. } => assert_eq!(text, "newuser@domain.org"),
        other => panic!("Expected Input, got {:?}", other),
    }
    // Date was not substituted
    match &actions[1] {
        Action::Input { text, .. } => assert_eq!(text, "1990-05-20"),
        other => panic!("Expected Input, got {:?}", other),
    }
    // Nested json values were substituted
    match &actions[2] {
        Action::Custom(val) => {
            assert_eq!(val["query"], "newuser@domain.org");
            assert_eq!(val["nested"]["text"], "newuser@domain.org");
        }
        other => panic!("Expected Custom, got {:?}", other),
    }
}
