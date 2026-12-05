mod common;
mod config_screen;
mod external_files;
mod overlay;
mod palette;
mod run_monitor;
mod workflow_list;

use crate::manager::{App, Screen};
use crate::ui;
use ratatui::layout::{HorizontalAlignment, Spacing};
use ratatui::symbols::merge::MergeStrategy;
use ratatui::widgets::Padding;
use ratatui::{
    Frame,
    layout::{Alignment, Constraint, Direction, Layout, Rect},
    style::Modifier,
    text::{Line, Span, Text},
    widgets::{Block, Borders, Paragraph, Tabs},
};

pub(crate) use palette::{get as palette, init as init_palette};

pub(super) fn draw(frame: &mut Frame<'_>, app: &mut App) {
    if terminal_is_too_small(frame.area()) {
        draw_resize_warning(frame);
        return;
    }

    let [header_area, body_area, footer_area] = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(4),
            Constraint::Min(6),
            Constraint::Length(4),
        ])
        .spacing(Spacing::Overlap(1))
        .areas(frame.area());

    draw_header(frame, header_area, app);
    draw_footer(frame, footer_area, app);
    match app.screen {
        Screen::Workflows => workflow_list::draw(frame, body_area, app),
        Screen::Files => external_files::draw(frame, body_area, app),
        Screen::Monitor => run_monitor::draw(frame, body_area, app),
        Screen::Config => config_screen::draw(frame, body_area, app),
    }

    if let Some(dialog) = &app.dialog {
        overlay::draw_dialog(frame, dialog);
    } else if let Some(open_file) = app.open_file.as_mut() {
        overlay::draw_file_editor(frame, open_file);
    }
}

fn terminal_is_too_small(area: Rect) -> bool {
    area.width < 80 || area.height < 24
}

fn draw_header(frame: &mut Frame<'_>, area: Rect, app: &App) {
    let selected_tab = match app.screen {
        Screen::Workflows => 0,
        Screen::Files => 1,
        Screen::Monitor => 2,
        Screen::Config => 3,
    };
    let palette = ui::palette();
    frame.render_widget(
        Tabs::new(["Workflows [w]", "Files [f]", "Monitor [m]", "Config [g]"])
            .select(selected_tab)
            .divider(" | ")
            .block(
                Block::new()
                    .padding(Padding::new(1, 1, 1, 1))
                    .merge_borders(MergeStrategy::Exact)
                    .border_style(palette.separator_style),
            )
            .highlight_style(
                palette
                    .style
                    .fg(palette.accent)
                    .add_modifier(Modifier::BOLD),
            )
            .style(palette.style.fg(palette.muted_foreground)),
        area,
    );
}

