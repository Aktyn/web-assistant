use super::theme::{ACCENT, BORDER};
use crate::manager::App;
use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    style::{Color, Style},
    text::{Line, Span, Text},
    widgets::{Block, Paragraph, Wrap},
};

pub(super) fn draw(frame: &mut Frame<'_>, area: Rect, app: &App) {
    let [top, bottom] =
        Layout::vertical([Constraint::Percentage(42), Constraint::Percentage(58)]).areas(area);
    let run = app.run.as_ref();
    let selected_workflow = app
        .workflows
        .get(app.workflow_selected)
        .map_or("None".to_string(), |workflow| workflow.name().to_string());
    let (title, state, current, error) = run.map_or(
        (
            "No workflow run",
            "Idle",
            "Run a selected workflow with r.",
            "",
        ),
        |run| {
            (
                run.name.as_str(),
                run.state.as_str(),
                run.current_step.as_str(),
                run.error.as_deref().unwrap_or(""),
            )
        },
    );
    let mut progress = vec![
        Line::from(Span::styled(title, Style::default().fg(ACCENT).bold())),
        Line::from(format!("Selected workflow: {selected_workflow}")),
        Line::from(format!("State: {state}")),
        Line::from(current),
    ];
    if !error.is_empty() {
        progress.push(Line::from(Span::styled(
            format!("Error: {error}"),
            Style::default().fg(Color::Red),
        )));
    }
    if let Some(run) = run {
        progress.extend(
            run.events
                .iter()
                .rev()
                .take(6)
                .rev()
                .map(|event| Line::from(event.as_str())),
        );
    }
    frame.render_widget(
        Paragraph::new(Text::from(progress))
            .block(
                Block::bordered()
                    .title(" Run progress ")
                    .border_style(Style::default().fg(BORDER)),
            )
            .wrap(Wrap { trim: false }),
        top,
    );

    let context = run.map_or_else(
        || "Context appears here as the workflow runs.".to_string(),
        |run| serde_json::to_string_pretty(&run.context).unwrap_or_else(|_| "{}".to_string()),
    );
    frame.render_widget(
        Paragraph::new(context)
            .block(
                Block::bordered()
                    .title(" Current context ")
                    .border_style(Style::default().fg(BORDER)),
            )
            .wrap(Wrap { trim: false })
            .scroll((app.context_scroll, 0)),
        bottom,
    );
}
