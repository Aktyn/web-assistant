use ratatui::text::{Line, Text};

#[derive(Debug, Clone)]
pub(crate) struct TextArea {
    chars: Vec<char>,
    cursor: usize,
}

impl TextArea {
    pub(crate) fn new(value: &str) -> Self {
        let chars = value.chars().collect::<Vec<_>>();
        let cursor = chars.len();
        Self { chars, cursor }
    }

    pub(crate) fn value(&self) -> String {
        self.chars.iter().collect()
    }

    pub(crate) fn insert(&mut self, character: char) {
        self.chars.insert(self.cursor, character);
        self.cursor += 1;
    }

    pub(crate) fn backspace(&mut self) {
        if self.cursor > 0 {
            self.cursor -= 1;
            self.chars.remove(self.cursor);
        }
    }

    pub(crate) fn delete(&mut self) {
        if self.cursor < self.chars.len() {
            self.chars.remove(self.cursor);
        }
    }

    pub(crate) fn left(&mut self) {
        self.cursor = self.cursor.saturating_sub(1);
    }

    pub(crate) fn right(&mut self) {
        self.cursor = (self.cursor + 1).min(self.chars.len());
    }

    pub(crate) fn home(&mut self) {
        self.cursor = self
            .chars
            .iter()
            .rposition(|character| *character == '\n')
            .map_or(0, |index| index + 1);
    }

    pub(crate) fn end(&mut self) {
        self.cursor = self
            .chars
            .iter()
            .enumerate()
            .skip(self.cursor)
            .find_map(|(index, character)| (*character == '\n').then_some(index))
            .unwrap_or(self.chars.len());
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
}
