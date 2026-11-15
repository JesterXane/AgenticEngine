//! Layout: anchors and offsets in free parents, stacks, grids and scroll lists
//! (`DECISIONS.md`, "Track G, M1 UI ...": anchors, stacks and grid). Every length is logical
//! pixels at UI scale 1, times the UI scale; text sizes are also times the text size, and
//! layouts reflow around the measured text (`Fonts`, the renderer's own layout).
//!
//! Screens lay out in the safe area. Hidden widgets take no space. A list's children stack
//! inside it, moved up by its scroll (clamped to its content); those not wholly inside it are
//! neither drawn nor hit, but keys and pads can still focus them, which scrolls them in.

use crate::fonts::{Fonts, Measured};
use crate::spec::{Arrange, Axis, Cross, Kind, Length, Place, WidgetId};
use crate::style::{Rect, TextStyle};
use crate::ui::{Ui, has_text};
use engine_render::text::{Align as TextAlign, TextSpec};

/// Along or across an axis of a (width, height) pair.
fn main(axis: Axis, (w, h): (f64, f64)) -> f64 {
    match axis {
        Axis::Horizontal => w,
        Axis::Vertical => h,
    }
}

fn cross(axis: Axis, (w, h): (f64, f64)) -> f64 {
    match axis {
        Axis::Horizontal => h,
        Axis::Vertical => w,
    }
}

fn pair(axis: Axis, main: f64, cross: f64) -> (f64, f64) {
    match axis {
        Axis::Horizontal => (main, cross),
        Axis::Vertical => (cross, main),
    }
}

fn cross_factor(c: Cross) -> f64 {
    match c {
        Cross::Start | Cross::Stretch => 0.0,
        Cross::Center => 0.5,
        Cross::End => 1.0,
    }
}

fn align_factor(align: TextAlign) -> f64 {
    match align {
        TextAlign::Left => 0.0,
        TextAlign::Center => 0.5,
        TextAlign::Right => 1.0,
    }
}

impl Ui {
    fn s(&self) -> f64 {
        self.settings.ui_scale()
    }

    /// UI scale times text size: what text sizes are multiplied by.
    pub(crate) fn text_scale(&self) -> f64 {
        self.settings.ui_scale() * self.settings.text_size()
    }

    /// The style and string a widget's text is drawn with, and how it is aligned.
    pub(crate) fn text_of(&self, id: WidgetId) -> Option<(TextStyle, String, TextAlign, bool)> {
        let node = self.node(id);
        let theme = &self.config.theme;
        Some(match &node.spec.kind {
            Kind::Label {
                text,
                style,
                align,
                wrap,
            } => (style.unwrap_or(theme.label), text.clone(), *align, *wrap),
            Kind::Button { text } => {
                let mut style = theme.button.text;
                if !node.spec.enabled {
                    style.color = theme.button.disabled_text;
                }
                (style, text.clone(), TextAlign::Center, false)
            }
            Kind::Toggle { text, .. } => (theme.toggle.text, text.clone(), TextAlign::Left, false),
            Kind::Choice { options, index } => (
                theme.choice.text,
                options.get(*index).cloned().unwrap_or_default(),
                TextAlign::Center,
                false,
            ),
            Kind::TextField { look, .. } => {
                (look.text, self.shown_field_text(id), TextAlign::Left, false)
            }
            _ => return None,
        })
    }

    /// The height of one line of a text field's text at the current text scale, whatever it
    /// holds (an empty field is still a line tall).
    pub(crate) fn field_line_height(&self, style: &TextStyle, fonts: &Fonts) -> f64 {
        let spec = Fonts::spec(style, "Hg", self.text_scale(), TextAlign::Left, None);
        fonts.measure(&spec).height
    }

    /// A widget's text spec for a text box `width` wide (used when it wraps).
    pub(crate) fn text_spec(&self, id: WidgetId, width: f64) -> Option<TextSpec> {
        let (style, string, align, wrap) = self.text_of(id)?;
        let max = wrap.then_some(width);
        Some(Fonts::spec(&style, &string, self.text_scale(), align, max))
    }

