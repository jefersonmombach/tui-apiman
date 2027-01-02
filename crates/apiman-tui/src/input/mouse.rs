//! The mouse: a click does the action of the target under the pointer, and the wheel moves the
//! scroll area under the pointer by 3 rows (workspace-ui.md, "Mouse", R10, FR-029, FR-030). The
//! target is the last region of the last frame that contains the position, so a region drawn on
//! top of another wins.

use crossterm::event::{MouseButton, MouseEvent, MouseEventKind};
use ratatui::layout::Rect;

use crate::app::{Action, AppState, EntryPart, Focus, Overlay};
use crate::render::layout::{HitTarget, LayoutCache};
use crate::render::sign_in::BUTTONS;

/// The rows that one turn of the wheel moves.
pub const WHEEL_ROWS: isize = 3;

/// The action of a mouse event, or `None` when the event has no effect.
pub fn action(event: MouseEvent, state: &AppState, cache: &LayoutCache) -> Option<Action> {
    let target = target_at(cache, event.column, event.row);
    match event.kind {
        MouseEventKind::Down(MouseButton::Left) => click(target?, state),
        MouseEventKind::ScrollUp => wheel(target, state, -WHEEL_ROWS),
        MouseEventKind::ScrollDown => wheel(target, state, WHEEL_ROWS),
        _ => None,
    }
}

fn target_at(cache: &LayoutCache, column: u16, row: u16) -> Option<HitTarget> {
    cache
        .regions
        .iter()
        .rev()
        .find(|(area, _)| contains(*area, column, row))
        .map(|(_, target)| *target)
}

fn contains(area: Rect, column: u16, row: u16) -> bool {
    column >= area.x
        && column < area.x.saturating_add(area.width)
        && row >= area.y
        && row < area.y.saturating_add(area.height)
}

/// A click. While a dialog is open, only its buttons answer, and the rest of the screen has no
/// effect.
fn click(target: HitTarget, state: &AppState) -> Option<Action> {
    // The key hints work in each context, as their keys do.
    if let HitTarget::Hint(command) = target {
        return Some(command.action());
    }
    match state.overlay {
        Some(Overlay::Confirmation | Overlay::EnvironmentSelector | Overlay::Preferences) => {
            match target {
                HitTarget::Button(position) => Some(Action::DialogChoose(position)),
                _ => None,
            }
        }
        // A click outside of the list closes it, as in each program with such a list.
        Some(Overlay::ChoiceList) => match target {
            HitTarget::Button(position) => Some(Action::DialogChoose(position)),
            HitTarget::DialogBackground => Some(Action::CloseOverlay),
            _ => None,
        },
        Some(Overlay::SignIn) => match target {
            HitTarget::Button(position) => {
                BUTTONS.get(position).map(|(command, _)| command.action())
            }
            _ => None,
        },
        Some(_) => None,
        None => match target {
            HitTarget::Panel(panel) => Some(Action::FocusPanel(panel)),
            HitTarget::TreeRow(index) => Some(Action::TreeClick(index)),
            HitTarget::ResponseTab(position) => Some(Action::ResponseTabAt(position)),
            HitTarget::ResultRow(index) => Some(Action::ResponseRow(index)),
            HitTarget::Tab(position) => {
                Some(Action::TabMove(position as isize - current_tab(state)))
            }
            HitTarget::Field(field) => Some(Action::EditorClick {
                field,
                entry: None,
                part: EntryPart::Value,
            }),
            HitTarget::ListEntry { field, entry, part } => Some(Action::EditorClick {
                field,
                entry: Some(entry),
                part,
            }),
            HitTarget::TokenButton(button) => Some(Action::TokenClick(button)),
            HitTarget::GitFile(index) => Some(Action::GitSelect(index)),
            HitTarget::GitDiff => Some(Action::FocusPanel(Focus::Git)),
            HitTarget::GitMessage => Some(Action::GitEdit),
            HitTarget::EnvironmentSelector => Some(Action::OpenEnvironment),
            _ => None,
        },
    }
}

/// The tab of the open request, which a click on another tab moves from.
fn current_tab(state: &AppState) -> isize {
    state
        .workspace
        .as_ref()
        .and_then(|workspace| workspace.open.as_ref())
        .map_or(0, |open| open.tab as isize)
}

/// A turn of the wheel. It moves the area under the pointer and keeps the focus where it is.
fn wheel(target: Option<HitTarget>, state: &AppState, delta: isize) -> Option<Action> {
    match state.overlay {
        Some(Overlay::Help | Overlay::LogViewer) => Some(Action::HelpMove(delta)),
        Some(Overlay::EnvironmentSelector) => Some(Action::DialogMove(delta)),
        Some(Overlay::SignIn) => Some(Action::SignInScroll(delta)),
        Some(Overlay::ChoiceList) => Some(Action::DialogMove(delta.signum())),
        Some(_) => None,
        None => match target? {
            HitTarget::Panel(Focus::Tree) | HitTarget::TreeRow(_) => Some(Action::TreeMove(delta)),
            HitTarget::Panel(Focus::Editor)
            | HitTarget::Tab(_)
            | HitTarget::Field(_)
            | HitTarget::TokenButton(_)
            | HitTarget::ListEntry { .. } => Some(Action::EditorMove(delta)),
            HitTarget::Panel(Focus::Response)
            | HitTarget::ResponseTab(_)
            | HitTarget::ResultRow(_) => Some(Action::ResponseMove(delta)),
            HitTarget::Panel(Focus::Git) | HitTarget::GitFile(_) => Some(Action::GitMove(delta)),
            HitTarget::GitDiff => Some(Action::GitScroll(delta)),
            _ => None,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_region_under_the_pointer_wins() {
        let mut cache = LayoutCache::default();
        cache.push(Rect::new(0, 0, 10, 10), HitTarget::Panel(Focus::Tree));
        cache.push(Rect::new(2, 2, 3, 1), HitTarget::TreeRow(4));
        assert_eq!(target_at(&cache, 3, 2), Some(HitTarget::TreeRow(4)));
        assert_eq!(target_at(&cache, 9, 9), Some(HitTarget::Panel(Focus::Tree)));
        assert_eq!(target_at(&cache, 10, 0), None);
    }
}
