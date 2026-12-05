use ratatui::{Frame, layout::Rect, style::Color};

use crate::{manager::editor, ui};

/// Ensures that popup background is not transparent
pub(super) fn popup_background() -> Color {
    let palette = ui::palette();
    if palette.background == Color::Reset {
        Color::Rgb(24, 28, 36)
    } else {
        palette.background
    }
}

pub(super) fn place_cursor(
    frame: &mut Frame<'_>,
    area: Rect,
    editor: &editor::TextArea,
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

pub(super) fn cursor_position(
    area: Rect,
    editor: &editor::TextArea,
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

fn to_u16(value: usize) -> u16 {
    u16::try_from(value).unwrap_or(u16::MAX)
}
