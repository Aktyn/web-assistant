use crate::{
    highlighter::highlight_code_lang,
    manager::{App, MonitorFocus},
    ui,
};
use ratatui::{
    Frame,
    layout::Rect,
    text::Text,
    widgets::{Borders, Padding, Paragraph, Wrap},
};

use super::common;

pub(super) fn render_selected_details(frame: &mut Frame<'_>, area: Rect, app: &App) {
    let node = app.selected_progress_node();
    let title = node.map_or(" Step details ", |node| node.title.as_str());

    let text = if let Some(node) = node {
        if let Some(step) = node.step.as_ref() {
            if let Some(script) = step
                .get("action")
                .and_then(|a| a.get("script"))
                .and_then(|s| s.as_str())
            {
                highlight_code_lang(script, "js")
            } else {
                let contents = serde_json::to_string_pretty(step)
                    .unwrap_or_else(|_| "Failed to serialize step".to_string());
                Text::from(contents)
            }
        } else {
            Text::from("Select a progress item to inspect its workflow step.")
        }
    } else {
        Text::from("Select a progress item to inspect its workflow step.")
    };

    frame.render_widget(
        Paragraph::new(text)
            .block(
                common::focused_block(
                    format!(" {title} "),
                    app.monitor_focus == MonitorFocus::Details,
                )
                .borders(Borders::ALL & !Borders::RIGHT)
                .padding(Padding::horizontal(1)),
            )
            .wrap(Wrap { trim: false })
            .scroll((app.detail_scroll, 0))
            .style(ui::palette().style),
        area,
    );
}
