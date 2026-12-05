use ratatui::style::Style;
use ratatui::text::{Line, Span, Text};
use std::path::PathBuf;

#[derive(Debug)]
pub(crate) struct OpenFile {
    pub(crate) path: PathBuf,
    pub(crate) editor: TextArea,
    pub(crate) dirty: bool,
    pub(crate) highlighted: Option<Vec<Line<'static>>>,
    pub(crate) highlighted_revision: u64,
}

#[derive(Debug, Clone)]
pub(crate) struct TextArea {
    chars: Vec<char>,
    cursor: usize,
    revision: u64,
    /// First visible row; only changes when the cursor leaves the view.
    scroll: usize,
    /// Viewport height from the last render, used by PageUp/PageDown.
    viewport_height: usize,
}

impl TextArea {
    pub(crate) fn new(value: &str) -> Self {
        let chars = value.chars().collect::<Vec<_>>();
        let cursor = chars.len();
        Self {
            chars,
            cursor,
            revision: 0,
            scroll: 0,
            viewport_height: 0,
        }
    }

    pub(crate) fn value(&self) -> String {
        self.chars.iter().collect()
    }

    pub(crate) fn revision(&self) -> u64 {
        self.revision
    }

    /// The first visible visual row (see [`Self::sync_scroll`]).
    pub(crate) fn scroll(&self) -> usize {
        self.scroll
    }

    pub(crate) fn insert(&mut self, character: char) {
        self.chars.insert(self.cursor, character);
        self.cursor += 1;
        self.revision += 1;
    }

    pub(crate) fn backspace(&mut self) {
        if self.cursor > 0 {
            self.cursor -= 1;
            self.chars.remove(self.cursor);
            self.revision += 1;
        }
    }

    pub(crate) fn delete(&mut self) {
        if self.cursor < self.chars.len() {
            self.chars.remove(self.cursor);
            self.revision += 1;
        }
    }

    pub(crate) fn left(&mut self) {
        self.cursor = self.cursor.saturating_sub(1);
    }

    pub(crate) fn right(&mut self) {
        self.cursor = (self.cursor + 1).min(self.chars.len());
    }

    pub(crate) fn home(&mut self) {
        self.cursor = 0;
    }

    pub(crate) fn end(&mut self) {
        self.cursor = self.chars.len();
    }

    pub(crate) fn up(&mut self) {
        let (column, row) = self.position();
        if row == 0 {
            return;
        }
        let target_row = row - 1;
        let target_start = self.line_start(target_row);
        let target_end = self.line_end(target_start);
        self.cursor = (target_start + column).min(target_end);
    }

    pub(crate) fn down(&mut self) {
        let (column, row) = self.position();
        let target_start = self.line_start(row + 1);
        if target_start == self.chars.len() && !self.chars.ends_with(&['\n']) {
            return;
        }
        let target_end = self.line_end(target_start);
        self.cursor = (target_start + column).min(target_end);
    }

    /// Keeps the cursor inside the visible window without re-centering on
    /// every keystroke; records the viewport height for PageUp/PageDown.
    pub(crate) fn sync_scroll(&mut self, width: usize, height: usize) {
        let height = height.max(1);
        self.viewport_height = height;
        let (_, cursor_row) = self.visual_position(width);
        if cursor_row < self.scroll {
            self.scroll = cursor_row;
        } else if cursor_row >= self.scroll + height {
            self.scroll = cursor_row - height + 1;
        }
        let max_scroll = self.total_visual_rows(width).saturating_sub(height);
        self.scroll = self.scroll.min(max_scroll);
    }

    /// Total wrapped visual rows at `width`, matching [`Self::visual_position`].
    fn total_visual_rows(&self, width: usize) -> usize {
        let width = width.max(1);
        self.chars
            .as_slice()
            .split(|character| *character == '\n')
            .map(|line| line.len().max(1).div_ceil(width))
            .sum()
    }

    pub(crate) fn page_up(&mut self) {
        let height = self.viewport_height.max(1);
        let (column, row) = self.position();
        if row == 0 {
            return;
        }
        let target_row = row.saturating_sub(height.saturating_sub(1));
        let target_start = self.line_start(target_row);
        let target_end = self.line_end(target_start);
        self.cursor = (target_start + column).min(target_end);
    }

    pub(crate) fn page_down(&mut self) {
        let height = self.viewport_height.max(1);
        let (column, row) = self.position();
        let total_lines = self.chars.iter().filter(|c| **c == '\n').count() + 1;
        if row >= total_lines.saturating_sub(1) {
            return;
        }
        let target_row = (row + height.saturating_sub(1)).min(total_lines - 1);
        let target_start = self.line_start(target_row);
        let target_end = self.line_end(target_start);
        self.cursor = (target_start + column).min(target_end);
    }

