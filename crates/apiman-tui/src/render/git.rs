//! The Git panel. It replaces the request and response panels while it is open (FR-035). It only
//! draws the state of `GitPanel`: the file list in groups, the diff of the selected file, the
//! commit message, and the last notice.

use apiman_core::i18n::I18nCatalog;
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::Modifier;
use ratatui::text::Line;
use ratatui::widgets::{Paragraph, Wrap};

use super::layout::{HitTarget, LayoutCache};
use super::parts;
use super::theme::{Theme, Tone};
use crate::app::git::{Availability, GitPanel, Group, action_running};
use crate::app::{AppState, window_start};
use crate::text;

/// The rows of the footer: the notice, the message label, and two message rows.
const FOOTER_ROWS: u16 = 4;

/// Draws the panel in `area`, which is the space of the request and response panels.
pub fn draw(
    frame: &mut Frame,
    area: Rect,
    state: &AppState,
    catalog: &I18nCatalog,
    theme: &Theme,
    cache: &mut LayoutCache,
) {
    let Some(panel) = state.git.as_ref() else {
        return;
    };
    let focused = state.focus == crate::app::Focus::Git;
    let inner = parts::window(frame, area, catalog.get("tui.git.title"), focused, theme);
    cache.push(area, HitTarget::Panel(crate::app::Focus::Git));
    if inner.height <= FOOTER_ROWS {
        return;
    }
    let [body, footer] =
        Layout::vertical([Constraint::Min(1), Constraint::Length(FOOTER_ROWS)]).areas(inner);
    match panel.availability {
        Availability::Unknown => {
            draw_message(frame, body, catalog.get("tui.git.checking").to_owned())
        }
        Availability::NoRepository => draw_message(
            frame,
            body,
            catalog.get("tui.git.not_repository").to_owned(),
        ),
        Availability::NoGit => draw_message(frame, body, catalog.get("tui.git.no_git").to_owned()),
        Availability::Ready => {
            let [list, diff] =
                Layout::horizontal([Constraint::Percentage(40), Constraint::Min(1)]).areas(body);
            draw_list(frame, list, state, panel, catalog, theme, cache);
            cache.push(diff, HitTarget::GitDiff);
            cache.view.diff = usize::from(diff.height);
            cache.view.diff_width = usize::from(diff.width);
            draw_diff(frame, diff, state, panel, catalog, theme);
        }
    }
    cache.push(footer, HitTarget::GitMessage);
    draw_footer(frame, footer, state, panel, catalog, theme);
}

fn draw_message(frame: &mut Frame, area: Rect, text: String) {
    frame.render_widget(Paragraph::new(text).wrap(Wrap { trim: true }), area);
}

