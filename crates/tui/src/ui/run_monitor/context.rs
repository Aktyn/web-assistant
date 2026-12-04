use ratatui::{
    Frame,
    layout::Rect,
    text::Text,
    widgets::{Borders, Padding, Paragraph, Wrap},
};

use super::common;
use crate::{
    highlighter::highlight_code_lang,
    manager::{App, MonitorFocus},
};

pub(super) fn render_selected_context(frame: &mut Frame<'_>, area: Rect, app: &App) {
    let node = app.selected_progress_node();
    let context = node
        .map(|node| &node.context)
        .or_else(|| app.run.as_ref().map(|run| &run.context));
    let text = context.map_or_else(
        || Text::from("Select a progress item to inspect its context snapshot."),
        |context| {
            // Serialize context to JSON and highlight it
            let json = serde_json::to_string_pretty(context)
                .unwrap_or_else(|_| "Failed to serialize context".to_string());
            highlight_code_lang(&json, "json")
        },
    );
    frame.render_widget(
        Paragraph::new(text)
            .block(
                common::focused_block(
                    " Context snapshot ",
                    app.monitor_focus == MonitorFocus::Context,
                )
                .borders(Borders::ALL & !Borders::RIGHT)
                .padding(Padding::horizontal(1)),
            )
            .wrap(Wrap { trim: false })
            .scroll((app.context_scroll, 0)),
        area,
    );
}
