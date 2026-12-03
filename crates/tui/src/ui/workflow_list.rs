use crate::manager::App;
use crate::ui;
use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect, Spacing},
    style::Modifier,
    symbols::merge::MergeStrategy,
    text::{Line, Span, Text},
    widgets::{Block, BorderType, Paragraph},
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
        let style = if index == app.workflow_selected {
            palette
                .style
                .fg(palette.accent)
                .add_modifier(Modifier::BOLD)
        } else {
            palette.style
        };
        let name_width = inner_width.saturating_sub(
            2_u16.saturating_add(u16::try_from(state.chars().count()).unwrap_or(u16::MAX)),
        );
        Line::from(vec![
            Span::styled(
                format!(
                    "{marker}{}",
                    super::truncate_to_width(entry.name(), name_width)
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
    let block = focused_block(format!(" Workflows · {} ", app.workflows.len()), focused);
    frame.render_widget(
        Paragraph::new(Text::from_iter(list_lines))
            .block(block)
            .scroll((u16::try_from(app.workflow_scroll).unwrap_or(u16::MAX), 0)),
        list_area,
    );
}

fn draw_workflow_detail(frame: &mut Frame<'_>, detail_area: Rect, app: &App) {
    let palette = ui::palette();

    let Some(entry) = app.workflows.get(app.workflow_selected) else {
        frame.render_widget(
            Paragraph::new("No workflows yet. Press n to create one.")
                .block(Block::bordered().style(palette.style).title(" Workflow ")),
            detail_area,
        );
        return;
    };
    let [summary_area, tree_area] = Layout::vertical([Constraint::Length(5), Constraint::Fill(1)])
        .spacing(Spacing::Overlap(1))
        .areas(detail_area);
    draw_workflow_summary(frame, summary_area, app, entry);
    draw_workflow_fields(frame, tree_area, app);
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
                super::truncate_to_width(entry.name(), name_width),
                palette.style.fg(palette.accent).bold(),
            ),
            Span::styled(modified, palette.accent),
            Span::raw(editing),
        ]),
        Line::from(Span::styled(
            super::truncate_to_width(&path, summary_width),
            palette.muted_foreground,
        )),
        Line::from(super::truncate_to_width(&description, summary_width)),
    ];
    frame.render_widget(
        Paragraph::new(Text::from(summary)).block(focused_block(" Selected workflow ", false)),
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
        let glyph = if row.is_container { "▾ " } else { "· " };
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
        let label = super::truncate_to_width(&row.label, label_width);
        let value_width = tree_inner_width.saturating_sub(
            fixed_width
                .saturating_add(u16::try_from(label.chars().count() + 2).unwrap_or(u16::MAX)),
        );
        let preview = super::truncate_to_width(&row.preview, value_width);
        Line::from(vec![
            Span::raw(format!("{indent}{glyph}")),
            Span::styled(label, label_style),
            Span::raw("  "),
            Span::styled(preview, value_style),
        ])
    });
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
            .scroll((u16::try_from(app.tree_scroll).unwrap_or(u16::MAX), 0)),
        tree_area,
    );
}

fn focused_block(title: impl Into<ratatui::text::Line<'static>>, focused: bool) -> Block<'static> {
    let palette = ui::palette();
    Block::bordered()
        .merge_borders(MergeStrategy::Exact)
        .title(title)
        .style(palette.style)
        .border_style(if focused {
            palette.accent
        } else {
            palette.border
        })
        .border_type(if focused {
            BorderType::Thick
        } else {
            BorderType::Plain
        })
}
