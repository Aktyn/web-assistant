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
    let lines = app.files.iter().enumerate().map(|(index, path)| {
        let marker = if index == app.file_selected {
            "› "
        } else {
            "  "
        };
        let style = if index == app.file_selected {
            palette.style.fg(palette.accent).bold()
        } else {
            palette.style
        };
        let relative_path = path
            .strip_prefix(&app.config.workflows_directory)
            .unwrap_or(path)
            .display()
            .to_string();
        Line::from(Span::styled(
            format!(
                "{marker}{}",
                common::truncate_to_width(&relative_path, path_width)
            ),
            style,
        ))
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
    let preview = app.file_preview.as_deref().unwrap_or(
        "Open a file to edit JavaScript scripts or JSON data arrays. Ctrl+S saves changes.",
    );
    let preview_title = app
        .files
        .get(app.file_selected)
        .and_then(|path| path.file_name())
        .map_or_else(
            || " Preview ".to_string(),
            |name| format!(" Preview · {} ", name.to_string_lossy()),
        );
    frame.render_widget(
        Paragraph::new(preview)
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
