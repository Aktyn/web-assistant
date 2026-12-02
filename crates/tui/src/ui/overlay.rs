use super::theme::ACCENT;
use crate::{
    editor::TextArea,
    manager::{Dialog, OpenFile},
};
use ratatui::{
    Frame,
    layout::{Alignment, Rect},
    style::{Color, Style},
    text::{Line, Span, Text},
    widgets::{Block, Clear, Paragraph},
};

const POPUP_BACKGROUND: Color = Color::Rgb(24, 28, 36);

pub(super) fn draw_dialog(frame: &mut Frame<'_>, dialog: &Dialog) {
    let area = centered(frame.area(), 76, 80);
    frame.render_widget(Clear, area);
    frame.render_widget(
        Block::default().style(Style::default().bg(POPUP_BACKGROUND)),
        area,
    );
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
                .border_style(Style::default().fg(ACCENT))
                .style(Style::default().bg(POPUP_BACKGROUND));
            let inner = block.inner(area);
            frame.render_widget(block, area);
            let content = editor.visible_text(inner.width as usize, inner.height as usize);
            frame.render_widget(
                Paragraph::new(content)
                    .style(Style::default().fg(Color::White).bg(POPUP_BACKGROUND)),
                inner,
            );
            place_cursor(frame, inner, editor);
        }
        Dialog::ChooseTemplate {
            title,
            templates,
            selected,
            ..
        } => {
            let lines = templates.iter().enumerate().map(|(index, (name, _))| {
                let style = if index == *selected {
                    Style::default().fg(ACCENT).bold()
                } else {
                    Style::default().fg(Color::White)
                };
                Line::from(Span::styled(
                    format!("{} {}", if index == *selected { "›" } else { " " }, name),
                    style,
                ))
            });
            frame.render_widget(
                Paragraph::new(Text::from_iter(lines))
                    .style(Style::default().fg(Color::White).bg(POPUP_BACKGROUND))
                    .block(
                        Block::bordered()
                            .title(format!(" {title} · Enter select · Esc cancel "))
                            .border_style(Style::default().fg(ACCENT))
                            .style(Style::default().bg(POPUP_BACKGROUND)),
                    ),
                area,
            );
        }
        Dialog::Confirm { message, .. } => {
            frame.render_widget(
                Paragraph::new(message.as_str())
                    .alignment(Alignment::Center)
                    .style(Style::default().fg(Color::White).bg(POPUP_BACKGROUND))
                    .block(
                        Block::bordered()
                            .title(" Confirm · y yes · n no ")
                            .border_style(Style::default().fg(Color::Yellow))
                            .style(Style::default().bg(POPUP_BACKGROUND)),
                    ),
                area,
            );
        }
    }
}

pub(super) fn draw_file_editor(frame: &mut Frame<'_>, open_file: &OpenFile) {
    let area = frame.area().inner(ratatui::layout::Margin::new(1, 1));
    frame.render_widget(Clear, area);
    let block = Block::bordered()
        .title(format!(
            " {}{} · Ctrl+S save · Esc close ",
            open_file.path.display(),
            if open_file.dirty { " *" } else { "" }
        ))
        .border_style(Style::default().fg(ACCENT))
        .style(Style::default().bg(POPUP_BACKGROUND));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let content = open_file
        .editor
        .visible_text(inner.width as usize, inner.height as usize);
    frame.render_widget(
        Paragraph::new(content).style(Style::default().fg(Color::White).bg(POPUP_BACKGROUND)),
        inner,
    );
    place_cursor(frame, inner, &open_file.editor);
}

fn place_cursor(frame: &mut Frame<'_>, area: Rect, editor: &TextArea) {
    if let Some(position) = cursor_position(area, editor) {
        frame.set_cursor_position(position);
    }
}

fn cursor_position(area: Rect, editor: &TextArea) -> Option<(u16, u16)> {
    if area.width == 0 || area.height == 0 {
        return None;
    }
    let (x, y) = editor.visual_position(area.width as usize);
    let first_visible_row = y.saturating_sub(area.height.saturating_sub(1) as usize);
    let visible_y = y.saturating_sub(first_visible_row);
    Some((
        area.x
            .saturating_add(to_u16(x.min(usize::from(area.width.saturating_sub(1))))),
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
    use super::{POPUP_BACKGROUND, cursor_position, draw_dialog};
    use crate::{editor::TextArea, manager::Dialog};
    use ratatui::{
        Terminal,
        backend::TestBackend,
        layout::Rect,
        style::{Color, Style},
        widgets::Block,
    };

    #[test]
    fn cursor_is_placed_on_the_active_multiline_row() {
        let editor = TextArea::new("one\ntwo\nthree");
        assert_eq!(
            cursor_position(Rect::new(10, 4, 20, 2), &editor),
            Some((15, 5))
        );
    }

    #[test]
    fn dialog_paints_an_opaque_background() -> anyhow::Result<()> {
        let backend = TestBackend::new(80, 24);
        let mut terminal = Terminal::new(backend)?;
        terminal.draw(|frame| {
            frame.render_widget(
                Block::default().style(Style::default().bg(Color::Blue)),
                frame.area(),
            );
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
        assert_eq!(cell.bg, POPUP_BACKGROUND);
        Ok(())
    }
}
