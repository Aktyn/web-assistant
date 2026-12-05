use crate::highlighter::highlight_code;
use crate::manager::App;
use crate::ui::{self, common};
use ratatui::{
    Frame,
    layout::{Constraint, HorizontalAlignment, Layout, Rect, Spacing},
    text::{Line, Span, Text},
    widgets::{Block, Borders, Padding, Paragraph, Wrap},
};

pub(super) fn draw(frame: &mut Frame<'_>, area: Rect, app: &App) {
    let title_content = Line::from(" External files · .js / .json / .jsonc ");
    let palette = ui::palette();

    let [list_area, content_area] = Layout::horizontal([
        Constraint::Length(
            u16::try_from(title_content.width())
                .unwrap_or(u16::MAX)
                .saturating_add(2),
        ),
        Constraint::Fill(1),
    ])
    .spacing(Spacing::Overlap(1))
    .areas(area);
    let path_width = list_area.width.saturating_sub(4);
    let rows = app.external_file_rows();
    let lines = rows.iter().map(|row| {
        let is_selected = row.file_index == Some(app.file_selected);
        let marker = if is_selected { "› " } else { "  " };
        let prefix_width = u16::try_from(row.prefix.chars().count()).unwrap_or(u16::MAX);
        let label_width = path_width.saturating_sub(prefix_width.saturating_add(2));
        let label = common::truncate_to_width(&row.label, label_width);
        let prefix_style = palette.style.fg(palette.muted_foreground);
        let label_style = if is_selected {
            palette.style.fg(palette.accent).bold()
        } else if row.is_directory {
            palette.style.fg(palette.foreground).bold()
        } else {
            palette.style
        };
        Line::from(vec![
            Span::raw(marker),
            Span::styled(row.prefix.as_str(), prefix_style),
            Span::styled(label, label_style),
        ])
    });
    frame.render_widget(
        Paragraph::new(Text::from_iter(lines))
            .block(
                Block::new()
                    .borders(Borders::ALL & !Borders::LEFT)
                    .title(title_content)
                    .title_style(palette.style.fg(palette.muted_foreground).dim())
                    .title_alignment(HorizontalAlignment::Center)
                    .style(palette.style)
                    .border_style(palette.separator_style),
            )
            .scroll((u16::try_from(app.file_scroll).unwrap_or(u16::MAX), 0)),
        list_area,
    );
    let (preview_content, preview_title) = if let Some(path) = app.files.get(app.file_selected) {
        let name = path.file_name().map_or_else(
            || "Preview".to_string(),
            |n| n.to_string_lossy().to_string(),
        );
        if let Some(content) = app.file_preview.as_deref() {
            (highlight_code(content, path), format!(" Preview · {name} "))
        } else {
            (
                Text::from(
                    "Open a file to edit JavaScript scripts or JSON data arrays. Ctrl+S saves changes.",
                ),
                format!(" Preview · {name} "),
            )
        }
    } else {
        (
            Text::from(
                "Open a file to edit JavaScript scripts or JSON data arrays. Ctrl+S saves changes.",
            ),
            " Preview ".to_string(),
        )
    };
    frame.render_widget(
        Paragraph::new(preview_content)
            .block(
                Block::new()
                    .borders(Borders::ALL & !Borders::RIGHT)
                    .title(common::truncate_to_width(
                        &preview_title,
                        content_area.width.saturating_sub(4),
                    ))
                    .title_alignment(HorizontalAlignment::Center)
                    .title_style(palette.style.fg(palette.muted_foreground).dim())
                    .padding(Padding::uniform(1))
                    .style(palette.style)
                    .border_style(palette.separator_style),
            )
            .wrap(Wrap { trim: false }),
        content_area,
    );
}
