use anyhow::Result;
use documented::DocumentedFields;
use serde_json::Value;
use std::path::Path;

#[derive(Debug, Clone)]
pub(crate) struct ConfigDocument {
    pub(crate) document: Value,
    pub(crate) baseline: Value,
    pub(crate) error: Option<String>,
    pub(crate) exists: bool,
}

pub(crate) async fn load(path: &Path, load_error: Option<String>) -> Result<ConfigDocument> {
    if !path.exists() {
        let document = default_document()?;
        return Ok(ConfigDocument {
            baseline: document.clone(),
            document,
            error: None,
            exists: false,
        });
    }

    let content = match tokio::fs::read_to_string(path).await {
        Ok(content) => content,
        Err(error) => {
            let document = default_document()?;
            return Ok(ConfigDocument {
                document: document.clone(),
                baseline: document,
                error: Some(format!(
                    "Cannot read config file {}: {error}",
                    path.display()
                )),
                exists: true,
            });
        }
    };

    let parsed = config::parse_jsonc(&content);
    let error = parsed
        .as_ref()
        .err()
        .map(|error| load_error.unwrap_or_else(|| format!("{error:#}")));
    let document = match parsed {
        Ok(_) => {
            let value = jsonc_parser::parse_to_serde_value::<Value>(
                &content,
                &jsonc_parser::ParseOptions::default(),
            )?;
            document_with_defaults(value)?
        }
        Err(_) => default_document()?,
    };

    Ok(ConfigDocument {
        baseline: document.clone(),
        document,
        error,
        exists: true,
    })
}

pub(crate) fn default_document() -> Result<Value> {
    document_with_defaults(serde_json::to_value(config::Config::default())?)
}

pub(crate) fn document_with_defaults(mut document: Value) -> Result<Value> {
    let defaults = serde_json::to_value(config::Config::default())?;
    fill_missing_fields(&mut document, &defaults);
    expand_colors(&mut document)?;
    Ok(document)
}

pub(crate) fn field_description(path: &[String]) -> Option<&'static str> {
    let (names, docs, field) = match path {
        [field] => (
            config::Config::FIELD_NAMES,
            config::Config::FIELD_DOCS,
            field.as_str(),
        ),
        [section, field] if section == "browser" => (
            config::BrowserConfig::FIELD_NAMES,
            config::BrowserConfig::FIELD_DOCS,
            field.as_str(),
        ),
        [section, field] if section == "agent" => (
            config::AgentConfig::FIELD_NAMES,
            config::AgentConfig::FIELD_DOCS,
            field.as_str(),
        ),
        [section, field] if section == "tuiColors" => (
            config::HexColorsConfig::FIELD_NAMES,
            config::HexColorsConfig::FIELD_DOCS,
            field.as_str(),
        ),
        _ => return None,
    };
    names
        .iter()
        .position(|name| *name == field)
        .and_then(|index| docs.get(index).copied())
}

pub(crate) fn is_optional_string(path: &[String]) -> bool {
    matches!(
        path,
        [section, field]
            if (section == "browser"
                && matches!(
                    field.as_str(),
                    "executablePath" | "userDataDir" | "downloadsDir" | "cdpUrl" | "proxy"
                ))
                || (section == "tuiColors"
                    && config::HexColorsConfig::FIELD_NAMES.contains(&field.as_str()))
    )
}

pub(crate) fn reset_optional_colors(document: &mut Value) {
    let Some(colors) = document.get_mut("tuiColors") else {
        return;
    };
    if colors
        .as_object()
        .is_some_and(|object| object.values().all(Value::is_null))
    {
        *colors = Value::Null;
    }
}

pub(crate) fn default_colors_object() -> Result<Value> {
    Ok(serde_json::to_value(config::HexColorsConfig::default())?)
}

fn expand_colors(document: &mut Value) -> Result<()> {
    let Some(object) = document.as_object_mut() else {
        return Ok(());
    };
    let defaults = default_colors_object()?;
    match object.get_mut("tuiColors") {
        Some(Value::Null) => {
            object.insert("tuiColors".to_string(), defaults);
        }
        Some(colors @ Value::Object(_)) => fill_missing_fields(colors, &defaults),
        _ => {}
    }
    Ok(())
}

