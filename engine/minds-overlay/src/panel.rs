//! The inspector's panel: lines of text on a nine-slice, built into the game's own [`Ui`], so it
//! lays out, scales and draws as the rest of the game's UI does.

use engine_platform::viewport::Insets;
use engine_ui::{Arrange, Axis, Kind, Length, NineSlice, Spec, TextAlign, Ui, WidgetId};

/// How many cells a bar has on each side of its middle.
const BAR_CELLS: usize = 10;

/// A feeling from −1 to 1 as a bar of plain text: fear fills leftward from the middle, fondness
/// rightward, a cell for each tenth. For a panel with no map to tint.
pub fn bar(feeling: f32) -> String {
    let feeling = if feeling.is_nan() {
        0.0
    } else {
        feeling.clamp(-1.0, 1.0)
    };
    let filled = (feeling.abs() * BAR_CELLS as f32).round() as usize;
    let side = |fill_from_middle: bool, leftward: bool| -> String {
        (0..BAR_CELLS)
            .map(|cell| {
                // On the left side the cells nearest the middle are the last ones.
                let from_middle = if leftward { BAR_CELLS - 1 - cell } else { cell };
                if fill_from_middle && from_middle < filled {
                    '#'
                } else {
                    '.'
                }
            })
            .collect()
    };
    format!(
        "[{}|{}]",
        side(feeling < 0.0, true),
        side(feeling > 0.0, false)
    )
}

/// A block of bars under a title: each name with its feeling and a bar. Nothing if there are no
/// feelings to list.
pub fn bars(title: &str, feelings: &[(String, f32)]) -> Vec<String> {
    if feelings.is_empty() {
        return Vec::new();
    }
    let mut lines = vec![format!("{title}:")];
    lines.extend(
        feelings
            .iter()
            .map(|(name, feeling)| format!("  {name} {feeling:+.2} {}", bar(*feeling))),
    );
    lines
}

/// How the panel looks and where it sits.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PanelLook {
    /// The panel's background, from the game's own UI atlas.
    pub background: NineSlice,
    /// Where the panel's top-left corner sits, in logical pixels from its parent's.
    pub offset: (f64, f64),
    /// The panel's width in logical pixels. It is as tall as its lines.
    pub width: f64,
    /// Space between the panel's edge and its lines.
    pub padding: f64,
    /// Space between lines.
    pub spacing: f64,
}

/// The panel's widgets in a [`Ui`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MindPanel {
    panel: WidgetId,
}

impl MindPanel {
    /// Adds the panel under `parent`, hidden until it has lines to show. Its lines are labels in
    /// the theme's label style. The game gives its `Ui` enough text ids for them: a view is
    /// seldom over forty lines.
    pub fn new(ui: &mut Ui, parent: WidgetId, look: PanelLook) -> MindPanel {
        let panel = ui.add(
            parent,
            Spec::panel(look.background)
                .at((0.0, 0.0), look.offset)
                .size(Length::Px(look.width), Length::Fit)
                .padding(Insets::all(look.padding))
                .arrange(Arrange::stack(Axis::Vertical, look.spacing))
                .hidden(),
        );
        MindPanel { panel }
    }

    /// The panel's widget.
    pub fn widget(&self) -> WidgetId {
        self.panel
    }

    /// Shows these lines, one label each, or hides the panel if there are none. A line that
    /// hasn't changed keeps its label.
    pub fn show(&self, ui: &mut Ui, lines: &[String]) {
        ui.set_visible(self.panel, !lines.is_empty());
        let labels = lines
            .iter()
            .enumerate()
            .map(|(at, line)| {
                // A line too long for the panel wraps inside it.
                Spec::new(Kind::Label {
                    text: line.clone(),
                    style: None,
                    align: TextAlign::Left,
                    wrap: true,
                })
                .key(at as u64 + 1)
            })
            .collect();
        ui.set_list(self.panel, labels);
    }
}