/// The branch line, the groups with their files, and the selection. A file row is a hit target,
/// so a click selects it.
fn draw_list(
    frame: &mut Frame,
    area: Rect,
    state: &AppState,
    panel: &GitPanel,
    catalog: &I18nCatalog,
    theme: &Theme,
    cache: &mut LayoutCache,
) {
    let redactor = &state.redactor;
    let width = usize::from(area.width);
    let mut lines: Vec<(Line<'static>, Option<usize>)> = Vec::new();
    let branch = match panel
        .status
        .as_ref()
        .and_then(|status| status.branch.clone())
    {
        Some(name) => catalog.format("tui.git.branch", &[("branch", name.as_str())]),
        None => catalog.get("tui.git.no_branch").to_owned(),
    };
    lines.push((
        Line::styled(
            text::line(redactor, &branch, width),
            theme.tone(Tone::Name).add_modifier(Modifier::BOLD),
        ),
        None,
    ));
    let entries = panel.entries();
    if entries.is_empty() {
        lines.push((Line::raw(catalog.get("tui.git.no_files").to_owned()), None));
    }
    let mut current: Option<Group> = None;
    for (index, entry) in entries.iter().enumerate() {
        if current != Some(entry.group) {
            current = Some(entry.group);
            let (key, tone) = match entry.group {
                Group::Conflicted => ("tui.git.group_conflicted", Tone::Bad),
                Group::Staged => ("tui.git.group_staged", Tone::Good),
                Group::Unstaged => ("tui.git.group_unstaged", Tone::Warn),
                Group::Untracked => ("tui.git.group_untracked", Tone::Info),
            };
            let style = theme.tone(tone).add_modifier(Modifier::BOLD);
            lines.push((Line::styled(catalog.get(key).to_owned(), style), None));
        }
        let path = entry.path.display().to_string();
        let mut label = text::line(redactor, &path, width.saturating_sub(4));
        if let Some(old) = &entry.renamed_from {
            label = format!(
                "{label} ← {}",
                text::line(redactor, &old.display().to_string(), width / 3)
            );
        }
        let marker = if index == panel.selected { "> " } else { "  " };
        let line = Line::raw(text::fit(&format!("{marker}{label}"), width));
        lines.push((line, Some(index)));
    }
    frame.buffer_mut().set_style(area, theme.paper());
    // The list scrolls so that the selected file stays visible.
    let height = usize::from(area.height);
    let selected_line = lines
        .iter()
        .position(|(_, index)| *index == Some(panel.selected))
        .unwrap_or(0);
    let top = window_start(selected_line, state.view.git_top, lines.len(), height);
    cache.view.git_top = top;
    for (row, (line, index)) in lines.into_iter().skip(top).take(height).enumerate() {
        let rect = Rect::new(area.x, area.y + row as u16, area.width, 1);
        if index == Some(panel.selected) {
            let focused = state.focus == crate::app::Focus::Git;
            frame.buffer_mut().set_style(rect, theme.selection(focused));
        }
        frame.render_widget(Paragraph::new(line), rect);
        if let Some(index) = index {
            cache.push(rect, HitTarget::GitFile(index));
        }
    }
}

/// The diff of the selected file. A conflicted file has no diff, and a diff is shown with its
/// secrets masked and its control characters escaped.
fn draw_diff(
    frame: &mut Frame,
    area: Rect,
    state: &AppState,
    panel: &GitPanel,
    catalog: &I18nCatalog,
    theme: &Theme,
) {
    let conflicted = panel
        .selected_entry()
        .is_some_and(|entry| entry.group == Group::Conflicted);
    let width = usize::from(area.width);
    frame.buffer_mut().set_style(area, theme.canvas());
    let rows: Vec<String> = if conflicted {
        draw_message(frame, area, catalog.get("tui.git.conflict_diff").to_owned());
        return;
    } else if let Some(diff) = &panel.diff {
        diff.lines()
            .skip(panel.diff_top)
            .take(usize::from(area.height))
            .map(|row| {
                // The mask comes before the move, so a part of a secret never shows.
                let end = panel.diff_left + width;
                parts::text_row(&panel.diff_redactor, row, 0..row.len(), end)
            })
            .collect()
    } else if let Some(action) = &state.git_action {
        vec![catalog.format("tui.git.running", &[("command", action.name)])]
    } else {
        vec![catalog.get("tui.git.no_diff").to_owned()]
    };
    let lines: Vec<Line<'static>> = rows
        .iter()
        .map(|row| parts::diff_line(row, panel.diff_left, theme))
        .collect();
    frame.render_widget(Paragraph::new(lines), area);
}

/// The commit message, the last notice, and the key hint.
fn draw_footer(
    frame: &mut Frame,
    area: Rect,
    state: &AppState,
    panel: &GitPanel,
    catalog: &I18nCatalog,
    theme: &Theme,
) {
    let width = usize::from(area.width);
    let notice = match &panel.notice {
        _ if action_running(state) => {
            let name = state.git_action.as_ref().map_or("", |action| action.name);
            catalog.format("tui.git.running", &[("command", name)])
        }
        Some(message) => text::line(&state.redactor, &message.translate(catalog), width),
        None => String::new(),
    };
    let label = catalog.get("tui.git.message").to_owned();
    let message = panel.message.text();
    let message_lines: Vec<String> = if message.is_empty() {
        vec![catalog.get("tui.git.message_empty").to_owned()]
    } else {
        message
            .lines()
            .take(2)
            .map(|row| text::line(&state.redactor, row, width))
            .collect()
    };
    let mut lines = vec![
        Line::raw(notice),
        Line::styled(label, theme.body().add_modifier(Modifier::BOLD)),
    ];
    let field = Rect {
        y: area.y.saturating_add(2),
        height: 2,
        ..area
    };
    let field = field.intersection(area);
    if panel.editing {
        frame.buffer_mut().set_style(field, theme.editing());
        lines.push(parts::input_line(
            &panel.message,
            &state.redactor,
            width,
            theme,
        ));
    } else {
        frame.buffer_mut().set_style(field, theme.paper());
        lines.extend(message_lines.into_iter().map(Line::raw));
    }
    frame.render_widget(Paragraph::new(lines), area);
}
