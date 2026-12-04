use crate::{
    manager::{App, MonitorFocus},
    ui,
};
use ratatui::{
    Frame,
    layout::Rect,
    text::{Line, Text},
    widgets::{Borders, Padding, Paragraph, Wrap},
};

use super::common;

pub(super) fn render_selected_details(frame: &mut Frame<'_>, area: Rect, app: &App) {
    let node = app.selected_progress_node();
    let title = node.map_or(" Step details ", |node| node.title.as_str());
    let contents = node
        .and_then(|node| node.step.as_ref())
        .and_then(|step| serde_json::to_string_pretty(step).ok())
        .unwrap_or_else(|| "Select a progress item to inspect its workflow step.".to_string());
    let text = Text::from(contents.lines().map(Line::from).collect::<Vec<Line<'_>>>());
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
