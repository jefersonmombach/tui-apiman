//! Rendering of the panels, dialogs, and layout. It only draws the prepared state. It reads no
//! file and changes no state.

pub mod choices;
pub mod dialog;
pub mod editor;
pub mod environment_editor;
pub mod environment;
pub mod git;
pub mod help;
pub mod hints;
pub mod layout;
pub mod log_viewer;
pub mod parts;
pub mod preferences_form;
pub mod prompt;
pub mod response;
pub mod sign_in;
pub mod status_bar;
pub mod theme;
pub mod token;
pub mod tree;

use apiman_core::i18n::I18nCatalog;
use ratatui::Frame;
use ratatui::layout::{Alignment, Rect};
use ratatui::text::Line;
use ratatui::widgets::{Clear, Paragraph, Wrap};

use crate::app::choices::Source;
use crate::app::{AppState, Focus, Overlay};
use crate::text;
use layout::{DEFAULT_TREE_WIDTH, HitTarget, LayoutCache, MIN_HEIGHT, MIN_WIDTH};
use theme::Theme;

/// Draws one frame. The cache receives the regions of the frame.
pub fn draw(
    frame: &mut Frame,
    state: &AppState,
    catalog: &I18nCatalog,
    theme: &Theme,
    cache: &mut LayoutCache,
) {
    cache.clear();
    cache.view = state.view;
    let area = frame.area();
    // The tree width comes from the workspace, and a hidden tree has the width 0.
    let tree_width = state
        .workspace
        .as_ref()
        .map_or(DEFAULT_TREE_WIDTH, |workspace| {
            if workspace.tree.visible {
                workspace.tree.width
            } else {
                0
            }
        });
    let Some(areas) = layout::split(area, tree_width) else {
        draw_small(frame, area, state, catalog, theme, cache);
        return;
    };

    let panels = [
        (areas.tree, Focus::Tree, "tui.panel.collection"),
        (areas.request, Focus::Editor, "tui.panel.request"),
        (areas.response, Focus::Response, "tui.panel.response"),
    ];
    // The Git panel takes the place of the request and response panels while it is open.
    let git_open = state.git.is_some();
    for (area, panel, title_key) in panels {
        if git_open && panel != Focus::Tree {
            continue;
        }
        let focused = state.focus == panel;
        let title = panel_title(state, catalog, panel, title_key);
        let inner = parts::window(frame, area, &title, focused, theme);
        cache.push(area, HitTarget::Panel(panel));
        if panel == Focus::Tree && state.workspace.is_none() {
            tree::draw_without_collection(frame, inner, catalog, theme);
        }
        if panel == Focus::Tree
            && let Some(workspace) = &state.workspace
        {
            tree::draw(
                frame,
                inner,
                &workspace.tree,
                workspace.collection.name(),
                state.view.tree_top,
                focused,
                &state.redactor,
                catalog,
                theme,
                cache,
            );
        }
        if panel == Focus::Editor {
            editor::draw(frame, inner, state, catalog, theme, cache);
        }
        if panel == Focus::Response {
            response::draw(frame, inner, state, catalog, theme, cache);
        }
    }
    if git_open {
        git::draw(
            frame,
            areas.request.union(areas.response),
            state,
            catalog,
            theme,
            cache,
        );
    }
    // A window covers the panels only, so the hints and the status bar are always visible.
    let main = Rect {
        height: areas.hints.y - area.y,
        ..area
    };
    draw_overlay(frame, main, state, catalog, theme, cache);
    status_bar::draw(frame, areas.status, state, catalog, theme, cache);
    hints::draw(frame, areas.hints, state, catalog, theme, cache);
}