fn fill_missing_fields(document: &mut Value, defaults: &Value) {
    match (document, defaults) {
        (Value::Object(document), Value::Object(defaults)) => {
            for (key, default) in defaults {
                if let Some(value) = document.get_mut(key) {
                    fill_missing_fields(value, default);
                } else {
                    document.insert(key.clone(), default.clone());
                }
            }
        }
        (Value::Array(document), Value::Array(defaults)) => {
            for (value, default) in document.iter_mut().zip(defaults) {
                fill_missing_fields(value, default);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use crate::tree::{TreeRow, flatten_collapsed};

    use super::{
        default_document, document_with_defaults, expand_colors, field_description,
        fill_missing_fields, is_optional_string, load, reset_optional_colors,
    };
    use serde_json::{Value, json};
    use std::collections::HashSet;

    fn path(parts: &[&str]) -> Vec<String> {
        parts.iter().map(|part| (*part).to_string()).collect()
    }

    fn flatten(value: &serde_json::Value) -> Vec<TreeRow> {
        flatten_collapsed(value, &HashSet::new())
    }

    #[test]
    fn default_document_exposes_all_nested_config_fields_and_documentation() -> anyhow::Result<()> {
        let document = default_document()?;
        let rows = flatten(&document);

        for path in [
            ["workflowsDirectory"].as_slice(),
            ["browser", "headless"].as_slice(),
            ["browser", "executablePath"].as_slice(),
            ["agent", "apiKey"].as_slice(),
            ["tuiColors", "accent"].as_slice(),
        ] {
            assert!(
                rows.iter()
                    .any(|row| row.path.iter().map(String::as_str).eq(path.iter().copied())),
                "Missing config field path {path:?}"
            );
            assert!(
                field_description(
                    &path
                        .iter()
                        .map(|part| (*part).to_string())
                        .collect::<Vec<_>>()
                )
                .is_some_and(|description| !description.is_empty()),
                "Missing documentation for {path:?}"
            );
        }
        Ok(())
    }

    #[tokio::test]
    async fn loaded_config_is_completed_with_default_fields() -> anyhow::Result<()> {
        let directory = tempfile::tempdir()?;
        let path = directory.path().join("config.jsonc");
        tokio::fs::write(
            &path,
            r##"{"workflowsDirectory":"./custom","browser":{"headless":true},"tuiColors":{"accent":"#abc"}}"##,
        )
        .await?;

        let state = load(&path, None).await?;
        assert!(state.error.is_none());
        assert!(state.exists);
        assert_eq!(state.document["browser"]["headless"], true);
        assert_eq!(state.document["browser"]["executablePath"], Value::Null);
        assert_eq!(state.document["agent"]["apiKey"], "");
        assert_eq!(state.document["tuiColors"]["accent"], "#abc");
        assert!(state.document["tuiColors"]["background"].is_null());
        Ok(())
    }

    #[tokio::test]
    async fn invalid_config_is_reported_with_an_editable_default_structure() -> anyhow::Result<()> {
        let directory = tempfile::tempdir()?;
        let path = directory.path().join("config.jsonc");
        tokio::fs::write(&path, r#"{"browser":false}"#).await?;

        let state = load(&path, Some("Config could not be loaded".to_string())).await?;
        assert!(
            state
                .error
                .as_deref()
                .is_some_and(|error| error.contains("Config could not be loaded"))
        );
        assert_eq!(state.document["browser"]["headless"], false);
        assert_eq!(state.document["agent"]["model"], "");
        Ok(())
    }

    #[tokio::test]
    async fn missing_config_uses_default_values_without_marking_file_initialized()
    -> anyhow::Result<()> {
        let directory = tempfile::tempdir()?;
        let path = directory.path().join("missing.jsonc");

        let state = load(&path, None).await?;
        assert!(!state.exists);
        assert!(state.error.is_none());
        assert_eq!(state.document["workflowsDirectory"], "./workflows");
        Ok(())
    }

    #[test]
    fn is_optional_string_accepts_optional_browser_fields() {
        for field in [
            "executablePath",
            "userDataDir",
            "downloadsDir",
            "cdpUrl",
            "proxy",
        ] {
            assert!(
                is_optional_string(&path(&["browser", field])),
                "browser.{field} should be an optional string"
            );
        }
    }

    #[test]
    fn is_optional_string_accepts_every_color_field() {
        for field in [
            "background",
            "accent",
            "mutedForeground",
            "successForeground",
        ] {
            assert!(
                is_optional_string(&path(&["tuiColors", field])),
                "tuiColors.{field} should be an optional string"
            );
        }
    }

    #[test]
    fn is_optional_string_rejects_required_and_unknown_fields() {
        assert!(!is_optional_string(&path(&["browser", "headless"])));
        assert!(!is_optional_string(&path(&["browser", "unknown"])));
        assert!(!is_optional_string(&path(&["tuiColors", "unknown"])));
        assert!(!is_optional_string(&path(&["agent", "model"])));
        assert!(!is_optional_string(&path(&["workflowsDirectory"])));
        assert!(!is_optional_string(&path(&["browser"])));
        assert!(!is_optional_string(&[]));
    }

    #[test]
    fn reset_optional_colors_collapses_all_null_colors_to_null() {
        let mut document = json!({"tuiColors": {"accent": null, "border": null}});
        reset_optional_colors(&mut document);
        assert_eq!(document["tuiColors"], Value::Null);
    }

    #[test]
    fn reset_optional_colors_keeps_colors_with_a_value() {
        let mut document = json!({"tuiColors": {"accent": "#abc", "border": null}});
        reset_optional_colors(&mut document);
        assert_eq!(document["tuiColors"]["accent"], "#abc");
        assert!(document["tuiColors"]["border"].is_null());
    }

    #[test]
    fn reset_optional_colors_ignores_documents_without_colors() {
        let mut document = json!({"browser": {"headless": true}});
        let expected = document.clone();
        reset_optional_colors(&mut document);
        assert_eq!(document, expected);
    }

    #[test]
    fn expand_colors_replaces_null_colors_with_default_object() -> anyhow::Result<()> {
        let mut document = json!({"tuiColors": null});
        expand_colors(&mut document)?;
        assert!(document["tuiColors"].is_object());
        assert!(document["tuiColors"]["accent"].is_null());
        assert!(document["tuiColors"]["successForeground"].is_null());
        Ok(())
    }

    #[test]
    fn expand_colors_fills_missing_color_keys_and_keeps_existing_ones() -> anyhow::Result<()> {
        let mut document = json!({"tuiColors": {"accent": "#abc"}});
        expand_colors(&mut document)?;
        assert_eq!(document["tuiColors"]["accent"], "#abc");
        assert!(document["tuiColors"]["background"].is_null());
        Ok(())
    }

    #[test]
    fn expand_colors_leaves_non_object_documents_untouched() -> anyhow::Result<()> {
        let mut document = json!([1, 2]);
        expand_colors(&mut document)?;
        assert_eq!(document, json!([1, 2]));
        Ok(())
    }

    #[test]
    fn fill_missing_fields_inserts_missing_keys_recursively() {
        let mut document = json!({"a": {"x": 1}});
        fill_missing_fields(&mut document, &json!({"a": {"x": 0, "y": 2}, "b": 3}));
        assert_eq!(document, json!({"a": {"x": 1, "y": 2}, "b": 3}));
    }

    #[test]
    fn fill_missing_fields_completes_array_items_by_position_only() {
        let mut document = json!({"items": [{"a": 1}, {"a": 2}, {"a": 3}]});
        fill_missing_fields(&mut document, &json!({"items": [{"a": 0, "b": 9}]}));
        assert_eq!(
            document,
            json!({"items": [{"a": 1, "b": 9}, {"a": 2}, {"a": 3}]})
        );
    }

    #[test]
    fn fill_missing_fields_does_not_override_values_of_different_types() {
        let mut document = json!({"a": "text"});
        fill_missing_fields(&mut document, &json!({"a": {"x": 1}}));
        assert_eq!(document, json!({"a": "text"}));
    }

    #[test]
    fn document_with_defaults_keeps_user_values_and_expands_null_colors() -> anyhow::Result<()> {
        let document = document_with_defaults(json!({
            "workflowsDirectory": "./custom",
            "tuiColors": null
        }))?;
        assert_eq!(document["workflowsDirectory"], "./custom");
        assert_eq!(document["browser"]["headless"], false);
        assert!(document["tuiColors"].is_object());
        Ok(())
    }
}