fn draw_footer(frame: &mut Frame<'_>, area: Rect, app: &App) {
    let mut first_line = Vec::new();
    let mut second_line = Vec::new();

    match app.screen {
        Screen::Workflows if app.workflow_editing => {
            let has_rows = !app.tree_rows().is_empty();
            push_hint(&mut first_line, "↑↓", "select", has_rows);
            push_hint(&mut first_line, "e", "edit field", has_rows);
            push_hint(&mut first_line, "a", "add", has_rows);
            push_hint(&mut first_line, "d", "null", has_rows);
            push_hint(&mut first_line, "t", "type", has_rows);
            push_hint(
                &mut first_line,
                "c",
                app.selected_collapse_action(),
                app.can_toggle_selected_collapse(),
            );
            push_hint(&mut second_line, "u", "undo", !app.workflow_undo.is_empty());
            push_hint(
                &mut second_line,
                "Alt+↑",
                "move",
                app.can_move_selected_item(-1),
            );
            push_hint(
                &mut second_line,
                "Alt+↓",
                "move",
                app.can_move_selected_item(1),
            );
            push_hint(&mut second_line, "Ctrl+S", "save", true);
            push_hint(&mut second_line, "R", "reset", app.can_reset_workflow());
            push_hint(&mut second_line, "Esc", "exit", true);
        }
        Screen::Workflows => {
            let selected = app.workflows.get(app.workflow_selected);
            let is_valid =
                selected.is_some_and(|entry| entry.document.is_some() && entry.error.is_none());

            push_hint(&mut first_line, "↑↓", "select", !app.workflows.is_empty());
            push_hint(&mut first_line, "n", "new", true);
            push_hint(&mut first_line, "e", "edit", is_valid);
            push_hint(&mut first_line, "d", "delete", selected.is_some());
            push_hint(&mut second_line, "s", "save", selected.is_some());
            push_hint(&mut second_line, "r", "run", is_valid);
            push_hint(&mut second_line, "q", "quit", true);
        }
        Screen::Files if app.open_file.is_some() => {
            push_hint(&mut first_line, "Type", "edit", true);
            push_hint(&mut first_line, "Enter", "newline", true);
            push_hint(&mut first_line, "Ctrl+S", "save", true);
            push_hint(&mut first_line, "Esc", "close", true);
        }
        Screen::Files => {
            push_hint(&mut first_line, "↑↓", "select", !app.files.is_empty());
            push_hint(&mut first_line, "e", "edit", !app.files.is_empty());
            push_hint(&mut first_line, "n", "new file", true);
            push_hint(&mut first_line, "d", "delete", !app.files.is_empty());
            push_hint(&mut first_line, "q", "quit", true);
        }
        Screen::Monitor => push_monitor_hints(&mut first_line, app),
        Screen::Config => push_config_hints(&mut first_line, &mut second_line, app),
    }

    let palette = ui::palette();
    frame.render_widget(
        Paragraph::new(Text::from(vec![
            Line::from(first_line),
            Line::from(second_line),
            Line::from(Span::styled(
                app.status.as_str(),
                if app.status_is_error {
                    palette.error_foreground
                } else {
                    palette.accent
                },
            )),
        ]))
        .style(palette.background_style)
        .block(
            Block::new()
                .merge_borders(MergeStrategy::Exact)
                .borders(Borders::TOP)
                .border_style(palette.separator_style),
        ),
        area,
    );
}

fn push_config_hints(
    first_line: &mut Vec<Span<'static>>,
    second_line: &mut Vec<Span<'static>>,
    app: &App,
) {
    let has_rows = !app.config_rows().is_empty();
    push_hint(first_line, "↑↓", "select", has_rows);
    push_hint(first_line, "e", "edit", has_rows);
    push_hint(first_line, "a", "enable section", has_rows);
    push_hint(first_line, "d", "reset field", has_rows);
    push_hint(
        first_line,
        "c",
        "collapse",
        app.can_toggle_config_collapse(),
    );
    push_hint(first_line, "q", "quit", true);
    push_hint(second_line, "u", "undo", !app.config_undo.is_empty());
    push_hint(second_line, "Ctrl+S", "save", true);
    push_hint(second_line, "J", "raw JSONC", true);
    push_hint(
        second_line,
        "i",
        "initialize",
        !app.config_exists && !app.config_is_dirty(),
    );
    push_hint(second_line, "R", "reset defaults", app.can_reset_config());
}

fn push_monitor_hints(hints: &mut Vec<Span<'static>>, app: &App) {
    let running = app
        .run
        .as_ref()
        .is_some_and(|run| matches!(run.state.as_str(), "Running" | "Stopping…"));
    push_hint(
        hints,
        "r",
        "run selected",
        !running && !app.workflows.is_empty(),
    );
    push_hint(hints, "x", "stop", running);
    push_hint(hints, "c", "collapse", app.can_toggle_progress_collapse());
    push_hint(hints, "Tab", "focus pane", true);
    push_hint(hints, "↑↓", "select/scroll", true);
    push_hint(hints, "q", "quit", true);
}

