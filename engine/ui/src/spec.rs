//! What the game builds a screen from: each widget's kind, placement, size and arrangement of
//! its children (`DECISIONS.md`, "Track G, M1 UI ...": anchors, stacks and grid).

use crate::style::{NineSlice, SpriteStyle, TextFieldLook, TextStyle};
use engine_platform::viewport::Insets;

/// A widget in a [`crate::Ui`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct WidgetId(pub u32);

/// A length along one axis, in logical pixels at UI scale 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Length {
    Px(f64),
    /// As big as the content (text, sprite, or children).
    Fit,
    /// The space the parent leaves: all of it in a free parent or a stack's cross axis, an
    /// equal share of what's left along a stack.
    Fill,
}

/// Where a widget goes in a free parent (Godot-style anchors and offsets).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Place {
    /// The point `anchor` (0 to 1 each way) of the widget sits at the same point of the
    /// parent's content box, moved by `offset`. (0, 0) is the top-left corner, (0.5, 0.5) the
    /// middle, (1, 1) the bottom right.
    At {
        anchor: (f64, f64),
        offset: (f64, f64),
    },
    /// The parent's content box, less `margins`.
    Fill { margins: Insets },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    Horizontal,
    Vertical,
}

/// Where things sit along an axis.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Start,
    Center,
    End,
}

impl Align {
    pub(crate) fn factor(self) -> f64 {
        match self {
            Align::Start => 0.0,
            Align::Center => 0.5,
            Align::End => 1.0,
        }
    }
}

/// Where stack children sit across the stack.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cross {
    Start,
    Center,
    End,
    /// As wide (or tall) as the stack.
    Stretch,
}

/// How a widget arranges its children.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Arrange {
    /// Each child by its own [`Place`].
    Free,
    /// One after another along `axis`, `spacing` apart, the run placed by `align` when it's
    /// shorter than the stack.
    Stack {
        axis: Axis,
        spacing: f64,
        align: Align,
        cross: Cross,
    },
    /// Rows of `columns` equal cells, `spacing` (x, y) apart; each row as tall as its tallest
    /// child, and each child as wide as its cell.
    Grid { columns: u32, spacing: (f64, f64) },
}

impl Arrange {
    /// A stack along `axis`, children at the start, stretched across.
    pub fn stack(axis: Axis, spacing: f64) -> Arrange {
        Arrange::Stack {
            axis,
            spacing,
            align: Align::Start,
            cross: Cross::Stretch,
        }
    }
}

/// A direction for focus moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Direction {
    Up,
    Down,
    Left,
    Right,
}

impl Direction {
    pub(crate) fn index(self) -> usize {
        match self {
            Direction::Up => 0,
            Direction::Down => 1,
            Direction::Left => 2,
            Direction::Right => 3,
        }
    }
}

/// An explicit focus neighbour, overriding the automatic nearest one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Neighbour {
    To(WidgetId),
    /// Focus doesn't move this way.
    Stop,
}

/// How a text sits across its box.
pub use engine_render::text::Align as TextAlign;

/// What a widget is.
#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    /// Only arranges children (with a [`Spec::background`], a panel).
    Group,
    Label {
        text: String,
        /// The theme's label style if `None`.
        style: Option<TextStyle>,
        align: TextAlign,
        /// Wraps at the box's width.
        wrap: bool,
    },
    Image {
        sprite: SpriteStyle,
        /// Its size at UI scale 1, for [`Length::Fit`].
        size: (f64, f64),
    },
    Button {
        text: String,
    },
    Toggle {
        text: String,
        on: bool,
    },
    /// A value from `min` to `max` moved in `step`s (keys, pads) or dragged (pointers).
    Slider {
        value: f64,
        min: f64,
        max: f64,
        step: f64,
    },
    /// One of `options`, moved left and right.
    Choice {
        options: Vec<String>,
        index: usize,
    },
    /// A vertical scroll list: its children stack top to bottom, `spacing` apart, scrolled by
    /// `scroll` logical pixels; those not wholly inside aren't drawn or hit.
    List {
        spacing: f64,
        scroll: f64,
    },
    /// A one-line text field (track G; `DECISIONS.md`, 2026-11-15, "Track G, text input"):
    /// `text` edited at a caret, at most `max_len` characters, each typed one passing the
    /// game's `filter` if it has one. Activating it (a click, a tap, or confirm while focused)
    /// starts editing; see [`crate::Ui::editing`].
    TextField {
        text: String,
        max_len: usize,
        filter: Option<CharFilter>,
        look: TextFieldLook,
    },
}

/// A game's rule for which typed characters a text field takes (true takes it). The game's
/// other rules on the whole text, such as where spaces may go, stay the game's.
#[derive(Clone, Copy)]
pub struct CharFilter(pub fn(char) -> bool);

impl CharFilter {
    pub fn allows(&self, ch: char) -> bool {
        (self.0)(ch)
    }
}

impl PartialEq for CharFilter {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::fn_addr_eq(self.0, other.0)
    }
}

impl std::fmt::Debug for CharFilter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("CharFilter")
    }
}

impl Kind {
    /// Whether keys, pads and pointers can act on it.
    pub fn is_interactive(&self) -> bool {
        matches!(
            self,
            Kind::Button { .. }
                | Kind::Toggle { .. }
                | Kind::Slider { .. }
                | Kind::Choice { .. }
                | Kind::TextField { .. }
        )
    }
}