/// Draws the message for a window below the smallest size. The help and the memory indicator stay
/// in the two last rows, and the help overlay also opens here (FR-081).
fn draw_small(
    frame: &mut Frame,
    area: Rect,
    state: &AppState,
    catalog: &I18nCatalog,
    theme: &Theme,
    cache: &mut LayoutCache,
) {
    frame.render_widget(Clear, area);
    let help = state.overlay == Some(Overlay::Help);
    let mut upper = area;
    if area.height >= 3 {
        upper.height -= 2;
        let row = |y| Rect {
            y,
            height: 1,
            ..area
        };
        if !help {
            hints::draw_help(frame, row(upper.bottom()), catalog, theme, cache);
        }
        status_bar::draw_small(frame, row(upper.bottom() + 1), state, theme);
    }
    if help {
        help::draw(frame, upper, state.help_scroll, catalog, theme, cache);
        return;
    }
    let width = MIN_WIDTH.to_string();
    let height = MIN_HEIGHT.to_string();
    let message = catalog.format(
        "tui.resize",
        &[("width", width.as_str()), ("height", height.as_str())],
    );
    frame.render_widget(
        Paragraph::new(Line::raw(message))
            .alignment(Alignment::Center)
            .wrap(Wrap { trim: true }),
        upper,
    );
}

/// The title of a panel. The request panel shows the name of the open request, and a star when
/// the request has unsaved edits (FR-013).
fn panel_title(state: &AppState, catalog: &I18nCatalog, panel: Focus, key: &str) -> String {
    if panel == Focus::Editor
        && let Some(open) = state.workspace.as_ref().and_then(|w| w.open.as_ref())
    {
        let name = text::line(&state.redactor, open.document.name(), 40);
        let star = if open.modified() { " *" } else { "" };
        return format!("{name}{star}");
    }
    catalog.get(key).to_owned()
}

/// Draws the open window over the screen, if there is one.
fn draw_overlay(
    frame: &mut Frame,
    area: Rect,
    state: &AppState,
    catalog: &I18nCatalog,
    theme: &Theme,
    cache: &mut LayoutCache,
) {
    match state.overlay {
        Some(Overlay::Confirmation) => {
            if let Some(dialog) = &state.dialog {
                dialog::draw(frame, area, dialog, catalog, theme, cache);
            }
        }
        Some(Overlay::Preferences) => {
            if let Some(draft) = &state.preferences_draft {
                preferences_form::draw(frame, area, draft, state.form_row, catalog, theme, cache);
            }
        }
        Some(Overlay::LogViewer) => {
            cache.push(area, HitTarget::ScrollArea);
            let scroll = state.log_scroll;
            cache.view.log = log_viewer::draw(frame, area, &state.logger, scroll, catalog, theme);
        }
        Some(Overlay::Help) => help::draw(frame, area, state.help_scroll, catalog, theme, cache),
        Some(Overlay::PathInput) => {
            if let Some(input) = &state.path_input {
                let title = catalog.get("tui.prompt.collection.title");
                let hint = catalog.get("tui.prompt.collection.text");
                prompt::draw(
                    frame,
                    area,
                    title,
                    hint,
                    input,
                    &state.redactor,
                    theme,
                    cache,
                );
            }
        }
        Some(Overlay::NameInput) => {
            if let Some(draft) = &state.name_draft {
                let (title, hint) = name_texts(state, draft, catalog);
                prompt::draw(
                    frame,
                    area,
                    &title,
                    &hint,
                    &draft.input,
                    &state.redactor,
                    theme,
                    cache,
                );
            }
        }
        Some(Overlay::ChoiceList) => {
            if let Some(list) = &state.choices {
                // The list of a preference is on top of its form.
                if let (Source::Preference(row), Some(draft)) =
                    (&list.source, &state.preferences_draft)
                {
                    preferences_form::draw(frame, area, draft, *row, catalog, theme, cache);
                }
                choices::draw(frame, area, state, list, catalog, theme, cache);
            }
        }
        Some(Overlay::EnvironmentSelector) => {
            let current = state
                .workspace
                .as_ref()
                .and_then(|w| w.environment.as_deref());
            environment::draw(
                frame,
                area,
                &state.environment_choices,
                state.environment_cursor,
                current,
                &state.redactor,
                catalog,
                theme,
                cache,
            );
        }
        Some(Overlay::SignIn) => {
            if let Some(attempt) = &state.sign_in {
                sign_in::draw(frame, area, state, attempt, catalog, theme, cache);
            }
        }
        None => {}
    }
}