fn push_hint(hints: &mut Vec<Span<'static>>, key: &str, action: &str, enabled: bool) {
    if !hints.is_empty() {
        hints.push(Span::raw("  "));
    }
    let palette = ui::palette();
    hints.push(Span::styled(
        key.to_string(),
        if enabled {
            palette.style.fg(palette.accent).bold()
        } else {
            palette.style.fg(palette.disabled).bold().dim()
        },
    ));
    hints.push(Span::styled(
        format!(" {action}"),
        if enabled {
            palette.style.fg(palette.foreground).dim()
        } else {
            palette.style.fg(palette.disabled).dim()
        },
    ));
}

fn draw_resize_warning(frame: &mut Frame<'_>) {
    let palette = ui::palette();
    let area = frame.area();
    let padding_x = 2;
    let padding_y = 1;

    frame.buffer_mut().set_style(area, palette.style);

    let [_, warning_area, _] = Layout::vertical([
        Constraint::Fill(1),
        Constraint::Length(5 + padding_y * 2),
        Constraint::Fill(1),
    ])
    .areas(area);

    let paragraph = Paragraph::new(Text::from(vec![
        Line::from(Span::styled(
            "Terminal window is too small",
            palette.style.fg(palette.accent).bold(),
        )),
        Line::from("Resize to at least 80 columns × 24 rows to use the workflow TUI."),
        Line::from(format!("Current size: {}x{}", area.width, area.height)),
    ]))
    .alignment(Alignment::Center)
    .block(
        Block::bordered()
            .merge_borders(MergeStrategy::Exact)
            .title(" Resize required ")
            .title_alignment(HorizontalAlignment::Center)
            .border_style(palette.separator_style)
            .padding(Padding::vertical(padding_y))
            .style(palette.style),
    );
    let line_width = paragraph.line_width();

    frame.render_widget(
        paragraph,
        warning_area.centered_horizontally(Constraint::Length(
            u16::try_from(line_width + padding_x * 2).unwrap_or(u16::MAX),
        )),
    );
}

#[cfg(test)]
mod tests {
    use super::{common::truncate_to_width, draw_resize_warning, terminal_is_too_small};
    use ratatui::{Terminal, backend::TestBackend, layout::Rect};
    use serde_json::json;

    #[test]
    fn terminal_size_warning_is_shown_below_minimum_dimensions() -> anyhow::Result<()> {
        assert!(terminal_is_too_small(Rect::new(0, 0, 79, 24)));
        assert!(terminal_is_too_small(Rect::new(0, 0, 80, 23)));
        assert!(!terminal_is_too_small(Rect::new(0, 0, 80, 24)));

        let mut terminal = Terminal::new(TestBackend::new(60, 20))?;
        terminal.draw(draw_resize_warning)?;
        let rendered = terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(ratatui::buffer::Cell::symbol)
            .collect::<String>();
        assert!(rendered.contains("Terminal window is too small"));
        Ok(())
    }

    #[test]
    fn long_read_only_text_is_truncated_to_available_character_width() {
        assert_eq!(truncate_to_width("short", 8), "short");
        assert_eq!(
            truncate_to_width("a".repeat(40).as_str(), 12),
            "aaaaaaaaaaa…"
        );
        assert_eq!(truncate_to_width("😀".repeat(10).as_str(), 5), "😀😀😀😀…");
        assert_eq!(truncate_to_width("too long", 0), "");
    }

    #[test]
    fn long_multiline_workflow_preview_stays_within_its_line_width() {
        let rows = crate::tree::flatten(&json!({
            "description": format!("{}\nsecond line", "long value ".repeat(20))
        }));
        let preview = &rows
            .iter()
            .find(|row| row.path.len() == 1 && row.path[0] == "description")
            .expect("Description should appear in the workflow tree")
            .preview;

        assert!(preview.contains(" ↵ "));
        let rendered = truncate_to_width(preview, 24);
        assert_eq!(rendered.chars().count(), 24);
        assert!(!rendered.contains('\n'));
    }
}
