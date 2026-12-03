use ratatui::{
    Frame,
    layout::Rect,
    text::{Line, Span, Text},
    widgets::{Borders, Padding, Paragraph, Wrap},
};

use super::common;
use crate::{manager::App, ui};

pub(super) fn render_progress_history(frame: &mut Frame, area: Rect, app: &App) {
    let palette = ui::palette();
    let run_state = app.run.as_ref();
    let mut progress = Vec::new();
    if let Some(run) = run_state {
        progress.extend(run.events.iter().map(|event| {
            Line::from(Span::styled(
                event.text.clone(),
                if event.in_progress {
                    palette.foreground
                } else if event.is_error {
                    palette.error_foreground
                } else {
                    palette.success_foreground
                },
            ))
        }));
    } else {
        progress.push(Line::from("Progress events will appear here."));
    }
    let content_width = usize::from(area.width.saturating_sub(2)).max(1);
    let total_lines = visual_line_count(&progress, content_width);
    let visible_lines = usize::from(area.height.saturating_sub(2));
    let scroll =
        history_scroll_offset(total_lines, visible_lines, usize::from(app.progress_scroll));
    frame.render_widget(
        Paragraph::new(Text::from(progress))
            .block(
                common::focused_block(" Progress history ", !app.context_focused)
                    .borders(Borders::TOP | Borders::BOTTOM)
                    .padding(Padding::horizontal(1)),
            )
            .scroll((u16::try_from(scroll).unwrap_or(u16::MAX), 0))
            .wrap(Wrap { trim: false }),
        area,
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