/// The title and the hint of the name prompt. A new request also names its protocol.
fn name_texts(
    state: &AppState,
    draft: &crate::app::manage::NameDraft,
    catalog: &I18nCatalog,
) -> (String, String) {
    use crate::app::manage::NameAction;
    let title_key = match draft.action {
        NameAction::NewRequest => "tui.prompt.new_request.title",
        NameAction::NewFolder => "tui.prompt.new_folder.title",
        NameAction::NewCollection => "tui.prompt.new_collection.title",
        NameAction::Rename { .. } => "tui.prompt.rename.title",
    };
    let hint = catalog.get("tui.prompt.name.text");
    let hint = match draft.action {
        NameAction::NewRequest => {
            let label = state
                .registry
                .descriptors()
                .get(draft.protocol)
                .map_or("", |descriptor| catalog.get(descriptor.label_key()));
            format!("{}: {label}. {hint}", catalog.get("tui.label.protocol"))
        }
        NameAction::NewCollection => catalog.get("tui.prompt.new_collection.text").to_owned(),
        _ => hint.to_owned(),
    };
    (catalog.get(title_key).to_owned(), hint)
}

#[cfg(test)]
mod tests {
    use apiman_core::i18n::I18nCatalog;
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use ratatui::buffer::Buffer;
    use ratatui::style::Modifier;

    use super::*;
    use crate::preferences::Preferences;

    fn draw_at(width: u16, height: u16, state: &AppState, color: bool) -> Buffer {
        let catalog = I18nCatalog::english();
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        let mut cache = LayoutCache::default();
        terminal
            .draw(|frame| draw(frame, state, &catalog, &Theme::new(color, true), &mut cache))
            .unwrap();
        terminal.backend().buffer().clone()
    }

