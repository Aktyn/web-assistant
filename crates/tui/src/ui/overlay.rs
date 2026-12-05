use crate::ui;
use crate::{
    editor::TextArea,
    manager::{Dialog, OpenFile},
};
use ratatui::layout::HorizontalAlignment;
use ratatui::widgets::Padding;
use ratatui::{
    Frame,
    layout::{Alignment, Rect},
    style::Color,
    text::{Line, Span, Text},
    widgets::{Block, Clear, Paragraph},
};

/// Ensures that popup background is not transparent
fn popup_background() -> Color {
    let palette = ui::palette();
    if palette.background == Color::Reset {
        Color::Rgb(24, 28, 36)
    } else {
        palette.background
    }
}

pub(super) fn draw_dialog(frame: &mut Frame<'_>, dialog: &Dialog) {
    let area = centered(frame.area(), 76, 80);
    let palette = ui::palette();

    if !matches!(dialog, Dialog::Confirm { .. }) {
        frame.render_widget(Clear, area);
        frame.render_widget(
            Block::default().style(palette.style.bg(popup_background())),
            area,
        );
    }

    match dialog {
        Dialog::Text {
            title,
            editor,
            input_kind,
            ..
        } => {
            let help = match input_kind {
                crate::manager::TextInputKind::Text => "Enter newline · Ctrl+S accept · Esc cancel",
                crate::manager::TextInputKind::Number => {
                    "Digits/sign/decimal · Enter accept · Esc cancel"
                }
            };
            let block = Block::bordered()
                .title(format!(" {title} · {help} "))
                .border_style(palette.accent)
                .style(palette.background_style);
            let inner = block.inner(area);
            frame.render_widget(block, area);
            let content = editor.visible_text(inner.width as usize, inner.height as usize);
            frame.render_widget(
                Paragraph::new(content).style(palette.style.bg(popup_background())),
                inner,
            );
            // Dialog's visible_text is cursor-anchored; mirror the window.
            let (_, cursor_row) = editor.visual_position(inner.width as usize);
            let first_visible_row =
                cursor_row.saturating_sub(usize::from(inner.height.saturating_sub(1)));
            place_cursor(
                frame,
                inner,
                editor,
                inner.width as usize,
                0,
                first_visible_row,
            );
        }
        Dialog::ChooseTemplate {
            title,
            templates,
            selected,
            ..
        } => {
            let lines = templates.iter().enumerate().map(|(index, (name, _))| {
                let style = if index == *selected {
                    palette.style.fg(palette.accent).bold()
                } else {
                    palette.style
                };
                Line::from(Span::styled(
                    format!("{} {}", if index == *selected { "›" } else { " " }, name),
                    style,
                ))
            });
            frame.render_widget(
                Paragraph::new(Text::from_iter(lines))
                    .style(palette.style.bg(popup_background()))
                    .block(
                        Block::bordered()
                            .title(format!(" {title} · Enter select · Esc cancel "))
                            .border_style(palette.accent)
                            .style(palette.background_style),
                    ),
                area,
            );
        }
        Dialog::Confirm { message, .. } => {
            let paragraph = Paragraph::new(message.as_str())
                .alignment(Alignment::Center)
                .style(palette.style.bg(popup_background()))
                .block(
                    Block::bordered()
                        .title(" Confirm · y yes · n no ")
                        .title_alignment(HorizontalAlignment::Center)
                        .border_style(palette.warning_foreground)
                        .padding(Padding::uniform(1))
                        .style(palette.style.bg(popup_background())),
                );
            let lines_count = paragraph.line_count(area.width - 2);
            let popup_height = u16::try_from(lines_count)
                .unwrap_or(u16::MAX)
                .saturating_add(4)
                .max(5);
            let resized_area = centered(frame.area(), area.width, popup_height);
            frame.render_widget(Clear, resized_area);
            frame.render_widget(
                Block::default().style(palette.style.bg(popup_background())),
                resized_area,
            );
            frame.render_widget(paragraph, resized_area);
        }
    }
}

