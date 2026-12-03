use ratatui::{
    Frame,
    layout::Rect,
    text::{Line, Span, Text},
    widgets::{Borders, Padding, Paragraph, Wrap},
};
use serde_json::Value;
use std::fmt::Write as _;

use super::common;
use crate::{manager::App, ui};

pub(super) fn render_current_context(frame: &mut Frame, area: Rect, app: &App) {
    let run_state = app.run.as_ref();
    let context = run_state.map_or_else(Vec::new, |run| context_lines(&run.context));
    let context = if context.is_empty() {
        Text::from("Context appears here as the workflow runs.")
    } else {
        Text::from(context)
    };
    frame.render_widget(
        Paragraph::new(context)
            .block(
                common::focused_block(" Current context ", app.context_focused)
                    .borders(Borders::TOP | Borders::BOTTOM)
                    .padding(Padding::horizontal(1)),
            )
            .wrap(Wrap { trim: false })
            .scroll((app.context_scroll, 0)),
        area,
    );
}

fn context_lines(context: &Value) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    match context {
        Value::Object(object) if object.is_empty() => lines.push(Line::from("{}")),
        Value::Object(object) => {
            for (key, value) in object {
                push_context_value(&mut lines, Some(key), value, 0);
            }
        }
        value => push_context_value(&mut lines, None, value, 0),
    }
    lines
}

fn push_context_value(
    lines: &mut Vec<Line<'static>>,
    label: Option<&str>,
    value: &Value,
    depth: usize,
) {
    let palette = ui::palette();
    let indentation = "  ".repeat(depth.min(30));
    let mut prefix = indentation;
    if let Some(label) = label {
        let _ = write!(prefix, "{label}: ");
    }
    match value {
        Value::Object(object) if object.is_empty() => {
            lines.push(Line::from(vec![
                Span::styled(prefix, palette.style.fg(palette.accent).bold()),
                Span::styled("{}", palette.style),
            ]));
        }
        Value::Array(array) if array.is_empty() => {
            lines.push(Line::from(vec![
                Span::styled(prefix, palette.style.fg(palette.accent).bold()),
                Span::styled("[]", palette.style),
            ]));
        }
        Value::Object(object) => {
            lines.push(Line::from(vec![
                Span::styled(prefix, palette.style.fg(palette.accent).bold()),
                Span::styled("{", palette.muted_foreground),
            ]));
            for (key, value) in object {
                push_context_value(lines, Some(key), value, depth + 1);
            }
            lines.push(Line::from(Span::styled(
                format!("{}{}", "  ".repeat(depth.min(30)), "}"),
                palette.muted_foreground,
            )));
        }
        Value::Array(array) => {
            lines.push(Line::from(vec![
                Span::styled(prefix, palette.style.fg(palette.accent).bold()),
                Span::styled("[", palette.muted_foreground),
            ]));
            for (index, value) in array.iter().enumerate() {
                push_context_value(lines, Some(&format!("[{index}]")), value, depth + 1);
            }
            lines.push(Line::from(Span::styled(
                format!("{}]", "  ".repeat(depth.min(30))),
                palette.muted_foreground,
            )));
        }
        Value::String(string) => lines.push(Line::from(vec![
            Span::styled(prefix, palette.style.fg(palette.accent).bold()),
            Span::styled(format!("{string:?}"), palette.style),
        ])),
        scalar => lines.push(Line::from(vec![
            Span::styled(prefix, palette.style.fg(palette.accent).bold()),
            Span::styled(scalar.to_string(), palette.style),
        ])),
    }
}
