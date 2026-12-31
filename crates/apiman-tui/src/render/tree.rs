//! Draws the collection tree (FR-006, FR-022). It draws only the rows of the window, and the
//! window follows the selection without changing the state.

use apiman_core::collection::ItemKind;
use apiman_core::i18n::I18nCatalog;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Wrap};

use super::hints::key_of;
use super::layout::{HitTarget, LayoutCache};
use super::parts;
use super::theme::{Theme, Tone};
use crate::app::tree::{Row, TreeState};
use crate::input::keys::Command;
use crate::text;
use apiman_core::redact::Redactor;

/// The first row of the window for a height. The window starts at the stored offset, and it
/// moves only as far as needed to keep the selection visible.
pub fn window_start(tree: &TreeState, height: usize) -> usize {
    if height == 0 || tree.rows.is_empty() {
        return 0;
    }
    let last_start = tree.rows.len().saturating_sub(height);
    let start = match tree.selected_index() {
        Some(selected) if selected < tree.offset => selected,
        Some(selected) if selected >= tree.offset + height => selected + 1 - height,
        _ => tree.offset,
    };
    start.min(last_start)
}

/// The text of one row: the indent, a marker for a folder or an error, and the name. The name
/// is untrusted, so it goes through `text::line`.
fn row_line(
    row: &Row,
    redactor: &Redactor,
    width: usize,
    theme: &Theme,
    selected: bool,
) -> Line<'static> {
    let indent = "  ".repeat(row.depth);
    let marker = match (row.kind, row.open, row.error) {
        (_, _, true) => "! ",
        (ItemKind::Folder, true, false) => "▾ ",
        (ItemKind::Folder, false, false) => "▸ ",
        (ItemKind::Request, _, false) => "• ",
    };
    let prefix = format!("{indent}{marker}");
    let room = width.saturating_sub(prefix.chars().count());
    let name = text::line(redactor, &row.name, room);
    // The selection has its own colors, so the marks stay readable on it.
    let (mark, label) = match (selected, row.error, row.kind) {
        (true, _, _) => (Style::new(), Style::new()),
        (_, true, _) => (theme.tone(Tone::Bad), theme.tone(Tone::Bad)),
        (_, _, ItemKind::Folder) => (theme.tone(Tone::Folder), theme.tone(Tone::Name)),
        (_, _, ItemKind::Request) => (theme.tone(Tone::Info), Style::new()),
    };
    Line::from(vec![Span::styled(prefix, mark), Span::styled(name, label)])
}

/// The panel without a collection: how to open one.
pub fn draw_without_collection(
    frame: &mut Frame,
    area: Rect,
    catalog: &I18nCatalog,
    theme: &Theme,
) {
    let key = key_of(Command::OpenCollection);
    let notice = catalog.format("tui.tree.no_collection", &[("key", key.as_str())]);
    frame.buffer_mut().set_style(area, theme.paper());
    frame.render_widget(Paragraph::new(notice).wrap(Wrap { trim: true }), area);
}