    /// The widest of a choice's options, measured.
    fn widest_option(&self, id: WidgetId, fonts: &Fonts) -> Measured {
        let Kind::Choice { options, .. } = &self.node(id).spec.kind else {
            return Measured::default();
        };
        let style = self.config.theme.choice.text;
        options
            .iter()
            .map(|o| {
                fonts.measure(&Fonts::spec(
                    &style,
                    o,
                    self.text_scale(),
                    TextAlign::Center,
                    None,
                ))
            })
            .fold(Measured::default(), |a, b| Measured {
                width: a.width.max(b.width),
                height: a.height.max(b.height),
                ink_right: a.ink_right.max(b.ink_right),
            })
    }

    /// The size of a widget's own content (not its children), given `avail_w` for wrapping.
    fn intrinsic(&self, id: WidgetId, avail_w: f64, fonts: &Fonts) -> (f64, f64) {
        let s = self.s();
        let theme = &self.config.theme;
        let node = self.node(id);
        let text = |w: f64| {
            self.text_spec(id, w)
                .map(|spec| fonts.measure(&spec))
                .unwrap_or_default()
        };
        match &node.spec.kind {
            Kind::Group | Kind::List { .. } => self.arranged_size(id, avail_w, fonts),
            Kind::Label { .. } => {
                let m = text(avail_w);
                (m.width, m.height)
            }
            Kind::Image { size, .. } => (size.0 * s, size.1 * s),
            Kind::Button { .. } => {
                let m = text(avail_w);
                let p = self.scaled(theme.button.padding);
                (m.width + p.left + p.right, m.height + p.top + p.bottom)
            }
            Kind::Toggle { .. } => {
                let m = text(avail_w);
                let side = theme.toggle.box_size * s;
                (side + theme.toggle.gap * s + m.width, side.max(m.height))
            }
            Kind::Slider { .. } => {
                let look = theme.slider;
                (look.width * s, look.height.max(look.knob_size) * s)
            }
            Kind::Choice { .. } => {
                let m = self.widest_option(id, fonts);
                let look = theme.choice;
                let arrows = 2.0 * (look.arrow_size + look.gap) * s;
                (arrows + m.width, (look.arrow_size * s).max(m.height))
            }
            Kind::TextField { look, .. } => {
                let m = text(avail_w);
                let line = self.field_line_height(&look.text, fonts);
                (m.width + look.caret_width * s, line.max(m.height))
            }
        }
    }

    /// A widget's size in a box of `avail` (width, height).
    pub(crate) fn measure(&self, id: WidgetId, avail: (f64, f64), fonts: &Fonts) -> (f64, f64) {
        let node = self.node(id);
        let s = self.s();
        let pad = self.scaled(node.spec.padding);
        let (pw, ph) = (pad.left + pad.right, pad.top + pad.bottom);
        let fit = || {
            let inner = self.intrinsic(id, (avail.0 - pw).max(0.0), fonts);
            (inner.0 + pw, inner.1 + ph)
        };
        let width = match node.spec.width {
            Length::Px(v) => v * s,
            Length::Fill => avail.0,
            Length::Fit => fit().0,
        };
        // A wrapped text's height depends on the width it gets.
        let height = match node.spec.height {
            Length::Px(v) => v * s,
            Length::Fill => avail.1,
            Length::Fit => {
                let inner = self.intrinsic(id, (width - pw).max(0.0), fonts);
                inner.1 + ph
            }
        };
        (width, height)
    }

    /// The visible children of a widget.
    fn laid_children(&self, id: WidgetId) -> Vec<WidgetId> {
        self.node(id)
            .children
            .iter()
            .copied()
            .filter(|&c| self.node(c).spec.visible)
            .collect()
    }

