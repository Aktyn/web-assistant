use super::common;
use crate::{config_data, manager::App, tree};
use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect, Spacing},
    style::Modifier,
    text::{Line, Span, Text},
    widgets::{Borders, Padding, Paragraph, Wrap},
};

pub(super) fn draw(frame: &mut Frame<'_>, area: Rect, app: &App) {
    let [fields_area, details_area] =
        Layout::horizontal([Constraint::Percentage(48), Constraint::Percentage(52)])
            .spacing(Spacing::Overlap(1))
            .areas(area);

    draw_details(frame, details_area, app);
    draw_fields(frame, fields_area, app);
}

fn draw_fields(frame: &mut Frame<'_>, area: Rect, app: &App) {
    let palette = super::palette();
    let rows = app.config_rows();
    let inner_width = area.width.saturating_sub(2);
    let lines = rows.iter().enumerate().map(|(index, row)| {
        let selected = index == app.config_selected;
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
        let fixed_width = u16::try_from(row.depth.min(20) * 2 + 4).unwrap_or(u16::MAX);
        let label_width = inner_width.saturating_sub(fixed_width.saturating_add(12));
        let label = common::truncate_to_width(&row.label, label_width);
        let value_width = inner_width.saturating_sub(
            fixed_width
                .saturating_add(u16::try_from(label.chars().count() + 2).unwrap_or(u16::MAX)),
        );
        let preview = if row.is_collapsed {
            format!("{} · collapsed", row.preview)
        } else {
            row.preview.clone()
        };
        let value_style = if row.is_collapsed {
            palette.style.fg(palette.accent).bold()
        } else if selected {
            palette.style
        } else {
            palette.style.fg(palette.muted_foreground)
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
                value_style,
            ),
        ])
    });

    let mut title = format!(" Config fields · {} ", rows.len());
    if app.config_is_dirty() {
        title.push_str(" · modified");
    }
    if !app.config_exists {
        title.push_str(" · not initialized");
    }
    frame.render_widget(
        Paragraph::new(Text::from_iter(lines))
            .block(common::focused_block(title, true).borders(Borders::ALL & !Borders::LEFT))
            .scroll((u16::try_from(app.config_scroll).unwrap_or(u16::MAX), 0)),
        area,
    );
}

fn draw_details(frame: &mut Frame<'_>, area: Rect, app: &App) {
    let palette = super::palette();
    let rows = app.config_rows();
    let [summary_area, description_area, value_area] = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3),
            Constraint::Length(10),
            Constraint::Fill(1),
        ])
        .spacing(Spacing::Overlap(1))
        .areas(area);

    let state = if app.config_is_dirty() {
        "modified"
    } else if app.config_exists {
        "saved"
    } else {
        "not initialized"
    };
    frame.render_widget(
        Paragraph::new(Text::from(vec![
            Line::from(Span::styled(
                format!("Config · {state}"),
                palette.style.fg(palette.accent).bold(),
            )),
            Line::from(Span::styled(
                common::truncate_to_width(
                    &app.config_path.display().to_string(),
                    area.width.saturating_sub(4),
                ),
                palette.muted_foreground,
            )),
        ]))
        .block(
            common::focused_block(" Configuration ", false).borders(Borders::ALL & !Borders::RIGHT),
        ),
        summary_area,
    );

    let selected = rows.get(app.config_selected);
    let (description_title, description) = selected.map_or_else(
        || {
            (
                "Field description".to_string(),
                "Select a field to see its documentation.".to_string(),
            )
        },
        |row| {
            (
                row.label.clone(),
                config_data::field_description(&row.path)
                    .unwrap_or("No description is available for this field.")
                    .to_string(),
            )
        },
    );
    let mut description_lines = Vec::new();
    if let Some(error) = &app.config_error {
        description_lines.push(Line::from(Span::styled(
            "Config error",
            palette.style.fg(palette.error_foreground).bold(),
        )));
        description_lines.push(Line::from(error.as_str()).style(palette.error_foreground));
        description_lines.push(Line::from(""));
    }
    description_lines.extend(description.lines().map(Line::from));
    if !app.config_exists {
        description_lines.push(Line::from(""));
        description_lines.push(Line::from(
            "Press i to create the default config, or edit and save fields.",
        ));
    }
    frame.render_widget(
        Paragraph::new(Text::from(description_lines))
            .wrap(Wrap { trim: true })
            .block(
                common::focused_block(description_title, false)
                    .padding(Padding::horizontal(1))
                    .borders(Borders::ALL & !Borders::RIGHT),
            ),
        description_area,
    );

    let current_value = selected
        .and_then(|row| tree::get_at_path(&app.config_document, &row.path))
        .map_or_else(
            || "No field selected.".to_string(),
            |value| serde_json::to_string_pretty(value).unwrap_or_else(|_| value.to_string()),
        );
    frame.render_widget(
        Paragraph::new(current_value)
            .wrap(Wrap { trim: false })
            .block(
                common::focused_block(" Current value ", false)
                    .padding(Padding::horizontal(1))
                    .borders(Borders::ALL & !Borders::RIGHT),
            ),
        value_area,
    );
}