/// Draws the tree in its area. The last row is the find box while the user types. An empty
/// collection shows its notice.
#[allow(clippy::too_many_arguments)]
pub fn draw(
    frame: &mut Frame,
    area: Rect,
    tree: &TreeState,
    focused: bool,
    redactor: &Redactor,
    catalog: &I18nCatalog,
    theme: &Theme,
    cache: &mut LayoutCache,
) {
    if !tree.visible || area.height == 0 || area.width == 0 {
        return;
    }
    frame.buffer_mut().set_style(area, theme.paper());
    if tree.rows.is_empty() {
        let key = key_of(Command::NewRequest);
        let notice = catalog.format("tui.notice.empty_collection", &[("key", key.as_str())]);
        let paragraph = Paragraph::new(notice).wrap(Wrap { trim: true });
        frame.render_widget(paragraph, area);
        return;
    }
    // The find box takes the last row, so the rows show one row less.
    let finding = tree.find.is_some();
    let rows_height = usize::from(area.height) - usize::from(finding);
    let width = usize::from(area.width);
    let start = window_start(tree, rows_height);
    let selected = tree.selected_index();
    for offset in 0..rows_height.min(tree.rows.len().saturating_sub(start)) {
        let row = Rect::new(area.x, area.y + offset as u16, area.width, 1);
        cache.push(row, HitTarget::TreeRow(start + offset));
        if Some(start + offset) == selected {
            frame.buffer_mut().set_style(row, theme.selection(focused));
        }
    }
    let mut lines: Vec<Line<'static>> = tree
        .rows
        .iter()
        .enumerate()
        .skip(start)
        .take(rows_height)
        .map(|(index, row)| row_line(row, redactor, width, theme, Some(index) == selected))
        .collect();
    if let Some(find) = &tree.find {
        let label = catalog.get("tui.find.label");
        let room = width.saturating_sub(label.chars().count() + 2);
        let mut line = parts::input_line(find, redactor, room, theme);
        line.spans.insert(0, Span::raw(format!("{label}: ")));
        let row = Rect::new(area.x, area.bottom() - 1, area.width, 1);
        frame.buffer_mut().set_style(row, theme.editing());
        // The find box stays on the last row, also below a short tree.
        lines.resize(rows_height, Line::default());
        lines.push(line);
    }
    frame.render_widget(Paragraph::new(lines), area);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tree::TreeState;
    use apiman_core::collection::{Collection, PathAccess};
    use std::fs;
    use std::path::PathBuf;

    fn tree_with_rows(count: usize) -> TreeState {
        let mut tree = TreeState::new(&[]);
        tree.rows = (0..count)
            .map(|index| Row {
                path: PathBuf::from(format!("r{index}.yml")),
                depth: 0,
                kind: ItemKind::Request,
                name: format!("r{index}"),
                error: false,
                open: false,
            })
            .collect();
        tree.selected = Some(PathBuf::from("r0.yml"));
        tree
    }

    #[test]
    fn the_window_follows_the_selection_down_and_up() {
        let mut tree = tree_with_rows(50);
        tree.selected = Some(PathBuf::from("r30.yml"));
        assert_eq!(window_start(&tree, 10), 21);
        tree.offset = 21;
        tree.selected = Some(PathBuf::from("r5.yml"));
        assert_eq!(window_start(&tree, 10), 5);
    }

    #[test]
    fn the_window_stays_inside_the_rows() {
        let mut tree = tree_with_rows(3);
        tree.offset = 40;
        assert_eq!(window_start(&tree, 10), 0);
        assert_eq!(window_start(&tree, 0), 0);
        let empty = tree_with_rows(0);
        assert_eq!(window_start(&empty, 10), 0);
    }

    #[test]
    fn a_hostile_name_is_drawn_without_control_characters() {
        let redactor = Redactor::new(
            std::iter::empty::<&str>(),
            std::iter::empty::<&str>(),
            std::iter::empty::<&str>(),
        );
        let row = Row {
            path: PathBuf::from("x.yml"),
            depth: 1,
            kind: ItemKind::Request,
            name: "bad\u{1b}[31m\u{202e}name".to_owned(),
            error: false,
            open: false,
        };
        let line = row_line(&row, &redactor, 40, &Theme::new(false, true), false);
        let text: String = line
            .spans
            .iter()
            .map(|span| span.content.to_string())
            .collect();
        assert!(!text.contains('\u{1b}'));
        assert!(!text.contains('\u{202e}'));
        assert!(text.starts_with("  "));
    }

    #[test]
    fn a_folder_marker_shows_open_or_closed() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("opencollection.yml"), "info:\n  name: S\n").unwrap();
        fs::create_dir(dir.path().join("users")).unwrap();
        let collection = Collection::scan(dir.path(), &PathAccess::default()).unwrap();
        let mut tree = TreeState::new(collection.items());
        let redactor = Redactor::new(
            std::iter::empty::<&str>(),
            std::iter::empty::<&str>(),
            std::iter::empty::<&str>(),
        );
        let closed = row_line(
            &tree.rows[0],
            &redactor,
            40,
            &Theme::new(false, true),
            false,
        );
        assert!(closed.to_string().contains("▸ users"));
        tree.set_open(&PathBuf::from("users"), true);
        tree.rebuild(collection.items());
        let open = row_line(
            &tree.rows[0],
            &redactor,
            40,
            &Theme::new(false, true),
            false,
        );
        assert!(open.to_string().contains("▾ users"));
    }
}
