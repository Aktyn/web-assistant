mod common;
mod dialog;

use crate::manager::{dialog::Dialog, editor};
use crate::ui;
use ratatui::widgets::BorderType;
use ratatui::{
    Frame,
    widgets::{Block, Clear, Paragraph},
};

pub(super) fn draw_dialog(frame: &mut Frame<'_>, dialog: &Dialog) {
    match dialog {
        Dialog::Text {
            title,
            editor,
            input_kind,
            ..
        } => {
            dialog::draw_text_dialog(frame, title, editor, *input_kind);
        }
        Dialog::ChooseTemplate {
            title,
            templates,
            selected,
            ..
        } => dialog::draw_select_dialog(frame, title, templates, *selected),
        Dialog::Confirm { message, .. } => {
            dialog::draw_confirm_dialog(frame, message);
        }
    }
}

pub(super) fn draw_file_editor(frame: &mut Frame<'_>, open_file: &mut editor::OpenFile) {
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
        .title_style(palette.style.bg(common::popup_background()))
        .border_style(palette.separator_style)
        .border_type(BorderType::Rounded)
        .style(common::popup_background());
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
        Paragraph::new(content).style(palette.style.bg(common::popup_background())),
        inner,
    );
    common::place_cursor(
        frame,
        inner,
        &open_file.editor,
        content_width as usize,
        gutter_width,
        open_file.editor.scroll(),
    );
}

fn refresh_highlighted_cache(open_file: &mut editor::OpenFile) {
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

#[cfg(test)]
mod tests {
    use super::common::{cursor_position, popup_background};
    use super::draw_dialog;
    use crate::manager::{
        dialog::{ConfirmAction, Dialog},
        editor::TextArea,
    };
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
                    action: ConfirmAction::DiscardFile,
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