    fn text_of(buffer: &Buffer) -> String {
        let area = buffer.area;
        (0..area.height)
            .map(|y| {
                (0..area.width)
                    .map(|x| buffer[(x, y)].symbol().to_owned())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn the_four_areas_show_their_titles_at_80_by_24() {
        let state = AppState::new(Preferences::default());
        let buffer = draw_at(80, 24, &state, true);
        let text = text_of(&buffer);
        assert!(text.contains(" Collection "));
        assert!(text.contains(" Request "));
        assert!(text.contains(" Response "));
        assert!(text.contains("No collection"));
    }

    #[test]
    fn a_small_screen_shows_only_the_resize_message() {
        let state = AppState::new(Preferences::default());
        let buffer = draw_at(59, 24, &state, true);
        let text = text_of(&buffer);
        assert!(text.contains("too small"));
        assert!(!text.contains(" Collection "));
        assert!(text.lines().nth(22).unwrap().ends_with(" F1  Help "));
        // Two rows have no space for the help.
        let text = text_of(&draw_at(59, 2, &state, true));
        assert!(text.contains("too small") && !text.contains("F1"));
    }

    #[test]
    fn the_help_and_the_memory_use_are_visible_on_a_small_screen() {
        let mut state = AppState::new(Preferences::default());
        let megabytes = Some(12 * 1024 * 1024);
        state.memory.set(megabytes, &I18nCatalog::english());
        let text = text_of(&draw_at(20, 3, &state, true));
        let rows: Vec<&str> = text.lines().collect();
        assert!(rows[1].ends_with(" F1  Help "), "{text}");
        assert!(rows[2].ends_with(" MEM 12 MB "), "{text}");
        state.overlay = Some(Overlay::Help);
        let text = text_of(&draw_at(40, 12, &state, true));
        assert!(text.contains("╔ Help"), "{text}");
        assert!(text.ends_with(" MEM 12 MB "), "{text}");
    }

    #[test]
    fn the_focused_panel_has_a_double_border_and_a_bold_title() {
        let mut state = AppState::new(Preferences::default());
        state.focus = Focus::Response;
        let buffer = draw_at(80, 24, &state, false);
        let text = text_of(&buffer);
        // The double border uses the characters of the double box drawing set.
        assert!(text.contains('║') || text.contains('═'));
        let title_cell = find_cell(&buffer, "Response");
        assert!(buffer[title_cell].modifier.contains(Modifier::BOLD));
        let other = find_cell(&buffer, "Request");
        assert!(!buffer[other].modifier.contains(Modifier::BOLD));
    }

    #[test]
    fn the_tls_warning_is_visible_without_color() {
        let mut state = AppState::new(Preferences::default());
        state.tls_check_off = true;
        let buffer = draw_at(80, 24, &state, false);
        assert!(text_of(&buffer).contains("TLS CHECK OFF"));
        let cell = find_cell(&buffer, "TLS");
        assert!(buffer[cell].modifier.contains(Modifier::BOLD));
    }

    #[test]
    fn a_dialog_shows_its_choices_with_the_first_selected() {
        let mut state = AppState::new(Preferences::default());
        state.dialog = Some(crate::app::Dialog::new(
            crate::app::DialogKind::UnsavedEdits,
        ));
        state.overlay = Some(Overlay::Confirmation);
        let buffer = draw_at(80, 24, &state, true);
        let text = text_of(&buffer);
        assert!(text.contains("Unsaved edits"));
        assert!(text.contains("Discard"));
        let save = find_cell(&buffer, "Save");
        assert_eq!(
            buffer[save].bg,
            Theme::new(true, true).selected().bg.unwrap()
        );
        let buffer = draw_at(80, 24, &state, false);
        assert!(buffer[save].modifier.contains(Modifier::REVERSED));
    }

    #[test]
    fn the_log_viewer_shows_the_newest_entries_sanitized() {
        let mut state = AppState::new(Preferences::default());
        let redactor = apiman_core::redact::Redactor::new(
            std::iter::empty::<&str>(),
            std::iter::empty::<&str>(),
            std::iter::empty::<&str>(),
        );
        state.logger.record(
            "workspace_started",
            &[("version", "1\u{1b}[31m".to_owned())],
            &redactor,
        );
        state.overlay = Some(Overlay::LogViewer);
        let buffer = draw_at(80, 24, &state, true);
        let text = text_of(&buffer);
        assert!(text.contains("workspace_started"));
        assert!(!text.contains('\u{1b}'));
    }

    #[test]
    fn the_preferences_form_shows_each_row_and_marks_the_focused_one() {
        let mut state = AppState::new(Preferences::default());
        state.preferences_draft = Some(Preferences::default());
        state.overlay = Some(Overlay::Preferences);
        state.form_row = 1;
        let buffer = draw_at(80, 24, &state, true);
        let text = text_of(&buffer);
        assert!(text.contains("Clipboard"));
        assert!(text.contains("10 MiB"));
        let clipboard = find_cell(&buffer, "Clipboard");
        assert_eq!(
            buffer[clipboard].bg,
            Theme::new(true, true).selected().bg.unwrap()
        );
        let buffer = draw_at(80, 24, &state, false);
        assert!(buffer[clipboard].modifier.contains(Modifier::REVERSED));
    }

    fn find_cell(buffer: &Buffer, word: &str) -> (u16, u16) {
        let area = buffer.area;
        for y in 0..area.height {
            let row: String = (0..area.width)
                .map(|x| buffer[(x, y)].symbol().to_owned())
                .collect();
            if let Some(index) = row.find(word) {
                return (index as u16, y);
            }
        }
        panic!("{word} not found");
    }

    fn workspace_state(files: &[(&str, &str)]) -> (tempfile::TempDir, AppState) {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("opencollection.yml"), "info:\n  name: S\n").unwrap();
        for (path, text) in files {
            std::fs::write(dir.path().join(path), text).unwrap();
        }
        let collection = apiman_core::collection::Collection::scan(
            dir.path(),
            &apiman_core::collection::PathAccess::default(),
        )
        .unwrap();
        let mut state = AppState::new(Preferences::default());
        state.workspace = Some(crate::app::Workspace::new(
            std::sync::Arc::new(collection),
            None,
        ));
        (dir, state)
    }

    #[test]
    fn an_empty_collection_shows_its_notice() {
        let (_dir, state) = workspace_state(&[]);
        let buffer = draw_at(80, 24, &state, false);
        // The panel is narrow, so the notice wraps. Its first words stay on one row.
        assert!(text_of(&buffer).contains("This collection"));
    }

    #[test]
    fn a_hidden_tree_gives_its_columns_to_the_editor() {
        let (_dir, mut state) = workspace_state(&[]);
        let shown = text_of(&draw_at(80, 24, &state, false));
        assert!(shown.contains(" Collection "));
        state.workspace.as_mut().unwrap().tree.visible = false;
        let hidden = text_of(&draw_at(80, 24, &state, false));
        assert!(!hidden.contains(" Collection "));
        assert!(hidden.contains(" Request "));
    }
}