pub(super) fn draw_file_editor(frame: &mut Frame<'_>, open_file: &mut OpenFile) {
    let area = frame.area().inner(ratatui::layout::Margin::new(1, 1));
    frame.render_widget(Clear, area);
    let palette = ui::palette();

    let is_json_file = open_file
        .path
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext == "json");

    let title = if is_json_file {
        format!(
            " {}{} · Ctrl+S save · Esc close · F1 format JSON ",
            open_file.path.display(),
            if open_file.dirty { " *" } else { "" }
        )
    } else {
        format!(
            " {}{} · Ctrl+S save · Esc close ",
            open_file.path.display(),
            if open_file.dirty { " *" } else { "" }
        )
    };

    let block = Block::bordered()
        .title(title)
        .border_style(palette.style)
        .style(palette.background_style);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    refresh_highlighted_cache(open_file);

    // Line-number gutter width, sized from the numbering's chunk count.
    let total_lines = open_file.editor.value().split('\n').count().max(1);
    let line_number_width = total_lines.to_string().len().max(3);

    // Gutter = number + " │ " = line_number_width + 3 columns.
    let gutter_width = line_number_width + 3;
    let content_width = inner
        .width
        .saturating_sub(u16::try_from(gutter_width).unwrap_or(u16::MAX));

    // Sync sticky scroll at render time with the real viewport.
    open_file
        .editor
        .sync_scroll(content_width as usize, inner.height as usize);

    let content = if let Some(highlighted) = &open_file.highlighted {
        open_file.editor.visible_highlighted_with_line_numbers(
            content_width as usize,
            inner.height as usize,
            highlighted,
            line_number_width,
        )
    } else {
        open_file.editor.visible_text_with_line_numbers(
            content_width as usize,
            inner.height as usize,
            line_number_width,
        )
    };
    frame.render_widget(
        Paragraph::new(content).style(palette.style.bg(popup_background())),
        inner,
    );
    place_cursor(
        frame,
        inner,
        &open_file.editor,
        content_width as usize,
        gutter_width,
        open_file.editor.scroll(),
    );
}

fn refresh_highlighted_cache(open_file: &mut OpenFile) {
    if open_file.highlighted.is_some()
        && open_file.editor.revision() == open_file.highlighted_revision
    {
        return;
    }
    let content = open_file.editor.value();
    let path = open_file.path.clone();
    open_file.highlighted = crate::highlighter::highlighted_lines(&content, &path);
    open_file.highlighted_revision = open_file.editor.revision();
}

fn place_cursor(
    frame: &mut Frame<'_>,
    area: Rect,
    editor: &TextArea,
    wrap_width: usize,
    gutter_width: usize,
    first_visible_row: usize,
) {
    if let Some(position) =
        cursor_position(area, editor, wrap_width, gutter_width, first_visible_row)
    {
        frame.set_cursor_position(position);
    }
}

fn cursor_position(
    area: Rect,
    editor: &TextArea,
    wrap_width: usize,
    gutter_width: usize,
    first_visible_row: usize,
) -> Option<(u16, u16)> {
    if area.width == 0 || area.height == 0 {
        return None;
    }
    let (x, y) = editor.visual_position(wrap_width);
    let visible_y = y.saturating_sub(first_visible_row);
    Some((
        area.x.saturating_add(to_u16(
            (gutter_width + x).min(usize::from(area.width.saturating_sub(1))),
        )),
        area.y.saturating_add(to_u16(
            visible_y.min(usize::from(area.height.saturating_sub(1))),
        )),
    ))
}

fn centered(area: Rect, width: u16, height: u16) -> Rect {
    let width = width.min(area.width.saturating_sub(2)).max(1);
    let height = height.min(area.height.saturating_sub(2)).max(1);
    let x = area.x + area.width.saturating_sub(width) / 2;
    let y = area.y + area.height.saturating_sub(height) / 2;
    Rect::new(x, y, width, height)
}

fn to_u16(value: usize) -> u16 {
    u16::try_from(value).unwrap_or(u16::MAX)
}

#[cfg(test)]
mod tests {
    use super::{cursor_position, draw_dialog, popup_background};
    use crate::{editor::TextArea, manager::Dialog};
    use ratatui::{Terminal, backend::TestBackend, layout::Rect, widgets::Block};

    #[test]
    fn cursor_is_placed_on_the_active_multiline_row() {
        let editor = TextArea::new("one\ntwo\nthree");
        // No gutter (dialog-style), wrap width 20, cursor-anchored first row.
        assert_eq!(
            cursor_position(Rect::new(10, 4, 20, 2), &editor, 20, 0, 1),
            Some((15, 5))
        );
    }

    #[test]
    fn dialog_paints_an_opaque_background() -> anyhow::Result<()> {
        let backend = TestBackend::new(80, 24);
        let mut terminal = Terminal::new(backend)?;
        terminal.draw(|frame| {
            frame.render_widget(Block::default(), frame.area());
            draw_dialog(
                frame,
                &Dialog::Confirm {
                    message: "Delete?".to_string(),
                    action: crate::manager::ConfirmAction::DiscardFile,
                },
            );
        })?;

        let cell = terminal
            .backend()
            .buffer()
            .cell((40, 12))
            .ok_or_else(|| anyhow::anyhow!("Popup center is outside the terminal buffer"))?;
        assert_eq!(cell.bg, popup_background());
        Ok(())
    }
}
