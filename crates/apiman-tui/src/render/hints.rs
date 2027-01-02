//! The key hints above the status bar (FR-115). They show the most useful keys of the place where
//! the user is. The keys come from the key table, so a hint cannot show a wrong key. A click on
//! a hint does its action.

use apiman_core::i18n::I18nCatalog;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use unicode_width::UnicodeWidthStr;

use super::layout::{HitTarget, LayoutCache};
use super::theme::Theme;
use crate::app::{AppState, Focus, Overlay, TokenButton, token};
use crate::input::keys::{BINDINGS, Binding, Command, label};
use crate::text;

/// A command and the translation key of its short name.
pub type Hint = (Command, &'static str);

const HELP: Hint = (Command::OpenHelp, "tui.hint.help");
const CANCEL: Hint = (Command::CloseOverlay, "tui.hint.cancel");
const CLOSE: Hint = (Command::CloseOverlay, "tui.hint.close");
const DONE: Hint = (Command::CloseOverlay, "tui.hint.done");
const PANEL: Hint = (Command::NextPanel, "tui.hint.next_panel");
const QUIT: Hint = (Command::Quit, "tui.hint.quit");
const SEND: Hint = (Command::Send, "tui.hint.send");
const STOP: Hint = (Command::CancelRun, "tui.hint.stop");

/// The hints of the current place, with the most important one first.
pub fn hints(state: &AppState) -> &'static [Hint] {
    if let Some(overlay) = state.overlay {
        return match overlay {
            Overlay::Help => &[(Command::HelpMove(1), "tui.hint.scroll"), CLOSE],
            Overlay::LogViewer => &[(Command::HelpMove(-1), "tui.hint.scroll"), CLOSE],
            Overlay::Preferences => &[
                (Command::FormChange, "tui.hint.change"),
                (Command::FormSave, "tui.hint.save"),
                CANCEL,
            ],
            Overlay::PathInput | Overlay::NameInput => {
                &[(Command::TextConfirm, "tui.hint.confirm"), CANCEL]
            }
            Overlay::Confirmation => &[
                (Command::DialogNext, "tui.hint.next_choice"),
                (Command::DialogConfirm, "tui.hint.confirm"),
                CANCEL,
            ],
            Overlay::SignIn => &[
                (Command::SignInConfirm, "tui.hint.confirm"),
                (Command::SignInCopy, "tui.hint.copy"),
                (Command::SignInCancel, "tui.hint.cancel"),
                STOP,
            ],
            Overlay::ChoiceList | Overlay::EnvironmentSelector => {
                &[(Command::DialogConfirm, "tui.hint.select"), CANCEL]
            }
        };
    }
    if state.git.as_ref().is_some_and(|panel| panel.editing) {
        return &[(Command::GitCommit, "tui.hint.commit"), DONE];
    }
    if state
        .response
        .as_ref()
        .is_some_and(|view| view.search_input.is_some())
    {
        return &[(Command::TextConfirm, "tui.hint.search"), CANCEL];
    }
    let Some(workspace) = &state.workspace else {
        return &[
            (Command::OpenCollection, "tui.hint.open_collection"),
            (Command::NewCollection, "tui.hint.new_collection"),
            (Command::OpenPreferences, "tui.hint.preferences"),
            QUIT,
        ];
    };
    if workspace.tree.find.is_some()
        || workspace
            .open
            .as_ref()
            .is_some_and(|open| open.input.is_some())
    {
        return &[DONE];
    }
    if state.run.is_some() || state.token.active.is_some() {
        return &[STOP, PANEL];
    }
    match state.focus {
        // A folder that is not a collection yet: its key comes first.
        Focus::Tree if !workspace.collection.has_file() => &[
            (Command::TreeActivate, "tui.hint.open"),
            (Command::NewCollection, "tui.hint.new_collection"),
            (Command::NewRequest, "tui.hint.new_request"),
            SEND,
            (Command::NewFolder, "tui.hint.new_folder"),
            (Command::Run, "tui.hint.run"),
            PANEL,
            QUIT,
        ],
        Focus::Tree => &[
            (Command::TreeActivate, "tui.hint.open"),
            (Command::NewRequest, "tui.hint.new_request"),
            (Command::NewFolder, "tui.hint.new_folder"),
            SEND,
            (Command::Run, "tui.hint.run"),
            (Command::TreeFind, "tui.hint.find"),
            (Command::RenameItem, "tui.hint.rename"),
            (Command::DeleteItem, "tui.hint.delete"),
            (Command::FolderSettings, "tui.hint.folder_settings"),
            (Command::CollectionSettings, "tui.hint.collection_settings"),
            (Command::NewCollection, "tui.hint.new_collection"),
            PANEL,
            QUIT,
        ],
        Focus::Editor if token::on_tab(state) => &[
            (Command::EditorActivate, "tui.hint.edit"),
            (Command::Token(TokenButton::Get), "tui.hint.token_get"),
            (
                Command::Token(TokenButton::Refresh),
                "tui.hint.token_refresh",
            ),
            (Command::Token(TokenButton::Clear), "tui.hint.token_clear"),
            SEND,
            (Command::TabNext, "tui.hint.next_tab"),
            (Command::Save, "tui.hint.save"),
            (Command::EditorAdd, "tui.hint.add_entry"),
            (Command::Reveal, "tui.hint.reveal"),
            PANEL,
            QUIT,
        ],
        Focus::Editor if workspace.open.is_some() => &[
            (Command::EditorActivate, "tui.hint.edit"),
            (Command::TabNext, "tui.hint.next_tab"),
            SEND,
            (Command::Save, "tui.hint.save"),
            (Command::EditorAdd, "tui.hint.add_entry"),
            (Command::Reveal, "tui.hint.reveal"),
            PANEL,
            QUIT,
        ],
        Focus::Response if state.response.is_some() => &[
            (Command::ResponseTab(1), "tui.hint.next_tab"),
            (Command::ResponseSearch, "tui.hint.search"),
            (Command::ResponseMode, "tui.hint.view"),
            (Command::Copy, "tui.hint.copy"),
            (Command::ResponseList, "tui.hint.results"),
            (Command::Reveal, "tui.hint.reveal"),
            PANEL,
            QUIT,
        ],
        Focus::Git if state.git.is_some() => &[
            (Command::GitStage, "tui.hint.stage"),
            (Command::GitEdit, "tui.hint.message"),
            (Command::GitCommit, "tui.hint.commit"),
            (Command::GitPull, "tui.hint.pull"),
            (Command::GitPush, "tui.hint.push"),
            (Command::GitRefresh, "tui.hint.refresh"),
            (Command::GitToggle, "tui.hint.close"),
        ],
        _ => &[PANEL, SEND, (Command::Run, "tui.hint.run"), QUIT],
    }
}

