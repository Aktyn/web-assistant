use std::str::FromStr;
use std::sync::OnceLock;

use ratatui::style::Color;
use syntect::highlighting::{
    FontStyle, ScopeSelectors, StyleModifier, Theme, ThemeItem, ThemeSettings,
};
use syntect::parsing::SyntaxSet;
use tui_syntax_highlight::Highlighter;

use crate::ui;

static SYNTAX_SET: OnceLock<SyntaxSet> = OnceLock::new();

fn syntax_set() -> &'static SyntaxSet {
    SYNTAX_SET.get_or_init(SyntaxSet::load_defaults_newlines)
}

/// Builds a syntect [`Theme`] from the configured TUI palette so highlighted
/// code uses the same colors as the rest of the interface.
fn create_palette_theme() -> Theme {
    let palette = ui::palette();

    let to_syntect_color = |color: Color| -> syntect::highlighting::Color {
        match color {
            Color::Rgb(r, g, b) => syntect::highlighting::Color { r, g, b, a: 255 },
            _ => syntect::highlighting::Color {
                r: 236,
                g: 239,
                b: 241,
                a: 255,
            },
        }
    };

    let to_style = |color: Color, font_style: FontStyle| StyleModifier {
        foreground: Some(to_syntect_color(color)),
        background: None,
        font_style: Some(font_style),
    };

    Theme {
        name: Some("TUI palette".to_string()),
        author: None,
        settings: ThemeSettings {
            background: Some(syntect::highlighting::Color {
                r: 0,
                g: 0,
                b: 0,
                // alpha 1 means "no color" for the tui converter, so spans
                // stay transparent and inherit the pane background
                a: 1,
            }),
            foreground: Some(to_syntect_color(palette.foreground)),
            caret: Some(to_syntect_color(palette.accent)),
            accent: Some(to_syntect_color(palette.accent)),
            gutter_foreground: Some(to_syntect_color(palette.muted_foreground)),
            ..Default::default()
        },
        scopes: vec![
            (
                "comment",
                to_style(palette.muted_foreground, FontStyle::ITALIC),
            ),
            (
                "string",
                to_style(palette.success_foreground, FontStyle::empty()),
            ),
            (
                "constant.numeric",
                to_style(palette.warning_foreground, FontStyle::empty()),
            ),
            (
                "constant.language",
                to_style(palette.warning_foreground, FontStyle::BOLD),
            ),
            ("keyword", to_style(palette.accent, FontStyle::BOLD)),
            (
                "keyword.operator",
                to_style(palette.accent, FontStyle::empty()),
            ),
            ("storage", to_style(palette.accent, FontStyle::BOLD)),
            (
                "entity.name.function",
                to_style(palette.accent, FontStyle::BOLD),
            ),
            (
                "entity.name.type",
                to_style(palette.warning_foreground, FontStyle::BOLD),
            ),
            (
                "meta.structure.dictionary.key string.quoted.double",
                to_style(palette.accent, FontStyle::BOLD),
            ),
            ("variable", to_style(palette.foreground, FontStyle::empty())),
            (
                "punctuation",
                to_style(palette.muted_foreground, FontStyle::empty()),
            ),
            (
                "invalid",
                to_style(palette.error_foreground, FontStyle::BOLD),
            ),
        ]
        .into_iter()
        .map(|(scope, style)| ThemeItem {
            scope: ScopeSelectors::from_str(scope).unwrap_or_default(),
            style,
        })
        .collect(),
    }
}

pub fn highlighter() -> Highlighter {
    Highlighter::new(create_palette_theme())
}

pub fn detect_syntax(
    path: &std::path::Path,
    content: &str,
) -> Option<&'static syntect::parsing::SyntaxReference> {
    let extension = path
        .extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| match ext {
            "jsonc" => "json",
            "mjs" | "cjs" => "js",
            other => other,
        });
    if let Some(ext) = extension
        && let Some(syntax) = syntax_set().find_syntax_by_extension(ext)
    {
        return Some(syntax);
    }

    let first_line = content.lines().next().unwrap_or("");
    if first_line.starts_with("#!")
        && let Some(syntax) = syntax_set().find_syntax_by_first_line(first_line)
    {
        return Some(syntax);
    }

    None
}

#[must_use]
pub fn highlight_code(content: &str, path: &std::path::Path) -> ratatui::text::Text<'static> {
    let Some(syntax) = detect_syntax(path, content) else {
        return ratatui::text::Text::from(content.to_string());
    };
    highlighter()
        .highlight_lines(
            syntect::util::LinesWithEndings::from(content),
            syntax,
            syntax_set(),
        )
        .unwrap_or_else(|_| ratatui::text::Text::from(content.to_string()))
}

#[must_use]
pub fn highlight_code_lang(content: &str, lang: &str) -> ratatui::text::Text<'static> {
    let Some(syntax) = syntax_set().find_syntax_by_token(lang) else {
        return ratatui::text::Text::from(content.to_string());
    };
    highlighter()
        .line_numbers(false)
        .highlight_lines(
            syntect::util::LinesWithEndings::from(content),
            syntax,
            syntax_set(),
        )
        .unwrap_or_else(|_| ratatui::text::Text::from(content.to_string()))
}

/// Highlights every source line of `content` (including a trailing empty line
/// when the content ends with a newline) without line numbers, so the result
/// aligns with `content.split('\n')`.
pub(crate) fn highlighted_lines(
    content: &str,
    path: &std::path::Path,
) -> Option<Vec<ratatui::text::Line<'static>>> {
    let syntax = detect_syntax(path, content)?;
    let source: Vec<String> = content
        .split('\n')
        .map(|line| format!("{line}\n"))
        .collect();
    let text = highlighter().line_numbers(false).highlight_lines(
        source.iter().map(std::string::String::as_str),
        syntax,
        syntax_set(),
    );
    let Ok(text) = text else {
        return None;
    };
    Some(text.lines)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_styled(result: &ratatui::text::Text<'static>) {
        use ratatui::style::Style;
        assert!(
            result
                .lines
                .iter()
                .any(|line| line.spans.iter().any(|span| span.style != Style::default()))
        );
    }

    #[test]
    fn test_highlight_javascript() {
        assert!(syntax_set().find_syntax_by_extension("js").is_some());
        assert!(syntax_set().find_syntax_by_token("js").is_some());
        let code = r#"const x = 42;
function foo() {
    return "hello";
}"#;
        let result = highlight_code_lang(code, "js");
        assert_styled(&result);
    }

    #[test]
    fn test_highlight_json() {
        assert!(syntax_set().find_syntax_by_extension("json").is_some());
        assert!(syntax_set().find_syntax_by_token("json").is_some());
        let code = r#"{"key": "value", "num": 123}"#;
        let result = highlight_code_lang(code, "json");
        assert_styled(&result);
    }

    #[test]
    fn test_highlight_code_detects_by_extension() {
        let path = std::path::Path::new("script.js");
        let result = highlight_code("const x = 1;", path);
        assert_styled(&result);
    }
}
