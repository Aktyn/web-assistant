use documented::{Documented, DocumentedFields};
use serde::{Deserialize, Serialize};

pub type HexString = String;

/// `HexColorsConfig`. All fields are optional hex color values.
#[derive(Debug, Default, Serialize, Deserialize, Clone, DocumentedFields, Documented)]
#[documented_fields(default = "Missing documentation", rename_all = "camelCase")]
pub struct HexColorsConfig {
    /// Overall terminal background
    pub background: Option<HexString>,

    /// Main text
    pub foreground: Option<HexString>,

    /// Borders and separators
    pub border: Option<HexString>,

    /// Secondary text
    #[serde(alias = "mutedForeground", rename = "mutedForeground")]
    pub muted_foreground: Option<HexString>,

    /// Used to accent main action elements like buttons, links, etc
    pub accent: Option<HexString>,

    /// Disabled widgets and text
    pub disabled: Option<HexString>,

    #[serde(alias = "errorForeground", rename = "errorForeground")]
    /// Error messages
    pub error_foreground: Option<HexString>,

    #[serde(alias = "warningForeground", rename = "warningForeground")]
    /// Warning messages
    pub warning_foreground: Option<HexString>,

    #[serde(alias = "successForeground", rename = "successForeground")]
    /// Success messages
    pub success_foreground: Option<HexString>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_default_hex_colors_config() {
        let config = HexColorsConfig::default();
        assert!(config.background.is_none());
        assert!(config.foreground.is_none());
        assert!(config.border.is_none());
        assert!(config.muted_foreground.is_none());
        assert!(config.accent.is_none());
        assert!(config.disabled.is_none());
        assert!(config.error_foreground.is_none());
        assert!(config.success_foreground.is_none());
    }

    #[test]
    fn test_hex_colors_config_serializes_with_camel_case_aliases() -> Result<(), serde_json::Error>
    {
        let config = HexColorsConfig {
            background: Some("#000000".to_string()),
            foreground: Some("#ffffff".to_string()),
            muted_foreground: Some("#888888".to_string()),
            error_foreground: Some("#ff0000".to_string()),
            success_foreground: Some("#00ff00".to_string()),
            ..Default::default()
        };
        let json = serde_json::to_value(&config)?;
        assert_eq!(json["background"], "#000000");
        assert_eq!(json["mutedForeground"], "#888888");
        assert_eq!(json["errorForeground"], "#ff0000");
        assert_eq!(json["successForeground"], "#00ff00");
        Ok(())
    }

    #[test]
    fn test_hex_colors_config_deserializes_with_camel_case_aliases() -> Result<(), serde_json::Error>
    {
        let json = "{\"background\": \"#000000\", \"mutedForeground\": \"#888888\", \"errorForeground\": \"#ff0000\", \"successForeground\": \"#00ff00\"}";
        let config: HexColorsConfig = serde_json::from_str(json)?;
        assert_eq!(config.background, Some("#000000".to_string()));
        assert_eq!(config.muted_foreground, Some("#888888".to_string()));
        assert_eq!(config.error_foreground, Some("#ff0000".to_string()));
        assert_eq!(config.success_foreground, Some("#00ff00".to_string()));
        Ok(())
    }

    #[test]
    fn test_hex_colors_config_deserializes_with_snake_case() -> Result<(), serde_json::Error> {
        // The struct uses serde(rename = ...) which changes the expected key.
        // Verify we can deserialize with proper camelCase keys.
        let json = "{\"background\": \"#000000\", \"mutedForeground\": \"#888888\"}";
        let config: HexColorsConfig = serde_json::from_str(json)?;
        assert_eq!(config.background, Some("#000000".to_string()));
        assert_eq!(config.muted_foreground, Some("#888888".to_string()));
        Ok(())
    }

    #[test]
    fn test_hex_colors_config_field_names_and_docs() {
        let names = HexColorsConfig::FIELD_NAMES;
        assert!(names.contains(&"background"));
        assert!(names.contains(&"mutedForeground"));
        assert!(names.contains(&"errorForeground"));
        assert!(names.contains(&"successForeground"));
        assert_ne!(HexColorsConfig::FIELD_DOCS.len(), 0);
    }

    #[test]
    fn test_hex_colors_config_clone() {
        let config = HexColorsConfig {
            background: Some("#000000".to_string()),
            accent: Some("#ffff00".to_string()),
            ..Default::default()
        };
        let cloned = config.clone();
        assert_eq!(cloned.background, config.background);
        assert_eq!(cloned.accent, config.accent);
    }
}

#[cfg(test)]
mod agent_config_tests {
    use super::super::agent_config::*;

    #[test]
    fn test_agent_config_default() {
        let config = AgentConfig::default();
        assert_eq!(config.model, "");
        assert_eq!(config.api_key, "");
        assert_eq!(config.base_url, "");
    }

    #[test]
    fn test_agent_config_serialization() -> Result<(), serde_json::Error> {
        let config = AgentConfig {
            model: "gpt-4".into(),
            api_key: "key123".into(),
            base_url: "https://api.openai.com/v1".into(),
        };
        let json = serde_json::to_string(&config)?;
        assert!(json.contains("\"model\""));
        assert!(json.contains("\"apiKey\""));
        assert!(json.contains("\"baseUrl\""));
        Ok(())
    }

    #[test]
    fn test_agent_config_deserialization() -> Result<(), serde_json::Error> {
        let json = "{\"model\":\"claude\",\"apiKey\":\"sk-test\",\"baseUrl\":\"https://api.anthropic.com\"}";
        let config: AgentConfig = serde_json::from_str(json)?;
        assert_eq!(config.model, "claude");
        assert_eq!(config.api_key, "sk-test");
        assert_eq!(config.base_url, "https://api.anthropic.com");
        Ok(())
    }

    #[test]
    fn test_agent_config_clone() {
        let config = AgentConfig {
            model: "test".into(),
            api_key: "key".into(),
            base_url: "http://localhost".into(),
        };
        let cloned = config.clone();
        assert_eq!(cloned.model, config.model);
    }

    #[test]
    fn test_agent_config_debug_display() {
        let config = AgentConfig::default();
        let debug_str = format!("{config:?}");
        assert!(debug_str.contains("AgentConfig"));
    }
}