/// One widget: what it is, where it goes and how big, its padding and its children's
/// arrangement, an optional nine-slice background, whether it is enabled and visible, its focus
/// overrides, and its key (for lists rebuilt each step).
#[derive(Clone, Debug, PartialEq)]
pub struct Spec {
    pub kind: Kind,
    pub place: Place,
    pub width: Length,
    pub height: Length,
    pub padding: Insets,
    pub arrange: Arrange,
    pub background: Option<NineSlice>,
    pub enabled: bool,
    pub visible: bool,
    pub neighbours: [Option<Neighbour>; 4],
    pub key: u64,
}

impl Spec {
    /// A widget of `kind` at the parent's top-left, sized to fit, arranging its children
    /// freely.
    pub fn new(kind: Kind) -> Spec {
        Spec {
            kind,
            place: Place::At {
                anchor: (0.0, 0.0),
                offset: (0.0, 0.0),
            },
            width: Length::Fit,
            height: Length::Fit,
            padding: Insets::ZERO,
            arrange: Arrange::Free,
            background: None,
            enabled: true,
            visible: true,
            neighbours: [None; 4],
            key: 0,
        }
    }

    pub fn group() -> Spec {
        Spec::new(Kind::Group)
    }

    /// A panel: a group with a nine-slice background.
    pub fn panel(background: NineSlice) -> Spec {
        Spec::group().background(background)
    }

    pub fn label(text: &str) -> Spec {
        Spec::new(Kind::Label {
            text: text.into(),
            style: None,
            align: TextAlign::Left,
            wrap: false,
        })
    }

    pub fn image(sprite: SpriteStyle, size: (f64, f64)) -> Spec {
        Spec::new(Kind::Image { sprite, size })
    }

    pub fn button(text: &str) -> Spec {
        Spec::new(Kind::Button { text: text.into() })
    }

    pub fn toggle(text: &str, on: bool) -> Spec {
        Spec::new(Kind::Toggle {
            text: text.into(),
            on,
        })
    }

    pub fn slider(value: f64, min: f64, max: f64, step: f64) -> Spec {
        Spec::new(Kind::Slider {
            value,
            min,
            max,
            step,
        })
    }

    pub fn choice(options: &[&str], index: usize) -> Spec {
        Spec::new(Kind::Choice {
            options: options.iter().map(|o| o.to_string()).collect(),
            index,
        })
    }

    /// An empty text field of at most `max_len` characters, drawn with `look`. Give it a
    /// width ([`Spec::size`]): fitted, it is as wide as its text.
    pub fn text_field(look: TextFieldLook, max_len: usize) -> Spec {
        Spec::new(Kind::TextField {
            text: String::new(),
            max_len,
            filter: None,
            look,
        })
    }

    /// A text field's starting text, cut to its max length.
    pub fn text(mut self, text: &str) -> Spec {
        if let Kind::TextField {
            text: t, max_len, ..
        } = &mut self.kind
        {
            *t = text.chars().take(*max_len).collect();
        }
        self
    }

    /// A text field's character filter: a typed character it refuses isn't taken.
    pub fn filter(mut self, filter: fn(char) -> bool) -> Spec {
        if let Kind::TextField { filter: f, .. } = &mut self.kind {
            *f = Some(CharFilter(filter));
        }
        self
    }

    pub fn list(spacing: f64) -> Spec {
        Spec::new(Kind::List {
            spacing,
            scroll: 0.0,
        })
    }

    /// Placed at `anchor` of the parent, moved by `offset` ([`Place::At`]).
    pub fn at(mut self, anchor: (f64, f64), offset: (f64, f64)) -> Spec {
        self.place = Place::At { anchor, offset };
        self
    }

    /// Filling the parent less `margins` ([`Place::Fill`]).
    pub fn fill(mut self, margins: Insets) -> Spec {
        self.place = Place::Fill { margins };
        self
    }

    pub fn size(mut self, width: Length, height: Length) -> Spec {
        self.width = width;
        self.height = height;
        self
    }

    pub fn padding(mut self, padding: Insets) -> Spec {
        self.padding = padding;
        self
    }

    pub fn arrange(mut self, arrange: Arrange) -> Spec {
        self.arrange = arrange;
        self
    }

    pub fn background(mut self, background: NineSlice) -> Spec {
        self.background = Some(background);
        self
    }

    pub fn disabled(mut self) -> Spec {
        self.enabled = false;
        self
    }

    pub fn hidden(mut self) -> Spec {
        self.visible = false;
        self
    }

    pub fn neighbour(mut self, direction: Direction, neighbour: Neighbour) -> Spec {
        self.neighbours[direction.index()] = Some(neighbour);
        self
    }

    pub fn key(mut self, key: u64) -> Spec {
        self.key = key;
        self
    }

    /// A label's alignment and wrapping.
    pub fn text_layout(mut self, align: TextAlign, wrap: bool) -> Spec {
        if let Kind::Label {
            align: a, wrap: w, ..
        } = &mut self.kind
        {
            *a = align;
            *w = wrap;
        }
        self
    }

    /// A label's own text style.
    pub fn text_style(mut self, style: TextStyle) -> Spec {
        if let Kind::Label { style: s, .. } = &mut self.kind {
            *s = Some(style);
        }
        self
    }
}
