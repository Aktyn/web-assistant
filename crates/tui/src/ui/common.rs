use ratatui::{
    symbols::merge::MergeStrategy,
    widgets::{Block, BorderType},
};

pub(crate) fn focused_block(
    title: impl Into<ratatui::text::Line<'static>>,
    focused: bool,
) -> Block<'static> {
    let palette = super::palette();

    let title_style = if focused {
        palette.style.fg(palette.accent).bold()
    } else {
        palette.style.fg(palette.muted_foreground).dim()
    };

    Block::bordered()
        .merge_borders(MergeStrategy::Exact)
        .title(title)
        .title_style(title_style)
        .style(palette.style)
        .border_style(if focused {
            palette.accent
        } else {
            palette.border
        })
        .border_type(if focused {
            BorderType::Thick
        } else {
            BorderType::Plain
        })
}
