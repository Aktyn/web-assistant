use super::theme::{ACCENT, BORDER, MUTED};
use crate::manager::App;
use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect, Spacing},
    style::{Color, Modifier, Style},
    symbols::merge::MergeStrategy,
    text::{Line, Span, Text},
    widgets::{Block, BorderType, Paragraph},
};

pub(super) fn draw(frame: &mut Frame<'_>, area: Rect, app: &App) {
    let [list_area, detail_area] =
        Layout::horizontal([Constraint::Percentage(32), Constraint::Percentage(68)])
            .spacing(Spacing::Overlap(1))
            .areas(area);
    if app.workflow_editing {
        draw_workflow_list(frame, list_area, app);
        draw_workflow_detail(frame, detail_area, app);
    } else {
        draw_workflow_detail(frame, detail_area, app);
        draw_workflow_list(frame, list_area, app);
    }
}

fn draw_workflow_list(frame: &mut Frame<'_>, list_area: Rect, app: &App) {
    let list_lines = app.workflows.iter().enumerate().map(|(index, entry)| {
        let marker = if index == app.workflow_selected {
            "› "
        } else {
            "  "
        };
        let state = if entry.error.is_some() { " !" } else { "" };
        let style = if index == app.workflow_selected {
            Style::default().fg(ACCENT).add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(Color::White)
        };
        Line::from(Span::styled(
            format!("{marker}{}{state}", entry.name()),
            style,
        ))
    });
    let focused = !app.workflow_editing;
    let block = focused_block(format!(" Workflows · {} ", app.workflows.len()), focused);
    frame.render_widget(
        Paragraph::new(Text::from_iter(list_lines))
            .block(block)
            .scroll((u16::try_from(app.workflow_scroll).unwrap_or(u16::MAX), 0)),
        list_area,
    );
}

fn draw_workflow_detail(frame: &mut Frame<'_>, detail_area: Rect, app: &App) {
    let Some(entry) = app.workflows.get(app.workflow_selected) else {
        frame.render_widget(
            Paragraph::new("No workflows yet. Press n to create one.")
                .block(Block::bordered().title(" Workflow ")),
            detail_area,
        );
        return;
    };
    let [summary_area, tree_area] = Layout::vertical([Constraint::Length(5), Constraint::Fill(1)])
        .spacing(Spacing::Overlap(1))
        .areas(detail_area);
    let path = entry.path.as_ref().map_or_else(
        || "Unsaved draft".to_string(),
        |path| path.display().to_string(),
    );
    let summary = vec![
        Line::from(vec![
            Span::styled(entry.name(), Style::default().fg(ACCENT).bold()),
            Span::raw(if app.workflow_editing {
                "  · editing"
            } else {
                ""
            }),
        ]),
        Line::from(Span::styled(path, Style::default().fg(MUTED))),
        Line::from(entry.error.as_deref().unwrap_or_else(|| {
            entry
                .document
                .as_ref()
                .and_then(|document| document.get("description"))
                .and_then(serde_json::Value::as_str)
                .unwrap_or("No description")
        })),
    ];
    frame.render_widget(
        Paragraph::new(Text::from(summary)).block(focused_block(" Selected workflow ", false)),
        summary_area,
    );

    let rows = app.tree_rows();
    let tree_lines = rows.iter().enumerate().map(|(index, row)| {
        let selected = index == app.tree_selected;
        let indent = "  ".repeat(row.depth.min(20));
        let glyph = if row.is_container { "▾ " } else { "· " };
        let label_style = if selected {
            Style::default().fg(ACCENT).add_modifier(Modifier::BOLD)
        } else {
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD)
        };
        let value_style = if selected {
            Style::default().fg(Color::White)
        } else {
            Style::default().fg(MUTED)
        };
        Line::from(vec![
            Span::raw(format!("{indent}{glyph}")),
            Span::styled(row.label.clone(), label_style),
            Span::raw("  "),
            Span::styled(row.preview.clone(), value_style),
        ])
    });
    let visible_lines = tree_area.height.saturating_sub(2);
    let scroll = field_scroll_offset(app.tree_selected, visible_lines);
    frame.render_widget(
        Paragraph::new(Text::from_iter(tree_lines))
            .block(focused_block(
                if app.workflow_editing {
                    " Workflow fields · use e / a / d / t / u "
                } else {
                    " Workflow structure · press e to edit "
                },
                app.workflow_editing,
            ))
            .scroll((u16::try_from(scroll).unwrap_or(u16::MAX), 0)),
        tree_area,
    );
}

fn field_scroll_offset(selected: usize, visible_lines: u16) -> usize {
    selected.saturating_sub(usize::from(visible_lines.saturating_sub(1)))
}

fn focused_block(title: impl Into<ratatui::text::Line<'static>>, focused: bool) -> Block<'static> {
    Block::bordered()
        .merge_borders(MergeStrategy::Exact)
        .title(title)
        .border_style(Style::default().fg(if focused { ACCENT } else { BORDER }))
        .border_type(if focused {
            BorderType::Thick
        } else {
            BorderType::Plain
        })
}

#[cfg(test)]
mod tests {
    use super::field_scroll_offset;

    #[test]
    fn field_list_scrolls_only_when_selection_reaches_viewport_end() {
        assert_eq!(field_scroll_offset(4, 12), 0);
        assert_eq!(field_scroll_offset(11, 12), 0);
        assert_eq!(field_scroll_offset(12, 12), 1);
        assert_eq!(field_scroll_offset(20, 12), 9);
    }
}