    /// The size of a widget's children as it arranges them, for fitting to them.
    fn arranged_size(&self, id: WidgetId, avail_w: f64, fonts: &Fonts) -> (f64, f64) {
        let children = self.laid_children(id);
        let s = self.s();
        let node = self.node(id);
        // A child filling its height fits its content when the parent fits to its children.
        let size = |c: WidgetId| {
            let child = self.node(c);
            let (w, h) = self.measure(c, (avail_w, 0.0), fonts);
            let h = if child.spec.height == Length::Fill {
                self.intrinsic(c, w, fonts).1
            } else {
                h
            };
            (w, h)
        };
        if let Kind::List { spacing, .. } = node.spec.kind {
            let sizes: Vec<(f64, f64)> = children.iter().map(|&c| size(c)).collect();
            let gaps = spacing * s * sizes.len().saturating_sub(1) as f64;
            let w = sizes.iter().map(|z| z.0).fold(0.0, f64::max);
            return (w, sizes.iter().map(|z| z.1).sum::<f64>() + gaps);
        }
        match node.spec.arrange {
            Arrange::Free => children.iter().fold((0.0, 0.0), |acc, &c| {
                let (w, h) = size(c);
                let (ox, oy) = match self.node(c).spec.place {
                    Place::At { offset, .. } => (offset.0.abs() * s, offset.1.abs() * s),
                    Place::Fill { margins } => (
                        (margins.left + margins.right) * s,
                        (margins.top + margins.bottom) * s,
                    ),
                };
                (f64::max(acc.0, w + ox), f64::max(acc.1, h + oy))
            }),
            Arrange::Stack { axis, spacing, .. } => {
                let sizes: Vec<(f64, f64)> = children.iter().map(|&c| size(c)).collect();
                let gaps = spacing * s * sizes.len().saturating_sub(1) as f64;
                let along: f64 = sizes.iter().map(|&z| main(axis, z)).sum::<f64>() + gaps;
                let across = sizes.iter().map(|&z| cross(axis, z)).fold(0.0, f64::max);
                pair(axis, along, across)
            }
            Arrange::Grid { columns, spacing } => {
                let columns = columns.max(1) as usize;
                let sizes: Vec<(f64, f64)> = children.iter().map(|&c| size(c)).collect();
                let cell = sizes.iter().map(|z| z.0).fold(0.0, f64::max);
                let rows: Vec<f64> = sizes
                    .chunks(columns)
                    .map(|row| row.iter().map(|z| z.1).fold(0.0, f64::max))
                    .collect();
                let cols = columns.min(sizes.len());
                let w = cell * cols as f64 + spacing.0 * s * cols.saturating_sub(1) as f64;
                let h =
                    rows.iter().sum::<f64>() + spacing.1 * s * rows.len().saturating_sub(1) as f64;
                (w, h)
            }
        }
    }

    /// Lays out every screen in the safe area.
    pub fn layout(&mut self, fonts: &Fonts) {
        let roots: Vec<WidgetId> = self.screens.iter().flatten().map(|s| s.root).collect();
        let safe = self.safe;
        for root in roots {
            self.place(root, safe, true, fonts);
        }
    }

