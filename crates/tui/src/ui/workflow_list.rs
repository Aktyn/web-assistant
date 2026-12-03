use super::common;
use crate::manager::App;
use crate::ui;
use ratatui::{
    Frame,
    layout::{Constraint, HorizontalAlignment, Layout, Rect, Spacing},
    style::Modifier,
    text::{Line, Span, Text},
    widgets::{Block, Borders, Padding, Paragraph, Wrap},
};

pub(super) fn draw(frame: &mut Frame<'_>, area: Rect, app: &App) {
    let longest_workflow_name = app
        .workflows
        .iter()
        .map(|entry| entry.name().len())
        .max()
        .unwrap_or(0);
    let sidebar_width = longest_workflow_name.saturating_add(8).clamp(16, 32);

    let [list_area, detail_area] = Layout::horizontal([
        Constraint::Length(sidebar_width.try_into().unwrap_or(u16::MAX)),
        Constraint::Fill(1),
    ])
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
    let palette = ui::palette();
    let inner_width = list_area.width.saturating_sub(2);
    let list_lines = app.workflows.iter().enumerate().map(|(index, entry)| {
        let marker = if index == app.workflow_selected {
            "› "
        } else {
            "  "
        };
        let state = if entry.error.is_some() {
            " !"
        } else if entry.dirty {
            " *"
        } else {
            ""
        };

        let mut style = palette.style;

        if index == app.workflow_selected {
            style = style.fg(palette.accent).add_modifier(Modifier::BOLD);
        }
        if entry.error.is_some() {
            style = style.fg(palette.error_foreground);
        }

        let name_width = inner_width.saturating_sub(
            2_u16.saturating_add(u16::try_from(state.chars().count()).unwrap_or(u16::MAX)),
        );
        Line::from(vec![
            Span::styled(
                format!(
                    "{marker}{}",
                    common::truncate_to_width(entry.name(), name_width)
                ),
                style,
            ),
            Span::styled(
                state,
                if entry.dirty {
                    palette.accent
                } else {
                    palette.error_foreground
                },
            ),
        ])
    });
    let focused = !app.workflow_editing;
    let block = common::focused_block(format!(" Workflows · {} ", app.workflows.len()), focused)
        .borders(Borders::ALL & !Borders::LEFT);

    frame.render_widget(
        Paragraph::new(Text::from_iter(list_lines))
            .block(block)
            .scroll((u16::try_from(app.workflow_scroll).unwrap_or(u16::MAX), 0)),
        list_area,
    );
}

fn draw_workflow_detail(frame: &mut Frame<'_>, detail_area: Rect, app: &App) {
    let palette = ui::palette();

    if let Some(entry) = app.workflows.get(app.workflow_selected) {
        if let Some(error) = &entry.error {
            draw_invalid_workflow_info(frame, detail_area, error);
        } else {
            let [summary_area, tree_area] =
                Layout::vertical([Constraint::Length(5), Constraint::Fill(1)])
                    .spacing(Spacing::Overlap(1))
                    .areas(detail_area);
            draw_workflow_summary(frame, summary_area, app, entry);
            draw_workflow_fields(frame, tree_area, app);
        }
    } else {
        frame.render_widget(
            Paragraph::new("No workflows yet. Press n to create one.").block(
                Block::new()
                    .borders(Borders::ALL & !Borders::RIGHT)
                    .style(palette.style)
                    .title(" Workflow ")
                    .title_alignment(HorizontalAlignment::Center),
            ),
            detail_area,
        );
    }
}

