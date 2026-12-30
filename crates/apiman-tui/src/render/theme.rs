//! The theme. Without color, it marks the state with text attributes only (FR-007, FR-051).

use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType};

/// The colors and attributes of the screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Theme {
    /// False for `--no-color`, `NO_COLOR`, or `TERM=dumb`.
    pub color: bool,
}

impl Theme {
    /// A bordered panel. The focused panel has a double border and a bold title.
    pub fn panel(&self, title: &str, focused: bool) -> Block<'static> {
        let title_style = if focused {
            Style::new().add_modifier(Modifier::BOLD)
        } else {
            Style::new()
        };
        let border = if focused {
            BorderType::Double
        } else {
            BorderType::Plain
        };
        Block::bordered()
            .border_type(border)
            .title(Line::from(Span::styled(format!(" {title} "), title_style)))
    }

    /// The style of a selected row. Reversed text works without color.
    pub fn selected(&self) -> Style {
        Style::new().add_modifier(Modifier::REVERSED)
    }

    /// The style of a warning. Bold text works without color.
    pub fn warning(&self) -> Style {
        if self.color {
            Style::new().fg(Color::Yellow).add_modifier(Modifier::BOLD)
        } else {
            Style::new().add_modifier(Modifier::BOLD)
        }
    }

    /// The style of the status bar.
    pub fn status(&self) -> Style {
        Style::new().add_modifier(Modifier::REVERSED)
    }
}
