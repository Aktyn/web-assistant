mod context;
mod details;
mod progress;
mod summary;

use super::common;
use crate::manager::{App, MonitorFocus};
use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect, Spacing},
};

pub(super) fn draw(frame: &mut Frame<'_>, area: Rect, app: &mut App) {
    let [summary_area, body_area] = Layout::vertical([Constraint::Length(4), Constraint::Fill(1)])
        .spacing(Spacing::Overlap(1))
        .areas(area);
    let [progress_area, sidebar_area] =
        Layout::horizontal([Constraint::Fill(3), Constraint::Fill(2)])
            .spacing(Spacing::Overlap(1))
            .areas(body_area);
    let [details_area, snapshot_area] =
        Layout::vertical([Constraint::Fill(1), Constraint::Fill(1)])
            .spacing(Spacing::Overlap(1))
            .areas(sidebar_area);

    summary::render_monitor_summary(frame, summary_area, app);
    match app.monitor_focus {
        MonitorFocus::Progress => {
            details::render_selected_details(frame, details_area, app);
            context::render_selected_context(frame, snapshot_area, app);
            progress::render_progress_history(frame, progress_area, app);
        }
        MonitorFocus::Details => {
            context::render_selected_context(frame, snapshot_area, app);
            progress::render_progress_history(frame, progress_area, app);
            details::render_selected_details(frame, details_area, app);
        }
        MonitorFocus::Context => {
            details::render_selected_details(frame, details_area, app);
            progress::render_progress_history(frame, progress_area, app);
            context::render_selected_context(frame, snapshot_area, app);
        }
    }
}
