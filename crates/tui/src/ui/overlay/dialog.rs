use ratatui::{
    Frame,
    layout::{Alignment, HorizontalAlignment, Rect},
    text::{Line, Span, Text},
    widgets::{Block, BorderType, Clear, Padding, Paragraph},
};
use serde_json::Value;

use super::common;
use crate::{manager::dialog::TextInputKind, manager::editor::TextArea, ui};

fn centered(area: Rect, width: u16, height: u16) -> Rect {
    let width = width.min(area.width.saturating_sub(2)).max(1);
    let height = height.min(area.height.saturating_sub(2)).max(1);
    let x = area.x + area.width.saturating_sub(width) / 2;
    let y = area.y + area.height.saturating_sub(height) / 2;
    Rect::new(x, y, width, height)
}

pub(super) fn draw_text_dialog(
    frame: &mut Frame<'_>,
    title: &String,
    editor: &TextArea,
    input_kind: TextInputKind,
) {
    let palette = ui::palette();
    let area = centered(frame.area(), 76, 80);

    frame.render_widget(Clear, area);
    frame.render_widget(
        Block::default().style(palette.style.bg(common::popup_background())),
        area,
    );

    let help = match input_kind {
        TextInputKind::Text => "Enter newline · Ctrl+S accept · Esc cancel",
        TextInputKind::Number => "Digits/sign/decimal · Enter accept · Esc cancel",
    };
    let block = Block::bordered()
        .title(format!(" {title} · {help} "))
        .title_style(palette.style.bg(common::popup_background()))
        .border_style(palette.accent)
        .border_type(BorderType::Rounded)
        .style(common::popup_background());
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let content = editor.visible_text(inner.width as usize, inner.height as usize);
    frame.render_widget(
        Paragraph::new(content).style(palette.style.bg(common::popup_background())),
        inner,
    );
    // Dialog's visible_text is cursor-anchored; mirror the window.
    let (_, cursor_row) = editor.visual_position(inner.width as usize);
    let first_visible_row = cursor_row.saturating_sub(usize::from(inner.height.saturating_sub(1)));
    common::place_cursor(
        frame,
        inner,
        editor,
        inner.width as usize,
        0,
        first_visible_row,
    );
}

pub(super) fn draw_select_dialog(
    frame: &mut Frame<'_>,
    title: &String,
    templates: &Vec<(&'static str, Value)>,
    selected: usize,
) {
    let palette = ui::palette();
    let area = centered(frame.area(), 76, 80);

    frame.render_widget(Clear, area);
    frame.render_widget(
        Block::default().style(palette.style.bg(common::popup_background())),
        area,
    );

    let lines = templates.iter().enumerate().map(|(index, (name, _))| {
        let style = if index == selected {
            palette
                .style
                .fg(palette.accent)
                .bg(common::popup_background())
                .bold()
        } else {
            palette.style.bg(common::popup_background())
        };
        Line::from(Span::styled(
            format!("{} {}", if index == selected { "›" } else { " " }, name),
            style,
        ))
    });
    frame.render_widget(
        Paragraph::new(Text::from_iter(lines))
            .style(palette.style.bg(common::popup_background()))
            .block(
                Block::bordered()
                    .title(format!(" {title} · Enter select · Esc cancel "))
                    .title_style(palette.style.bg(common::popup_background()))
                    .border_style(palette.accent)
                    .border_type(BorderType::Rounded)
                    .style(common::popup_background()),
            ),
        area,
    );
}

pub(super) fn draw_confirm_dialog(frame: &mut Frame<'_>, message: &str) {
    let palette = ui::palette();
    let area = centered(frame.area(), 76, 80);

    let paragraph = Paragraph::new(message)
        .alignment(Alignment::Center)
        .style(palette.style.bg(common::popup_background()))
        .block(
            Block::bordered()
                .title(" Confirm · y yes · n no ")
                .title_style(palette.style.bg(common::popup_background()))
                .title_alignment(HorizontalAlignment::Center)
                .border_style(palette.warning_foreground)
                .border_type(BorderType::Rounded)
                .padding(Padding::uniform(1))
                .style(palette.style.bg(common::popup_background())),
        );
    let lines_count = paragraph.line_count(area.width - 2);
    let popup_height = u16::try_from(lines_count)
        .unwrap_or(u16::MAX)
        .saturating_add(4)
        .max(5);
    let resized_area = centered(frame.area(), area.width, popup_height);
    frame.render_widget(Clear, resized_area);
    frame.render_widget(
        Block::default().style(palette.style.bg(common::popup_background())),
        resized_area,
    );
    frame.render_widget(paragraph, resized_area);
}