    fn place(&mut self, id: WidgetId, rect: Rect, shown: bool, fonts: &Fonts) {
        let visible = self.node(id).spec.visible;
        let shown = shown && visible;
        {
            let node = self.node_mut(id);
            node.rect = rect;
            node.shown = shown;
        }
        let content = rect.inset(self.scaled(self.node(id).spec.padding));
        let children = self.laid_children(id);
        // Hidden children take no space and aren't shown.
        for &c in &self.node(id).children.clone() {
            if !self.node(c).spec.visible {
                self.hide(c);
            }
        }
        if let Kind::List { spacing, scroll } = self.node(id).spec.kind {
            self.place_list(id, content, spacing, scroll, &children, shown, fonts);
            return;
        }
        let s = self.s();
        match self.node(id).spec.arrange {
            Arrange::Free => {
                for c in children {
                    let child = self.place_free(c, content, fonts);
                    self.place(c, child, shown, fonts);
                }
            }
            Arrange::Stack {
                axis,
                spacing,
                align,
                cross: across,
            } => {
                let spacing = spacing * s;
                let avail = (content.width, content.height);
                let sizes: Vec<(f64, f64)> = children
                    .iter()
                    .map(|&c| self.measure(c, avail, fonts))
                    .collect();
                let fills: Vec<bool> = children
                    .iter()
                    .map(|&c| {
                        let spec = &self.node(c).spec;
                        main(
                            axis,
                            (
                                if spec.width == Length::Fill { 1.0 } else { 0.0 },
                                if spec.height == Length::Fill {
                                    1.0
                                } else {
                                    0.0
                                },
                            ),
                        ) > 0.0
                    })
                    .collect();
                let gaps = spacing * children.len().saturating_sub(1) as f64;
                let fixed: f64 = sizes
                    .iter()
                    .zip(&fills)
                    .filter(|(_, fill)| !**fill)
                    .map(|(&z, _)| main(axis, z))
                    .sum();
                let fill_count = fills.iter().filter(|f| **f).count();
                let free = (main(axis, avail) - fixed - gaps).max(0.0);
                let share = if fill_count > 0 {
                    free / fill_count as f64
                } else {
                    0.0
                };
                let used = fixed + gaps + share * fill_count as f64;
                let start = if fill_count > 0 {
                    0.0
                } else {
                    (main(axis, avail) - used).max(0.0) * align.factor()
                };
                let mut at = main(axis, (content.x, content.y)) + start;
                let cross_origin = cross(axis, (content.x, content.y));
                let cross_len = cross(axis, avail);
                for (i, &c) in children.iter().enumerate() {
                    let along = if fills[i] {
                        share
                    } else {
                        main(axis, sizes[i])
                    };
                    let spec = &self.node(c).spec;
                    let cross_fill = match axis {
                        Axis::Horizontal => spec.height == Length::Fill,
                        Axis::Vertical => spec.width == Length::Fill,
                    };
                    let (across_len, across_at) = if across == Cross::Stretch || cross_fill {
                        (cross_len, cross_origin)
                    } else {
                        let len = cross(axis, sizes[i]);
                        (len, cross_origin + (cross_len - len) * cross_factor(across))
                    };
                    let (x, y) = pair(axis, at, across_at);
                    let (w, h) = pair(axis, along, across_len);
                    self.place(c, Rect::new(x, y, w, h), shown, fonts);
                    at += along + spacing;
                }
            }
            Arrange::Grid { columns, spacing } => {
                let columns = columns.max(1) as usize;
                let (sx, sy) = (spacing.0 * s, spacing.1 * s);
                let cell =
                    ((content.width - sx * (columns as f64 - 1.0)) / columns as f64).max(0.0);
                let mut y = content.y;
                for row in children.chunks(columns) {
                    let heights: Vec<f64> = row
                        .iter()
                        .map(|&c| self.measure(c, (cell, content.height), fonts).1)
                        .collect();
                    let tall = heights.iter().copied().fold(0.0, f64::max);
                    for (i, &c) in row.iter().enumerate() {
                        let h = if self.node(c).spec.height == Length::Fill {
                            tall
                        } else {
                            heights[i]
                        };
                        let x = content.x + i as f64 * (cell + sx);
                        self.place(c, Rect::new(x, y, cell, h), shown, fonts);
                    }
                    y += tall + sy;
                }
            }
        }
    }