/// The first row of the key table for a command.
pub fn binding_of(command: Command) -> Option<&'static Binding> {
    BINDINGS.iter().find(|binding| binding.command == command)
}

/// The key of a command, for a text such as "Press a to create a request."
pub fn key_of(command: Command) -> String {
    binding_of(command).map_or_else(String::new, |binding| {
        label(binding.code, binding.modifiers)
    })
}

/// Draws the hints in one row. The help stays at the right edge, and a hint that does not fit is
/// left out.
pub fn draw(
    frame: &mut Frame,
    area: Rect,
    state: &AppState,
    catalog: &I18nCatalog,
    theme: &Theme,
    cache: &mut LayoutCache,
) {
    frame.buffer_mut().set_style(area, theme.body());
    let right = if state.overlay == Some(Overlay::Help) {
        area.right()
    } else {
        draw_help(frame, area, catalog, theme, cache)
    };
    let mut column = area.x;
    for hint in hints(state) {
        let width = hint_width(*hint, catalog);
        if column.saturating_add(width) >= right {
            break;
        }
        draw_hint(frame, column, area, *hint, catalog, theme, cache);
        column += width + 1;
    }
}

/// Draws the hint of the help at the right edge of the row. It returns its first column.
pub fn draw_help(
    frame: &mut Frame,
    area: Rect,
    catalog: &I18nCatalog,
    theme: &Theme,
    cache: &mut LayoutCache,
) -> u16 {
    let width = hint_width(HELP, catalog);
    let column = area.right().saturating_sub(width).max(area.x);
    draw_hint(frame, column, area, HELP, catalog, theme, cache);
    column
}

fn hint_texts((command, name): Hint, catalog: &I18nCatalog) -> (String, String) {
    (
        format!(" {} ", key_of(command)),
        format!(" {} ", text::sanitize(catalog.get(name))),
    )
}

fn hint_width(hint: Hint, catalog: &I18nCatalog) -> u16 {
    let (key, name) = hint_texts(hint, catalog);
    u16::try_from(key.width() + name.width()).unwrap_or(u16::MAX)
}

fn draw_hint(
    frame: &mut Frame,
    column: u16,
    area: Rect,
    hint: Hint,
    catalog: &I18nCatalog,
    theme: &Theme,
    cache: &mut LayoutCache,
) {
    let (key, name) = hint_texts(hint, catalog);
    let rect = Rect::new(column, area.y, hint_width(hint, catalog), 1).intersection(area);
    let line = Line::from(vec![
        Span::styled(key, theme.button_on()),
        Span::styled(name, theme.button()),
    ]);
    frame.render_widget(Paragraph::new(line), rect);
    cache.push(rect, HitTarget::Hint(hint.0));
}
