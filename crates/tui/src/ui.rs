mod external_files;
mod overlay;
mod run_monitor;
mod theme;
mod workflow_list;

use crate::manager::{App, Screen};
use ratatui::{
    Frame,
    layout::{Alignment, Constraint, Direction, Layout, Rect},
    style::Style,
    text::{Line, Span, Text},
    widgets::{Block, Borders, Paragraph},
};
use theme::{ACCENT, BORDER, MUTED};

pub(super) fn draw(frame: &mut Frame<'_>, app: &App) {
    let [header, body, footer] = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3),
            Constraint::Min(6),
            Constraint::Length(3),
        ])
        .areas(frame.area());

    draw_header(frame, header, app);
    match app.screen {
        Screen::Workflows => workflow_list::draw(frame, body, app),
        Screen::Files => external_files::draw(frame, body, app),
        Screen::Monitor => run_monitor::draw(frame, body, app),
    }
    draw_footer(frame, footer, app);

    if let Some(dialog) = &app.dialog {
        overlay::draw_dialog(frame, dialog);
    } else if let Some(open_file) = &app.open_file {
        overlay::draw_file_editor(frame, open_file);
    }
}

fn draw_header(frame: &mut Frame<'_>, area: Rect, app: &App) {
    frame.render_widget(
        Block::bordered().border_style(Style::default().fg(BORDER)),
        area,
    );
    let [title, tabs] = Layout::horizontal([Constraint::Fill(1), Constraint::Length(33)])
        .areas(area.inner(ratatui::layout::Margin::new(1, 0)));
    frame.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled(" Workflow Studio ", Style::default().fg(ACCENT).bold()),
            Span::styled("· ", Style::default().fg(MUTED)),
            Span::raw(app.config.workflows_directory.display().to_string()),
        ])),
        title,
    );
    let tab = match app.screen {
        Screen::Workflows => "[W] Workflows",
        Screen::Files => "[F] Files",
        Screen::Monitor => "[R] Run monitor",
    };
    frame.render_widget(
        Paragraph::new(tab)
            .alignment(Alignment::Right)
            .style(Style::default().fg(ACCENT))
            .block(Block::default()),
        tabs,
    );
}

fn draw_footer(frame: &mut Frame<'_>, area: Rect, app: &App) {
    let hints = match app.screen {
        Screen::Workflows if app.workflow_editing => {
            "↑↓ select  e edit  a add  d null/remove item  t variant  u undo  Ctrl+S save  Esc done  q quit"
        }
        Screen::Workflows => {
            "↑↓ select  n new  e edit  d delete  s save  f files  r run  m monitor  q quit"
        }
        Screen::Files if app.open_file.is_some() => {
            "Type to edit  Enter newline  Ctrl+S save  Esc close  ↑↓ move  q quit"
        }
        Screen::Files => "↑↓ select  e edit  n new file  d delete  w workflows  q quit",
        Screen::Monitor => {
            "w workflows  f files  r run selected  x stop  ↑↓ context scroll  q quit"
        }
    };
    frame.render_widget(
        Paragraph::new(Text::from(vec![
            Line::from(Span::styled(hints, Style::default().fg(MUTED))),
            Line::from(Span::styled(
                app.status.as_str(),
                Style::default().fg(if app.status_is_error {
                    ratatui::style::Color::Red
                } else {
                    ACCENT
                }),
            )),
        ]))
        .block(
            Block::bordered()
                .borders(Borders::ALL)
                .border_style(Style::default().fg(BORDER)),
        ),
        area,
    );
}