    pub(crate) fn position(&self) -> (usize, usize) {
        let before = &self.chars[..self.cursor];
        let row = before
            .iter()
            .filter(|character| **character == '\n')
            .count();
        let column = before
            .iter()
            .rposition(|character| *character == '\n')
            .map_or(before.len(), |index| before.len() - index - 1);
        (column, row)
    }

    pub(crate) fn visual_position(&self, width: usize) -> (usize, usize) {
        let width = width.max(1);
        let (column, row) = self.position();
        let prior_lines = self.chars[..self.cursor]
            .split(|character| *character == '\n')
            .take(row)
            .map(|line| line.len().max(1).div_ceil(width))
            .sum::<usize>();
        (column % width, prior_lines + column / width)
    }

    pub(crate) fn visible_text(&self, width: usize, height: usize) -> Text<'static> {
        let value = self.value();
        let width = width.max(1);
        let mut lines = Vec::new();
        for source_line in value.split('\n') {
            if source_line.is_empty() {
                lines.push(String::new());
                continue;
            }
            let mut line = String::new();
            let mut line_width = 0usize;
            for character in source_line.chars() {
                if line_width >= width {
                    lines.push(std::mem::take(&mut line));
                    line_width = 0;
                }
                line.push(character);
                line_width += 1;
            }
            lines.push(line);
        }

        let (_, cursor_row) = self.visual_position(width);
        let first = cursor_row.saturating_sub(height.saturating_sub(1));
        Text::from(
            lines
                .into_iter()
                .skip(first)
                .take(height)
                .map(Line::from)
                .collect::<Vec<_>>(),
        )
    }

    /// Visible text with line numbers; call [`Self::sync_scroll`] first.
    pub(crate) fn visible_text_with_line_numbers(
        &self,
        width: usize,
        height: usize,
        line_number_width: usize,
    ) -> Text<'static> {
        let value = self.value();
        let width = width.max(1);
        let height = height.max(1);
        let mut lines = Vec::new();
        for (line_number, source_line) in (1..).zip(value.split('\n')) {
            let mut line = String::new();
            let mut line_width = 0usize;
            let mut continuation = false;
            for character in source_line.chars() {
                if line_width >= width {
                    lines.push(Self::guttered_line(
                        &line,
                        line_number,
                        line_number_width,
                        continuation,
                    ));
                    continuation = true;
                    line.clear();
                    line_width = 0;
                }
                line.push(character);
                line_width += 1;
            }
            lines.push(Self::guttered_line(
                &line,
                line_number,
                line_number_width,
                continuation,
            ));
        }

        let first = self.scroll.min(lines.len().saturating_sub(height));
        Text::from(
            lines
                .into_iter()
                .skip(first)
                .take(height)
                .map(Line::from)
                .collect::<Vec<_>>(),
        )
    }

    /// Gutter-prefixed row; wrapped continuations get a blank gutter.
    fn guttered_line(line: &str, number: usize, width: usize, continuation: bool) -> String {
        if continuation {
            format!("{} │ {line}", " ".repeat(width))
        } else {
            format!("{number:>width$} │ {line}")
        }
    }

    /// Highlighted variant of [`Self::visible_text_with_line_numbers`].
    pub(crate) fn visible_highlighted_with_line_numbers(
        &self,
        width: usize,
        height: usize,
        highlighted: &[Line<'static>],
        line_number_width: usize,
    ) -> Text<'static> {
        let width = width.max(1);
        let height = height.max(1);
        let gutter_style = Style::default().fg(ratatui::style::Color::DarkGray);
        let mut lines: Vec<Line<'static>> = Vec::new();
        for (line_number, source_line) in (1..).zip(highlighted.iter()) {
            let mut current = Vec::new();
            let mut line_width = 0usize;
            let mut continuation = false;
            for span in &source_line.spans {
                let text: &str = &span.content;
                let mut offset = 0usize;
                for character in text.chars() {
                    if line_width >= width {
                        lines.push(Self::gutter_highlighted_line(
                            line_number,
                            line_number_width,
                            continuation,
                            std::mem::take(&mut current),
                            gutter_style,
                        ));
                        continuation = true;
                        line_width = 0;
                    }
                    let end = offset + character.len_utf8();
                    current.push(Span::styled(text[offset..end].to_string(), span.style));
                    offset = end;
                    line_width += 1;
                }
            }
            lines.push(Self::gutter_highlighted_line(
                line_number,
                line_number_width,
                continuation,
                current,
                gutter_style,
            ));
        }

        let first = self.scroll.min(lines.len().saturating_sub(height));
        Text::from(
            lines
                .into_iter()
                .skip(first)
                .take(height)
                .collect::<Vec<_>>(),
        )
    }

    fn gutter_highlighted_line(
        number: usize,
        width: usize,
        continuation: bool,
        content: Vec<Span<'static>>,
        style: Style,
    ) -> Line<'static> {
        let gutter_text = if continuation {
            format!("{} │ ", " ".repeat(width))
        } else {
            format!("{number:>width$} │ ")
        };
        let mut spans = vec![Span::styled(gutter_text, style)];
        spans.extend(content);
        Line::from_iter(spans)
    }

    fn line_start(&self, row: usize) -> usize {
        if row == 0 {
            return 0;
        }
        self.chars
            .iter()
            .enumerate()
            .filter(|(_, character)| **character == '\n')
            .nth(row - 1)
            .map_or(self.chars.len(), |(index, _)| index + 1)
    }

    fn line_end(&self, start: usize) -> usize {
        self.chars
            .iter()
            .enumerate()
            .skip(start)
            .find_map(|(index, character)| (*character == '\n').then_some(index))
            .unwrap_or(self.chars.len())
    }
}