fn draw_workflow_summary(
    frame: &mut Frame<'_>,
    summary_area: Rect,
    app: &App,
    entry: &crate::data::WorkflowEntry,
) {
    let palette = ui::palette();
    let path = entry.path.as_ref().map_or_else(
        || "Unsaved draft".to_string(),
        |path| path.display().to_string(),
    );
    let summary_width = summary_area.width.saturating_sub(2);
    let modified = if entry.dirty { "  · modified" } else { "" };
    let editing = if app.workflow_editing {
        "  · editing"
    } else {
        ""
    };
    let name_width = summary_width.saturating_sub(
        u16::try_from(modified.chars().count() + editing.chars().count()).unwrap_or(u16::MAX),
    );
    let description = entry.error.as_deref().unwrap_or_else(|| {
        entry
            .document
            .as_ref()
            .and_then(|document| document.get("description"))
            .and_then(serde_json::Value::as_str)
            .unwrap_or("No description")
    });
    let description = description.replace('\r', " ").replace('\n', " ↵ ");
    let summary = vec![
        Line::from(vec![
            Span::styled(
                common::truncate_to_width(entry.name(), name_width),
                palette.style.fg(palette.accent).bold(),
            ),
            Span::styled(modified, palette.accent),
            Span::raw(editing),
        ]),
        Line::from(Span::styled(
            common::truncate_to_width(&path, summary_width),
            palette.muted_foreground,
        )),
        Line::from(common::truncate_to_width(&description, summary_width)),
    ];
    frame.render_widget(
        Paragraph::new(Text::from(summary)).block(
            common::focused_block(" Selected workflow ", false)
                .padding(Padding::horizontal(1))
                .borders(Borders::ALL & !Borders::RIGHT),
        ),
        summary_area,
    );
}

fn draw_workflow_fields(frame: &mut Frame<'_>, tree_area: Rect, app: &App) {
    let palette = ui::palette();
    let rows = app.tree_rows();
    let tree_inner_width = tree_area.width.saturating_sub(2);
    let tree_lines = rows.iter().enumerate().map(|(index, row)| {
        let selected = index == app.tree_selected;
        let indent = "  ".repeat(row.depth.min(20));
        let glyph = if row.is_collapsed {
            "▸ "
        } else if row.is_container {
            "▾ "
        } else {
            "· "
        };
        let label_style = if selected {
            palette
                .style
                .fg(palette.accent)
                .add_modifier(Modifier::BOLD)
        } else {
            palette
                .style
                .fg(palette.foreground)
                .add_modifier(Modifier::BOLD)
        };
        let value_style = if selected {
            palette.style
        } else {
            palette.style.fg(palette.muted_foreground)
        };
        let fixed_width = u16::try_from(row.depth.min(20) * 2 + 4).unwrap_or(u16::MAX);
        let label_width = tree_inner_width
            .saturating_sub(fixed_width.saturating_add(12))
            .min(24);
        let label = common::truncate_to_width(&row.label, label_width);
        let value_width = tree_inner_width.saturating_sub(
            fixed_width
                .saturating_add(u16::try_from(label.chars().count() + 2).unwrap_or(u16::MAX)),
        );
        let preview = if row.is_collapsed {
            format!("{} · collapsed", row.preview)
        } else {
            row.preview.clone()
        };
        let preview_style = if row.is_collapsed {
            palette.style.fg(palette.accent).bold()
        } else {
            value_style
        };
        Line::from(vec![
            Span::styled(
                format!("{indent}{glyph}"),
                if row.is_collapsed {
                    palette.style.fg(palette.accent).bold()
                } else {
                    palette.style
                },
            ),
            Span::styled(label, label_style),
            Span::raw("  "),
            Span::styled(
                common::truncate_to_width(&preview, value_width),
                preview_style,
            ),
        ])
    });
    frame.render_widget(
        Paragraph::new(Text::from_iter(tree_lines))
            .block(
                common::focused_block(
                    if app.workflow_editing {
                        " Workflow fields · e / a / d / t / c / R / u "
                    } else {
                        " Workflow structure · press e to edit "
                    },
                    app.workflow_editing,
                )
                .borders(Borders::ALL & !Borders::RIGHT),
            )
            .scroll((u16::try_from(app.tree_scroll).unwrap_or(u16::MAX), 0)),
        tree_area,
    );
}

fn draw_invalid_workflow_info(frame: &mut Frame<'_>, area: Rect, error: &str) {
    let palette = ui::palette();

    frame.render_widget(
        Paragraph::new(Text::from(vec![
            Line::from(error).style(palette.error_foreground),
            Line::from(""),
            Line::from("If this is not a workflow file, please move it to a nested directory"),
        ]))
        .wrap(Wrap { trim: true })
        .block(
            common::focused_block(" Selected workflow ", false)
                .padding(Padding::horizontal(1))
                .borders(Borders::ALL & !Borders::RIGHT),
        ),
        area,
    );
}
