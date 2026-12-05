use crate::{
    manager::{
        App, MonitorFocus,
        progress::{ProgressRow, ProgressStatus},
    },
    ui,
};
use ratatui::{
    Frame,
    layout::Rect,
    style::Style,
    text::{Line, Span, Text},
    widgets::{Borders, List, ListItem, ListState},
};

use super::common;

pub(super) fn render_progress_history(frame: &mut Frame<'_>, area: Rect, app: &App) {
    let palette = ui::palette();
    let rows = app.progress_rows();
    let selected_path = app
        .run
        .as_ref()
        .and_then(|run| run.selected_progress.as_ref());
    let selected = selected_path.and_then(|path| rows.iter().position(|row| row.path == *path));
    let items = if rows.is_empty() {
        vec![ListItem::new("Progress events will appear here.")]
    } else {
        rows.iter()
            .map(|row| progress_item(row, area.width.saturating_sub(6), palette.style))
            .collect()
    };
    let mut state = ListState::default();
    state.select(selected);
    frame.render_stateful_widget(
        List::new(items)
            .block(
                common::focused_block(
                    " Progress history ",
                    app.monitor_focus == MonitorFocus::Progress,
                )
                .borders(Borders::ALL & !Borders::LEFT),
            )
            .highlight_symbol("▸ ")
            .highlight_style(palette.style.fg(palette.accent).bold())
            .style(palette.style),
        area,
        &mut state,
    );
}

fn progress_item(row: &ProgressRow, width: u16, base_style: Style) -> ListItem<'static> {
    let palette = ui::palette();
    let indentation = "  ".repeat(row.depth.min(20));
    let branch = if !row.has_children {
        "• "
    } else if row.collapsed {
        "▸ "
    } else {
        "▾ "
    };
    let (marker, status_style) = match row.status {
        ProgressStatus::Running => ("▶", palette.style.fg(palette.accent).bold()),
        ProgressStatus::Completed => ("✓", palette.style.fg(palette.success_foreground)),
        ProgressStatus::Failed => ("✗", palette.style.fg(palette.error_foreground)),
        ProgressStatus::Stopped => ("■", palette.style.fg(palette.muted_foreground)),
    };
    let title_prefix = format!("{indentation}{marker} {branch}");
    let title_width =
        width.saturating_sub(u16::try_from(title_prefix.chars().count()).unwrap_or(u16::MAX));
    let title = common::truncate_to_width(&row.title, title_width);
    let mut lines = vec![Line::from(vec![
        Span::styled(title_prefix, status_style),
        Span::styled(title, base_style),
    ])];
    if !row.detail.is_empty() {
        let detail_prefix = format!("{indentation}    ");
        let detail_width =
            width.saturating_sub(u16::try_from(detail_prefix.chars().count()).unwrap_or(u16::MAX));
        lines.push(Line::from(vec![
            Span::raw(detail_prefix),
            Span::styled(
                common::truncate_to_width(&row.detail, detail_width),
                palette.muted_foreground,
            ),
        ]));
    }
    ListItem::new(Text::from(lines)).style(base_style)
}
