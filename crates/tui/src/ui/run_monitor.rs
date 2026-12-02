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
    let [top, bottom] = Layout::vertical([Constraint::Fill(1), Constraint::Length(16)])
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
        run.error.as_deref().unwrap_or(&run.current_step)
    });
    let summary_width = summary_area.width.saturating_sub(2);
    let title = super::truncate_to_width(title, summary_width);
    let selected_workflow_width = summary_width.saturating_sub(
        u16::try_from("Selected: ".chars().count() + state.chars().count() + 2).unwrap_or(u16::MAX),
    );
    frame.render_widget(
        Paragraph::new(Text::from(vec![
            Line::from(vec![
                Span::styled("Selected: ", Style::default().fg(MUTED)),
                Span::styled(
                    super::truncate_to_width(&selected_workflow, selected_workflow_width),
                    Style::default().fg(ACCENT).bold(),
                ),
                Span::raw("  "),
                Span::styled(state, Style::default().fg(ACCENT).bold()),
            ]),
            Line::from(Span::styled(
                super::truncate_to_width(current, summary_width),
                Style::default().fg(if run.is_some_and(|run| run.error.is_some()) {
                    Color::Red
                } else {
                    Color::White
                }),
            )),
        ]))
        .block(
            Block::bordered()
                .title(format!(" Run progress · {title} "))
                .border_style(Style::default().fg(BORDER)),
        ),
        summary_area,
    );

    let mut progress = Vec::new();
    if let Some(run) = run {
        progress.extend(run.events.iter().map(|event| {
            Line::from(Span::styled(
                event.text.clone(),
                Style::default().fg(if event.is_error {
                    Color::Red
                } else {
                    Color::White
                }),
            ))
        }));
    } else {
        progress.push(Line::from("Progress events will appear here."));
    }
    let content_width = usize::from(progress_area.width.saturating_sub(2)).max(1);
    let total_lines = visual_line_count(&progress, content_width);
    let visible_lines = usize::from(progress_area.height.saturating_sub(2));
    let scroll =
        history_scroll_offset(total_lines, visible_lines, usize::from(app.progress_scroll));
    frame.render_widget(
        Paragraph::new(Text::from(progress))
            .block(focused_block(" Progress history ", !app.context_focused))
            .scroll((u16::try_from(scroll).unwrap_or(u16::MAX), 0))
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

fn visual_line_count(lines: &[Line<'_>], width: usize) -> usize {
    let width = width.max(1);
    lines
        .iter()
        .map(|line| line.width().max(1).div_ceil(width))
        .sum()
}

fn history_scroll_offset(total_lines: usize, visible_lines: usize, from_bottom: usize) -> usize {
    total_lines
        .saturating_sub(visible_lines)
        .saturating_sub(from_bottom)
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
    use super::{ACCENT, Color, context_lines, history_scroll_offset, visual_line_count};
    use ratatui::text::Line;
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

    #[test]
    fn long_progress_lines_wrap_and_auto_scroll_keeps_the_bottom_visible() {
        let progress = vec![Line::from("short"), Line::from("a".repeat(35))];
        let total_lines = visual_line_count(&progress, 10);
        assert_eq!(total_lines, 5);
        assert_eq!(history_scroll_offset(total_lines, 3, 0), 2);
        assert_eq!(history_scroll_offset(total_lines, 3, 1), 1);
        assert_eq!(history_scroll_offset(2, 5, 0), 0);
    }
}