#[cfg(test)]
mod tests {
    use super::TextArea;

    #[test]
    fn preserves_long_multiline_text_and_cursor_moves_by_line() {
        let long_line = "a".repeat(2_000);
        let source = format!("{long_line}\nsecond");
        let mut editor = TextArea::new(&source);
        editor.home();
        editor.up();
        editor.down();
        assert_eq!(editor.position(), (0, 1));
        editor.insert('\n');
        assert_eq!(editor.value(), format!("{long_line}\n\nsecond"));
    }

    #[test]
    fn cursor_position_tracks_multiline_and_wrapped_lines() {
        let editor = TextArea::new("first\nsecond\nthird");
        assert_eq!(editor.visual_position(20), (5, 2));
        assert_eq!(editor.visual_position(5), (0, 4));
    }

    #[test]
    fn highlighted_wrapping_matches_plain_wrapping() {
        let source = format!("const a = 1;\n{}", "b".repeat(50));
        let highlighted =
            crate::highlighter::highlighted_lines(source.as_str(), std::path::Path::new("x.js"));
        assert!(
            highlighted.is_some(),
            "js syntax should be available in the default syntect set"
        );
        let Some(highlighted) = highlighted else {
            return;
        };
        let editor = TextArea::new(&source);
        let plain = editor.visible_text_with_line_numbers(20, 100, 3);
        let styled = editor.visible_highlighted_with_line_numbers(20, 100, &highlighted, 3);
        let text_of = |text: &ratatui::text::Text| {
            text.lines
                .iter()
                .map(|line| {
                    line.spans.iter().fold(String::new(), |mut acc, span| {
                        acc.push_str(&span.content);
                        acc
                    })
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(text_of(&plain), text_of(&styled));
    }

    #[test]
    fn scroll_stays_put_until_the_cursor_leaves_the_view() {
        let source = (0..30)
            .map(|i| format!("line {i}"))
            .collect::<Vec<_>>()
            .join("\n");
        let mut editor = TextArea::new(&source);
        let width = 80usize;
        let height = 10usize;

        // Cursor starts at the end; sync brings the view to the bottom.
        editor.sync_scroll(width, height);
        let scroll_at_bottom = editor.scroll();
        assert_eq!(scroll_at_bottom, 20); // last 10 of 30 lines

        // Moving up within the visible window must NOT scroll.
        for _ in 0..5 {
            editor.up();
            editor.sync_scroll(width, height);
        }
        assert_eq!(editor.scroll(), scroll_at_bottom);

        // Moving up past the top edge scrolls the view up with the cursor.
        for _ in 0..10 {
            editor.up();
            editor.sync_scroll(width, height);
        }
        assert!(editor.scroll() < scroll_at_bottom);
    }

    #[test]
    fn scroll_follows_the_cursor_moving_down_past_the_view() {
        let source = (0..30)
            .map(|i| format!("line {i}"))
            .collect::<Vec<_>>()
            .join("\n");
        let mut editor = TextArea::new(&source);
        let width = 80usize;
        let height = 10usize;

        editor.home();
        editor.sync_scroll(width, height);
        assert_eq!(editor.scroll(), 0);

        // Move down within the first 10 lines: no scroll.
        for _ in 0..8 {
            editor.down();
            editor.sync_scroll(width, height);
        }
        assert_eq!(editor.scroll(), 0);

        // One more down takes the cursor to line 9 (still visible) -> no scroll.
        editor.down();
        editor.sync_scroll(width, height);
        assert_eq!(editor.scroll(), 0);

        // Past the bottom edge: view scrolls to keep the cursor visible.
        editor.down();
        editor.sync_scroll(width, height);
        assert_eq!(editor.scroll(), 1);
    }
}
