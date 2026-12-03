mod context;
mod progress;
mod summary;

use super::common;
use crate::manager::App;
use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect, Spacing},
};

pub(super) fn draw(frame: &mut Frame<'_>, area: Rect, app: &App) {
    let [main_area, context_area] = Layout::vertical([Constraint::Fill(1), Constraint::Length(16)])
        .spacing(Spacing::Overlap(1))
        .areas(area);
    let [summary_area, progress_area] =
        Layout::vertical([Constraint::Length(4), Constraint::Fill(1)])
            .spacing(Spacing::Overlap(1))
            .areas(main_area);

    summary::render_monitor_summary(frame, summary_area, app);
    progress::render_progress_history(frame, progress_area, app);
    context::render_current_context(frame, context_area, app);
}
