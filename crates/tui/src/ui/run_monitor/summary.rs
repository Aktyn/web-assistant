use ratatui::{
    Frame,
    layout::{HorizontalAlignment, Rect},
    text::{Line, Span, Text},
    widgets::{Block, Borders, Padding, Paragraph},
};

use super::common;
use crate::{manager::App, ui};

pub(super) fn render_monitor_summary(frame: &mut Frame<'_>, area: Rect, app: &App) {
    let palette = ui::palette();
    let run_state = app.run.as_ref();
    let selected_workflow = app
        .workflows
        .get(app.workflow_selected)
        .map_or("None".to_string(), |workflow| workflow.name().to_string());
    let title = run_state.map_or("No workflow run", |run| run.name.as_str());
    let state = run_state.map_or("Idle", |run| run.state.as_str());
    let current = run_state.map_or("Run a selected workflow with r.", |run| {
        run.error.as_deref().unwrap_or(&run.current_step)
    });
    let summary_width = area.width.saturating_sub(2);
    let title = common::truncate_to_width(title, summary_width);
    let selected_workflow_width = summary_width.saturating_sub(
        u16::try_from("Selected: ".chars().count() + state.chars().count() + 2).unwrap_or(u16::MAX),
    );

    frame.render_widget(
        Paragraph::new(Text::from(vec![
            Line::from(vec![
                Span::styled("Selected: ", palette.muted_foreground),
                Span::styled(
                    common::truncate_to_width(&selected_workflow, selected_workflow_width),
                    palette.style.fg(palette.accent).bold(),
                ),
                Span::raw("  "),
                Span::styled(state, palette.style.fg(palette.accent).bold()),
            ]),
            Line::from(Span::styled(
                common::truncate_to_width(current, summary_width),
                if run_state.is_some_and(|run| run.error.is_some()) {
                    palette.error_foreground
                } else {
                    palette.foreground
                },
            )),
        ]))
        .block(
            Block::new()
                .borders(Borders::TOP | Borders::BOTTOM)
                .title(format!(" Run progress · {title} "))
                .title_style(palette.style.fg(palette.muted_foreground).dim())
                .title_alignment(HorizontalAlignment::Center)
                .padding(Padding::horizontal(1))
                .style(palette.style)
                .border_style(palette.separator_style),
        ),
        area,
    );
}
