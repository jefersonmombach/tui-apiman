//! The theme: every color of the workspace (R19, FR-112 to FR-114). Each surface has one role: gray
//! for a form, paper for a field or a list, and a dark canvas for received content. Without color,
//! the theme uses text attributes only (FR-007, FR-051).

use ratatui::style::{Color, Modifier, Style};

/// The colors and attributes of the screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Theme {
    /// False for `--no-color`, `NO_COLOR`, or `TERM=dumb`.
    pub color: bool,
    /// True for a terminal with 24-bit colors. Without them, the 16 basic colors apply.
    pub rich: bool,
}

/// The meaning of a colored text or label.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Good,
    Info,
    Warn,
    Bad,
    Folder,
    Name,
    Variable,
}

type Rgb = (u8, u8, u8);

const BLACK: (Rgb, Color) = ((16, 18, 24), Color::Black);
const WHITE: (Rgb, Color) = ((255, 255, 255), Color::White);
const GRAY: (Rgb, Color) = ((200, 203, 208), Color::Gray);
const MID: (Rgb, Color) = ((74, 79, 90), Color::DarkGray);
const NAVY: (Rgb, Color) = ((24, 48, 128), Color::Blue);
const PAPER: (Rgb, Color) = ((250, 250, 246), Color::White);
const CANVAS: (Rgb, Color) = ((18, 20, 28), Color::Black);

impl Theme {
    pub fn new(color: bool, rich: bool) -> Self {
        Self { color, rich }
    }

    /// True when the terminal says that it has 24-bit colors.
    pub fn rich_from_env() -> bool {
        std::env::var("COLORTERM").is_ok_and(|value| value == "truecolor" || value == "24bit")
    }

    fn pick(&self, (rgb, basic): (Rgb, Color)) -> Color {
        if self.rich {
            Color::Rgb(rgb.0, rgb.1, rgb.2)
        } else {
            basic
        }
    }

    /// A pair of colors, or only the attributes without color.
    fn pair(&self, front: (Rgb, Color), back: (Rgb, Color), plain: Modifier) -> Style {
        if self.color {
            Style::new().fg(self.pick(front)).bg(self.pick(back))
        } else {
            Style::new().add_modifier(plain)
        }
    }

    /// The surface of a panel or a form.
    pub fn body(&self) -> Style {
        self.pair(BLACK, GRAY, Modifier::empty())
    }

    /// The surface of a field or a list.
    pub fn paper(&self) -> Style {
        self.pair(BLACK, PAPER, Modifier::empty())
    }

    /// The surface of received content: a response body, a diff, or the log.
    pub fn canvas(&self) -> Style {
        self.pair(((222, 224, 228), Color::Gray), CANVAS, Modifier::empty())
    }

    /// A secondary text on a light surface.
    pub fn dim(&self) -> Style {
        if self.color {
            Style::new().fg(self.pick(MID))
        } else {
            Style::new()
        }
    }

    /// A secondary text on the canvas, for example a line number.
    pub fn canvas_dim(&self) -> Style {
        if self.color {
            Style::new().fg(self.pick(((140, 146, 160), Color::DarkGray)))
        } else {
            Style::new()
        }
    }

    /// The row of a panel title. Only the panel with the focus has a navy row.
    pub fn title(&self, focused: bool) -> Style {
        if focused {
            self.pair(WHITE, NAVY, Modifier::BOLD)
                .add_modifier(Modifier::BOLD)
        } else {
            self.pair(WHITE, ((92, 98, 110), Color::DarkGray), Modifier::empty())
        }
    }

    /// The selected row of the panel with the focus. Reversed text works without color.
    pub fn selected(&self) -> Style {
        self.pair(WHITE, NAVY, Modifier::REVERSED)
    }

    /// The selected row of a panel without the focus.
    pub fn selected_off(&self) -> Style {
        self.pair(BLACK, ((176, 184, 204), Color::Cyan), Modifier::REVERSED)
    }

    /// The selected row, with or without the focus.
    pub fn selection(&self, focused: bool) -> Style {
        if focused {
            self.selected()
        } else {
            self.selected_off()
        }
    }

    /// A button, a tab, or a key hint.
    pub fn button(&self) -> Style {
        self.pair(BLACK, ((226, 228, 232), Color::White), Modifier::empty())
    }

    /// The selected button, or the current tab.
    pub fn button_on(&self) -> Style {
        self.selected().add_modifier(Modifier::BOLD)
    }

    /// The field that takes the typed text. Without color, it has an underline.
    pub fn editing(&self) -> Style {
        self.pair(
            BLACK,
            ((250, 236, 176), Color::Yellow),
            Modifier::UNDERLINED,
        )
    }

    /// The cursor in a text field.
    pub fn cursor(&self) -> Style {
        self.pair(WHITE, BLACK, Modifier::REVERSED)
    }

    /// The status bar.
    pub fn status(&self) -> Style {
        self.pair(BLACK, GRAY, Modifier::REVERSED)
    }

    /// The shadow of a window over the panels. Without color, there is none.
    pub fn shadow(&self) -> Style {
        self.pair(
            ((120, 124, 134), Color::DarkGray),
            ((36, 40, 50), Color::Black),
            Modifier::empty(),
        )
    }

