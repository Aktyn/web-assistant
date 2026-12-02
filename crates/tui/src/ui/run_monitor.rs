use super::theme::{ACCENT, BORDER, MUTED};
use crate::manager::App;
use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect, Spacing},
    style::{Color, Style},
    text::{Line, Span, Text},
    widgets::{Block, BorderType, Paragraph, Wrap},
};
use serde_json::Value;
use std::fmt::Write as _;

pub(super) fn draw(frame: &mut Frame<'_>, area: Rect, app: &App) {
    let [top, bottom] = Layout::vertical([Constraint::Percentage(42), Constraint::Percentage(58)])
        .spacing(Spacing::Overlap(1))
        .areas(area);
    let [summary_area, progress_area] =
        Layout::vertical([Constraint::Length(4), Constraint::Fill(1)])
            .spacing(Spacing::Overlap(1))
            .areas(top);
    let run = app.run.as_ref();
    let selected_workflow = app
        .workflows
        .get(app.workflow_selected)
        .map_or("None".to_string(), |workflow| workflow.name().to_string());
    let title = run.map_or("No workflow run", |run| run.name.as_str());
    let state = run.map_or("Idle", |run| run.state.as_str());
    let current = run.map_or("Run a selected workflow with r.", |run| {
        run.current_step.as_str()
    });
    frame.render_widget(
        Paragraph::new(Text::from(vec![
            Line::from(vec![
                Span::styled("Selected: ", Style::default().fg(MUTED)),
                Span::styled(selected_workflow, Style::default().fg(ACCENT).bold()),
                Span::raw("  "),
                Span::styled(state, Style::default().fg(ACCENT).bold()),
            ]),
            Line::from(current),
        ]))
        .block(
            Block::bordered()
                .title(format!(" Run progress · {title} "))
                .border_style(Style::default().fg(BORDER)),
        )
        .wrap(Wrap { trim: false }),
        summary_area,
    );

    let mut progress = Vec::new();
    if let Some(run) = run {
        if let Some(error) = &run.error {
            progress.push(Line::from(vec![
                Span::styled("Error: ", Style::default().fg(Color::Red).bold()),
                Span::styled(error.clone(), Style::default().fg(Color::Red)),
            ]));
        }
        progress.extend(
            run.events
                .iter()
                .rev()
                .map(|event| Line::from(event.as_str())),
        );
    } else {
        progress.push(Line::from("Progress events will appear here."));
    }
    frame.render_widget(
        Paragraph::new(Text::from(progress))
            .block(focused_block(
                " Progress history · newest first ",
                !app.context_focused,
            ))
            .scroll((app.progress_scroll, 0))
            .wrap(Wrap { trim: false }),
        progress_area,
    );

    let context = run.map_or_else(Vec::new, |run| context_lines(&run.context));
    let context = if context.is_empty() {
        Text::from("Context appears here as the workflow runs.")
    } else {
        Text::from(context)
    };
    frame.render_widget(
        Paragraph::new(context)
            .block(focused_block(" Current context ", app.context_focused))
            .wrap(Wrap { trim: false })
            .scroll((app.context_scroll, 0)),
        bottom,
    );
}

fn focused_block(title: &'static str, focused: bool) -> Block<'static> {
    Block::bordered()
        .title(title)
        .border_style(Style::default().fg(if focused { ACCENT } else { BORDER }))
        .border_type(if focused {
            BorderType::Thick
        } else {
            BorderType::Plain
        })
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
    let indentation = "  ".repeat(depth.min(30));
    let mut prefix = indentation;
    if let Some(label) = label {
        let _ = write!(prefix, "{label}: ");
    }
    match value {
        Value::Object(object) if object.is_empty() => {
            lines.push(Line::from(vec![
                Span::styled(prefix, Style::default().fg(ACCENT).bold()),
                Span::styled("{}", Style::default().fg(Color::White)),
            ]));
        }
        Value::Array(array) if array.is_empty() => {
            lines.push(Line::from(vec![
                Span::styled(prefix, Style::default().fg(ACCENT).bold()),
                Span::styled("[]", Style::default().fg(Color::White)),
            ]));
        }
        Value::Object(object) => {
            lines.push(Line::from(vec![
                Span::styled(prefix, Style::default().fg(ACCENT).bold()),
                Span::styled("{", Style::default().fg(MUTED)),
            ]));
            for (key, value) in object {
                push_context_value(lines, Some(key), value, depth + 1);
            }
            lines.push(Line::from(Span::styled(
                format!("{}{}", "  ".repeat(depth.min(30)), "}"),
                Style::default().fg(MUTED),
            )));
        }
        Value::Array(array) => {
            lines.push(Line::from(vec![
                Span::styled(prefix, Style::default().fg(ACCENT).bold()),
                Span::styled("[", Style::default().fg(MUTED)),
            ]));
            for (index, value) in array.iter().enumerate() {
                push_context_value(lines, Some(&format!("[{index}]")), value, depth + 1);
            }
            lines.push(Line::from(Span::styled(
                format!("{}]", "  ".repeat(depth.min(30))),
                Style::default().fg(MUTED),
            )));
        }
        Value::String(string) => lines.push(Line::from(vec![
            Span::styled(prefix, Style::default().fg(ACCENT).bold()),
            Span::styled(format!("{string:?}"), Style::default().fg(Color::White)),
        ])),
        scalar => lines.push(Line::from(vec![
            Span::styled(prefix, Style::default().fg(ACCENT).bold()),
            Span::styled(scalar.to_string(), Style::default().fg(Color::White)),
        ])),
    }
}

#[cfg(test)]
mod tests {
    use super::{ACCENT, Color, context_lines};
    use serde_json::json;

    #[test]
    fn context_keys_and_values_are_rendered_as_distinct_spans() {
        let lines = context_lines(&json!({"person":{"name":"Ada"},"count":3}));
        let line_for = |key: &str| {
            lines
                .iter()
                .find(|line| line.spans[0].content.contains(key))
                .expect("Context key should be rendered")
        };
        let person_line = line_for("person: ");
        let name_line = line_for("name: ");
        let count_line = line_for("count: ");

        assert_eq!(person_line.spans[0].content, "person: ");
        assert_eq!(person_line.spans[0].style.fg, Some(ACCENT));
        assert_eq!(name_line.spans[0].content, "  name: ");
        assert_eq!(name_line.spans[1].content, "\"Ada\"");
        assert_eq!(name_line.spans[1].style.fg, Some(Color::White));
        assert_eq!(count_line.spans[0].content, "count: ");
        assert_eq!(count_line.spans[1].content, "3");
    }
}