    fn place_free(&self, c: WidgetId, content: Rect, fonts: &Fonts) -> Rect {
        let s = self.s();
        match self.node(c).spec.place {
            Place::Fill { margins } => content.inset(self.scaled(margins)),
            Place::At { anchor, offset } => {
                let (w, h) = self.measure(c, (content.width, content.height), fonts);
                Rect::new(
                    content.x + anchor.0 * (content.width - w) + offset.0 * s,
                    content.y + anchor.1 * (content.height - h) + offset.1 * s,
                    w,
                    h,
                )
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn place_list(
        &mut self,
        id: WidgetId,
        content: Rect,
        spacing: f64,
        scroll: f64,
        children: &[WidgetId],
        shown: bool,
        fonts: &Fonts,
    ) {
        let spacing = spacing * self.s();
        let heights: Vec<f64> = children
            .iter()
            .map(|&c| self.measure(c, (content.width, content.height), fonts).1)
            .collect();
        let total = heights.iter().sum::<f64>() + spacing * children.len().saturating_sub(1) as f64;
        let max_scroll = (total - content.height).max(0.0);
        let scroll = scroll.clamp(0.0, max_scroll);
        if let Kind::List { scroll: s, .. } = &mut self.node_mut(id).spec.kind {
            *s = scroll;
        }
        let mut y = content.y - scroll;
        for (i, &c) in children.iter().enumerate() {
            let rect = Rect::new(content.x, y, content.width, heights[i]);
            let inside = content.encloses(&rect);
            self.place(c, rect, shown && inside, fonts);
            y += heights[i] + spacing;
        }
    }

    fn hide(&mut self, id: WidgetId) {
        self.node_mut(id).shown = false;
        for c in self.node(id).children.clone() {
            self.hide(c);
        }
    }

    /// The widgets on open screens whose text, or whose box, doesn't fit where it was laid out:
    /// a text larger than its widget's content box, or a child outside its parent (lists
    /// excepted, which scroll). For checking that no text overflows at 200% text.
    pub fn overflows(&self, fonts: &Fonts) -> Vec<WidgetId> {
        const HAIR: f64 = 0.01;
        let mut out = Vec::new();
        for &screen in &self.stack {
            for id in self.tree(screen) {
                let node = self.node(id);
                if !node.shown {
                    continue;
                }
                if has_text(&node.spec.kind) {
                    let content = self.text_box(id);
                    if let Some(spec) = self.text_spec(id, content.width) {
                        let m = fonts.measure(&spec);
                        if m.ink_right.max(m.width) > content.width + HAIR
                            || m.height > content.height + HAIR
                        {
                            out.push(id);
                            continue;
                        }
                    }
                }
                if let Some(parent) = node.parent {
                    let p = self.node(parent);
                    let is_list = matches!(p.spec.kind, Kind::List { .. });
                    if !is_list && !p.rect.outset(HAIR).encloses(&node.rect) {
                        out.push(id);
                    }
                }
            }
        }
        out
    }

    /// The box a widget's text must fit: its content box less its kind's own parts (a toggle's
    /// box, a choice's arrows).
    pub(crate) fn text_box(&self, id: WidgetId) -> Rect {
        let node = self.node(id);
        let s = self.s();
        let theme = &self.config.theme;
        let mut content = node.rect.inset(self.scaled(node.spec.padding));
        match node.spec.kind {
            Kind::Button { .. } => content = content.inset(self.scaled(theme.button.padding)),
            Kind::Toggle { .. } => {
                let skip = (theme.toggle.box_size + theme.toggle.gap) * s;
                content.x += skip;
                content.width = (content.width - skip).max(0.0);
            }
            Kind::Choice { .. } => {
                let side = (theme.choice.arrow_size + theme.choice.gap) * s;
                content.x += side;
                content.width = (content.width - 2.0 * side).max(0.0);
            }
            _ => {}
        }
        content
    }

    /// Where a widget's text box goes, for a measured text `m`, in its text box.
    pub(crate) fn text_origin(&self, id: WidgetId, m: Measured) -> (f64, f64) {
        let area = self.text_box(id);
        let factor = self.text_of(id).map_or(
            0.0,
            |(_, _, align, wrap)| {
                if wrap { 0.0 } else { align_factor(align) }
            },
        );
        (
            area.x + (area.width - m.width) * factor,
            area.y + (area.height - m.height) / 2.0,
        )
    }
}