    /// A text with a meaning, on a light surface. Each use also has a mark or a word (FR-114).
    pub fn tone(&self, tone: Tone) -> Style {
        if !self.color {
            return match tone {
                Tone::Bad | Tone::Warn => Style::new().add_modifier(Modifier::BOLD),
                _ => Style::new(),
            };
        }
        Style::new().fg(self.pick(match tone {
            Tone::Good => ((16, 92, 40), Color::Green),
            Tone::Info => ((8, 82, 96), Color::Blue),
            Tone::Warn => ((118, 66, 0), Color::Red),
            Tone::Bad => ((150, 18, 18), Color::Red),
            Tone::Folder => ((146, 92, 0), Color::Magenta),
            Tone::Name => (NAVY.0, Color::Blue),
            Tone::Variable => ((118, 32, 140), Color::Magenta),
        }))
    }

    /// A text with a meaning, on the canvas.
    pub fn canvas_tone(&self, tone: Tone) -> Style {
        if !self.color {
            return Style::new();
        }
        Style::new().fg(self.pick(match tone {
            Tone::Good => ((136, 224, 136), Color::LightGreen),
            Tone::Info => ((120, 222, 228), Color::LightCyan),
            Tone::Warn | Tone::Folder => ((244, 214, 112), Color::LightYellow),
            Tone::Bad => ((255, 124, 118), Color::LightRed),
            Tone::Name => ((134, 180, 255), Color::LightBlue),
            Tone::Variable => ((224, 156, 240), Color::LightMagenta),
        }))
    }

    /// A filled label with a meaning, for example a response status.
    pub fn chip(&self, tone: Tone) -> Style {
        let (front, back) = match tone {
            // The basic green and cyan are light, so their text is black.
            Tone::Good => ((WHITE.0, Color::Black), ((24, 112, 52), Color::Green)),
            Tone::Warn | Tone::Folder => (BLACK, ((250, 206, 96), Color::Yellow)),
            Tone::Bad => (WHITE, ((176, 32, 32), Color::Red)),
            Tone::Info => ((WHITE.0, Color::Black), ((16, 98, 108), Color::Cyan)),
            Tone::Name => (WHITE, NAVY),
            Tone::Variable => (WHITE, ((118, 32, 140), Color::Magenta)),
        };
        self.pair(front, back, Modifier::REVERSED | Modifier::BOLD)
            .add_modifier(Modifier::BOLD)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TONES: [Tone; 7] = [
        Tone::Good,
        Tone::Info,
        Tone::Warn,
        Tone::Bad,
        Tone::Folder,
        Tone::Name,
        Tone::Variable,
    ];

    /// The relative luminance of WCAG 2.
    fn luminance(color: Color) -> f64 {
        let Color::Rgb(red, green, blue) = color else {
            panic!("not a 24-bit color: {color:?}");
        };
        let linear = |part: u8| {
            let part = f64::from(part) / 255.0;
            if part <= 0.04045 {
                part / 12.92
            } else {
                ((part + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * linear(red) + 0.7152 * linear(green) + 0.0722 * linear(blue)
    }

    fn contrast(style: Style) -> f64 {
        let front = luminance(style.fg.unwrap());
        let back = luminance(style.bg.unwrap());
        (front.max(back) + 0.05) / (front.min(back) + 0.05)
    }

    /// Every text style on every surface that it is drawn on.
    fn text_styles(theme: &Theme) -> Vec<Style> {
        let mut styles = vec![
            theme.body(),
            theme.paper(),
            theme.canvas(),
            theme.title(true),
            theme.title(false),
            theme.selected(),
            theme.selected_off(),
            theme.button(),
            theme.button_on(),
            theme.editing(),
            theme.cursor(),
            theme.status(),
            theme.body().patch(theme.dim()),
            theme.paper().patch(theme.dim()),
            theme.canvas().patch(theme.canvas_dim()),
        ];
        for tone in TONES {
            styles.push(theme.chip(tone));
            styles.push(theme.canvas().patch(theme.canvas_tone(tone)));
            styles.push(theme.paper().patch(theme.tone(tone)));
        }
        styles
    }

    #[test]
    fn each_text_has_a_contrast_of_at_least_4_5() {
        for style in text_styles(&Theme::new(true, true)) {
            let ratio = contrast(style);
            assert!(ratio >= 4.5, "{ratio:.2} for {style:?}");
        }
    }

    #[test]
    fn no_style_has_a_color_without_color() {
        for style in text_styles(&Theme::new(false, true)) {
            assert_eq!((style.fg, style.bg), (None, None), "{style:?}");
        }
        assert_eq!(Theme::new(false, true).shadow(), Style::new());
    }

    #[test]
    fn the_basic_theme_uses_no_24_bit_color() {
        for style in text_styles(&Theme::new(true, false)) {
            for color in [style.fg, style.bg] {
                assert!(!matches!(color, Some(Color::Rgb(..))), "{style:?}");
            }
            assert_ne!(style.fg, style.bg, "{style:?}");
        }
    }
}
