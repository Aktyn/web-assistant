use ratatui::style::Color;

pub(crate) struct Palette {
    pub(crate) muted_foreground: Color,
    pub(crate) foreground: Color,
}

pub(crate) fn palette() -> Palette {
    Palette {
        muted_foreground: Color::Gray,
        foreground: Color::White,
    }
}
