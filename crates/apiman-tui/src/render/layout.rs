//! The areas of the screen and the hit regions of the mouse (workspace-ui.md, data-model.md).

use ratatui::layout::{Constraint, Layout, Rect};

use crate::app::{EntryPart, Focus, TokenButton, ViewRows};
use crate::input::keys::Command;

/// The smallest width of the workspace.
pub const MIN_WIDTH: u16 = 60;
/// The smallest height of the workspace.
pub const MIN_HEIGHT: u16 = 16;
/// The width of the tree when the user has not changed it.
pub const DEFAULT_TREE_WIDTH: u16 = 26;

/// The areas of one frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Areas {
    pub tree: Rect,
    pub request: Rect,
    pub response: Rect,
    /// The key hints, above the status bar.
    pub hints: Rect,
    pub status: Rect,
}

/// Splits the screen. It returns `None` below the minimum size, and then only the resize
/// message is drawn.
pub fn split(area: Rect, tree_width: u16) -> Option<Areas> {
    if area.width < MIN_WIDTH || area.height < MIN_HEIGHT {
        return None;
    }
    let [main, hints, status] = Layout::vertical([
        Constraint::Min(0),
        Constraint::Length(1),
        Constraint::Length(1),
    ])
    .areas(area);
    // A width of 0 hides the tree, and the editor takes all the columns.
    let tree_width = if tree_width == 0 {
        0
    } else {
        tree_width.clamp(12, main.width - 20)
    };
    let [tree, right] =
        Layout::horizontal([Constraint::Length(tree_width), Constraint::Min(0)]).areas(main);
    let [request, response] =
        Layout::vertical([Constraint::Percentage(50), Constraint::Percentage(50)]).areas(right);
    Some(Areas {
        tree,
        request,
        response,
        hints,
        status,
    })
}

/// A rectangle of the given size in the middle of the area. It is cut to the area.
pub fn centered(area: Rect, width: u16, height: u16) -> Rect {
    let width = width.min(area.width);
    let height = height.min(area.height);
    Rect::new(
        area.x + (area.width - width) / 2,
        area.y + (area.height - height) / 2,
        width,
        height,
    )
}

/// The kind of area that a mouse position reaches. Each frame starts with an empty cache.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HitTarget {
    Panel(Focus),
    TreeRow(usize),
    Tab(usize),
    ResponseTab(usize),
    Field(usize),
    /// A row below a field: a part of a list entry, or a line of a long text.
    ListEntry {
        field: usize,
        entry: usize,
        part: EntryPart,
    },
    Button(usize),
    /// A button of the token section.
    TokenButton(TokenButton),
    EnvironmentSelector,
    /// A result of a run, a header, or an assertion in the response panel.
    ResultRow(usize),
    GitFile(usize),
    GitDiff,
    GitMessage,
    /// A key hint. A click does its command.
    Hint(Command),
    ScrollArea,
    DialogBackground,
}

/// The regions that the last frame drew. Each frame empties the list and keeps its memory.
#[derive(Debug, Default)]
pub struct LayoutCache {
    pub regions: Vec<(Rect, HitTarget)>,
    /// What the frame showed of each scrolling area. The loop gives it back to the state.
    pub view: ViewRows,
}

impl LayoutCache {
    /// Empties the list before a frame.
    pub fn clear(&mut self) {
        self.regions.clear();
    }

    /// Adds one region.
    pub fn push(&mut self, area: Rect, target: HitTarget) {
        self.regions.push((area, target));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_four_areas_fit_the_screen_at_80_by_24() {
        let areas = split(Rect::new(0, 0, 80, 24), DEFAULT_TREE_WIDTH).unwrap();
        assert_eq!(areas.tree.width, DEFAULT_TREE_WIDTH);
        assert_eq!(areas.status, Rect::new(0, 23, 80, 1));
        assert_eq!(areas.hints, Rect::new(0, 22, 80, 1));
        assert_eq!(areas.request.x, areas.tree.width);
        assert_eq!(areas.response.x, areas.tree.width);
        assert_eq!(areas.request.height + areas.response.height, 22);
        assert_eq!(areas.response.y, areas.request.y + areas.request.height);
    }

    #[test]
    fn a_screen_below_the_minimum_has_no_areas() {
        assert!(split(Rect::new(0, 0, 59, 24), DEFAULT_TREE_WIDTH).is_none());
        assert!(split(Rect::new(0, 0, 80, 15), DEFAULT_TREE_WIDTH).is_none());
        assert!(split(Rect::new(0, 0, 60, 16), DEFAULT_TREE_WIDTH).is_some());
    }

    #[test]
    fn the_tree_width_is_bounded_by_the_screen() {
        let areas = split(Rect::new(0, 0, 60, 16), 500).unwrap();
        assert_eq!(areas.tree.width, 40);
        // A width of 0 hides the tree, so the tree gets no columns at all.
        let areas = split(Rect::new(0, 0, 60, 16), 0).unwrap();
        assert_eq!(areas.tree.width, 0);
        let areas = split(Rect::new(0, 0, 60, 16), 1).unwrap();
        assert_eq!(areas.tree.width, 12);
    }

    #[test]
    fn the_cache_forgets_the_last_frame() {
        let mut cache = LayoutCache::default();
        cache.push(Rect::new(0, 0, 1, 1), HitTarget::ScrollArea);
        cache.clear();
        assert!(cache.regions.is_empty());
    }
}
