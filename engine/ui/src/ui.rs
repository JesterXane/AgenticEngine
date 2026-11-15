//! The retained UI: screens of widgets, stepped in the fixed step from the game's input frame,
//! so menus replay exactly (`DECISIONS.md`, "Track G, M1 UI ...": retained screens with an
//! immediate-style builder for lists; it runs in the fixed step).
//!
//! - **Screens** are opened onto a stack; the top one takes input, and the ones below still
//!   draw. Each remembers its focus for when it is on top again.
//! - **Pointers** hover (mouse and pen only), press, and activate on release inside the widget.
//!   A press that moves more than the theme's `drag_cancel` is cancelled (and inside a scroll
//!   list drags it); a slider follows its press instead.
//! - **Keys and pads** move focus through game-bound actions ([`UiBindings`]): automatic
//!   nearest in each direction ([`crate::focus`]) with per-widget overrides, tab order through
//!   `next` and `previous`, no wrap unless the screen asks.
//! - **Last device:** hover and focus are separate. The focus ring shows only in
//!   [`InputMode::Navigate`], entered by the first navigation press (which only reveals the
//!   focus, so the player sees it before anything moves); moving or pressing a mouse returns
//!   to [`InputMode::Pointer`], a touch to [`InputMode::Touch`]. The game reads the mode to pick
//!   its button prompts.

use crate::focus;
use crate::fonts::Fonts;
use crate::spec::{Direction, Kind, Neighbour, Spec, WidgetId};
use crate::style::{Rect, SpriteStyle, Theme, UiSettings};
use engine_core::ease;
use engine_core::state_hash::{StateHash, StateHasher};
use engine_platform::input::touch::Area;
use engine_platform::input::{
    Composition, InputFrame, MouseButton, Pointer, PointerKind, PointerPress,
};
use engine_platform::viewport::{Insets, Viewport};
use engine_render::scene::NodeId;
use engine_render::scene::{Rect as Source, TextId, TextureId};
use engine_render::text::TextSpec;
use std::collections::BTreeSet;
use std::ops::Range;

/// A screen in a [`Ui`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ScreenId(pub u32);

/// What the game passes in: the look, the screen-pass layer the UI draws from (each open screen
/// takes two layers up from it, and the focus ring the one above the top screen), and the text
/// ids the UI may give its texts (so they never clash with the game's own).
#[derive(Clone, Debug, PartialEq)]
pub struct UiConfig {
    pub theme: Theme,
    pub layer: i32,
    pub texts: Range<u32>,
    /// How a held direction repeats its focus move.
    pub repeat: Repeat,
    /// The game's fixed step in seconds, which times the repeat.
    pub step_seconds: f64,
}

/// Held-direction repeat for focus moves (and slider and choice steps), a game setting
/// (`DECISIONS.md`, "Track G wave 1, the builders' questions": by default 0.4 s, then every
/// 0.1 s). Both are rounded to whole fixed steps, at least one; an `every` of 0 or less never
/// repeats.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Repeat {
    pub delay: f64,
    pub every: f64,
}

impl Repeat {
    pub const DEFAULT: Repeat = Repeat {
        delay: 0.4,
        every: 0.1,
    };
}

impl Default for Repeat {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// A screen's own settings: a sprite stretched over the whole view behind it (a modal's dim),
/// whether focus wraps at its edges, and the widget focused when it first opens (else the
/// first in tree order).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ScreenSpec {
    pub backdrop: Option<SpriteStyle>,
    pub wrap: bool,
    pub default_focus: Option<WidgetId>,
}

/// The device the player last used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputMode {
    Pointer,
    Touch,
    Navigate,
}

/// The game's actions that drive the UI. `next` and `previous` (tab order) are optional.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UiBindings<A> {
    pub up: A,
    pub down: A,
    pub left: A,
    pub right: A,
    pub confirm: A,
    pub back: A,
    pub next: Option<A>,
    pub previous: Option<A>,
}

/// What a step did, in order.
#[derive(Clone, Debug, PartialEq)]
pub enum UiEvent {
    /// A button was pressed (released inside, or confirmed).
    Activated(WidgetId),
    Toggled(WidgetId, bool),
    SliderChanged(WidgetId, f64),
    ChoiceChanged(WidgetId, usize),
    FocusMoved(WidgetId),
    /// The back action on the top screen; the game decides what it closes.
    Back(ScreenId),
    /// A text field started editing: the game wants text now ([`Ui::text_input`]).
    TextStarted(WidgetId),
    /// A text field's text changed during the step ([`Ui::field_text`]).
    TextChanged(WidgetId),
    /// A text field stopped editing, and how; its text stays as it is.
    TextEnded(WidgetId, TextEnd),
}

/// How a text field stopped editing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextEnd {
    /// The confirm action (Enter, or a phone keyboard's return).
    Confirm,
    /// The back action.
    Back,
    /// Focus moved away, a press landed outside it, or it was hidden, disabled or covered.
    Away,
}

/// The text field being edited and its caret, in characters from the start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Editing {
    pub id: WidgetId,
    pub caret: usize,
}

#[derive(Clone, Debug)]
pub(crate) struct Node {
    pub spec: Spec,
    pub parent: Option<WidgetId>,
    pub children: Vec<WidgetId>,
    pub screen: ScreenId,
    /// Laid out, scrolled, in logical pixels.
    pub rect: Rect,
    /// Drawn and hit: visible itself and its ancestors, and not scrolled out of a list.
    pub shown: bool,
    pub text: Option<TextId>,
    pub sent: Option<TextSpec>,
    pub handles: Vec<NodeId>,
}

#[derive(Clone, Debug)]
pub(crate) struct Screen {
    pub root: WidgetId,
    pub spec: ScreenSpec,
    pub remembered: Option<WidgetId>,
    pub backdrop: Vec<NodeId>,
    /// Its scene nodes must be made again (structure or layer changed).
    pub rebuild: bool,
    pub layer: Option<i32>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Press {
    pub pointer: u64,
    pub widget: Option<WidgetId>,
    pub list: Option<WidgetId>,
    pub start: (f64, f64),
    pub last: (f64, f64),
    pub cancelled: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Ring {
    pub from: Rect,
    pub to: Rect,
    pub step: u32,
}

pub struct Ui {
    pub(crate) config: UiConfig,
    pub(crate) settings: UiSettings,
    pub(crate) full: Rect,
    pub(crate) safe: Rect,
    pub(crate) nodes: Vec<Option<Node>>,
    pub(crate) screens: Vec<Option<Screen>>,
    pub(crate) stack: Vec<ScreenId>,
    pub(crate) focus: Option<WidgetId>,
    pub(crate) hover: Option<WidgetId>,
    pub(crate) press: Option<Press>,
    pub(crate) mode: InputMode,
    pub(crate) pointers: Vec<Pointer>,
    pub(crate) ring: Ring,
    pub(crate) ring_handles: Vec<NodeId>,
    pub(crate) free_texts: BTreeSet<u32>,
    pub(crate) removed_texts: Vec<TextId>,
    pub(crate) doomed: Vec<NodeId>,
    /// Fixed steps each direction (up, down, left, right) has been held since its press.
    pub(crate) held: [u32; 4],
    /// The text field being edited, if one is.
    pub(crate) editing: Option<Editing>,
    /// What the input method is composing for it (empty when not editing).
    pub(crate) composition: Composition,
}

/// Whether a kind draws a text.
pub(crate) fn has_text(kind: &Kind) -> bool {
    matches!(
        kind,
        Kind::Label { .. }
            | Kind::Button { .. }
            | Kind::Toggle { .. }
            | Kind::Choice { .. }
            | Kind::TextField { .. }
    )
}

impl Ui {
    /// An empty UI over a 0x0 view; give it the view with [`Ui::set_viewport`].
    pub fn new(config: UiConfig, settings: UiSettings) -> Ui {
        let free_texts = config.texts.clone().collect();
        Ui {
            config,
            settings,
            full: Rect::default(),
            safe: Rect::default(),
            nodes: Vec::new(),
            screens: Vec::new(),
            stack: Vec::new(),
            focus: None,
            hover: None,
            press: None,
            mode: InputMode::Pointer,
            pointers: Vec::new(),
            ring: Ring::default(),
            ring_handles: Vec::new(),
            free_texts,
            removed_texts: Vec::new(),
            doomed: Vec::new(),
            held: [0; 4],
            editing: None,
            composition: Composition::default(),
        }
    }

    pub fn theme(&self) -> &Theme {
        &self.config.theme
    }

    pub fn settings(&self) -> UiSettings {
        self.settings
    }

    /// New UI scale and text size; the next step lays everything out again.
    pub fn set_settings(&mut self, settings: UiSettings) {
        self.settings = settings;
    }

    /// The whole view (for backdrops) and its safe part (where screens are laid out).
    pub fn set_area(&mut self, full: Rect, safe: Rect) {
        self.full = full;
        self.safe = safe;
    }

    /// [`Ui::set_area`] from the host's viewport: the view, and its safe rectangle.
    pub fn set_viewport(&mut self, viewport: &Viewport) {
        let (x, y, w, h) = viewport.safe_rect();
        self.set_area(
            Rect::new(0.0, 0.0, viewport.width, viewport.height),
            Rect::new(x, y, w, h),
        );
    }

    pub fn mode(&self) -> InputMode {
        self.mode
    }

    /// Sets the mode, for a game that knows better (for example a pad just connected).
    pub fn set_mode(&mut self, mode: InputMode) {
        self.mode = mode;
    }

    pub fn focused(&self) -> Option<WidgetId> {
        self.focus
    }

    pub fn hovered(&self) -> Option<WidgetId> {
        self.hover
    }

    /// The open screens, bottom to top.
    pub fn stack(&self) -> &[ScreenId] {
        &self.stack
    }

    pub(crate) fn node(&self, id: WidgetId) -> &Node {
        self.nodes[id.0 as usize]
            .as_ref()
            .unwrap_or_else(|| panic!("{id:?} was removed"))
    }

    pub(crate) fn node_mut(&mut self, id: WidgetId) -> &mut Node {
        self.nodes[id.0 as usize]
            .as_mut()
            .unwrap_or_else(|| panic!("{id:?} was removed"))
    }

    pub(crate) fn screen(&self, id: ScreenId) -> &Screen {
        self.screens[id.0 as usize]
            .as_ref()
            .unwrap_or_else(|| panic!("{id:?} was removed"))
    }

    pub(crate) fn screen_mut(&mut self, id: ScreenId) -> &mut Screen {
        self.screens[id.0 as usize]
            .as_mut()
            .unwrap_or_else(|| panic!("{id:?} was removed"))
    }

    pub fn contains(&self, id: WidgetId) -> bool {
        self.nodes.get(id.0 as usize).is_some_and(Option::is_some)
    }

    /// A new screen, closed, with a root group filling the safe area. Add widgets under
    /// [`Ui::root`].
    pub fn add_screen(&mut self, spec: ScreenSpec) -> ScreenId {
        let id = ScreenId(self.screens.len() as u32);
        let root = self.push_node(Spec::group().fill(Insets::ZERO), None, id);
        self.screens.push(Some(Screen {
            root,
            spec,
            remembered: None,
            backdrop: Vec::new(),
            rebuild: true,
            layer: None,
        }));
        id
    }

    pub fn root(&self, screen: ScreenId) -> WidgetId {
        self.screen(screen).root
    }

    /// The widget focused when `screen` first opens.
    pub fn set_default_focus(&mut self, screen: ScreenId, widget: WidgetId) {
        self.screen_mut(screen).spec.default_focus = Some(widget);
    }

    fn push_node(&mut self, spec: Spec, parent: Option<WidgetId>, screen: ScreenId) -> WidgetId {
        let text = has_text(&spec.kind).then(|| self.take_text());
        let id = WidgetId(self.nodes.len() as u32);
        self.nodes.push(Some(Node {
            spec,
            parent,
            children: Vec::new(),
            screen,
            rect: Rect::default(),
            shown: false,
            text,
            sent: None,
            handles: Vec::new(),
        }));
        id
    }

    fn take_text(&mut self) -> TextId {
        let id = self
            .free_texts
            .pop_first()
            .expect("the UI ran out of text ids: give UiConfig::texts a larger range");
        TextId(id)
    }

    fn give_back_text(&mut self, id: TextId) {
        self.free_texts.insert(id.0);
        self.removed_texts.push(id);
    }

    /// Adds `spec` as the last child of `parent`.
    pub fn add(&mut self, parent: WidgetId, spec: Spec) -> WidgetId {
        let screen = self.node(parent).screen;
        let id = self.push_node(spec, Some(parent), screen);
        self.node_mut(parent).children.push(id);
        self.screen_mut(screen).rebuild = true;
        id
    }

    /// Removes a widget and everything under it. A screen's root can't be removed.
    pub fn remove(&mut self, id: WidgetId) {
        let node = self.node(id);
        let parent = node.parent.expect("a screen's root can't be removed");
        let screen = node.screen;
        self.node_mut(parent).children.retain(|&c| c != id);
        self.drop_subtree(id);
        self.screen_mut(screen).rebuild = true;
    }

    fn drop_subtree(&mut self, id: WidgetId) {
        let node = self.nodes[id.0 as usize].take().expect("a live widget");
        for child in &node.children {
            self.drop_subtree(*child);
        }
        if let Some(text) = node.text {
            self.give_back_text(text);
        }
        self.doomed.extend(node.handles);
        if self.focus == Some(id) {
            self.focus = None;
        }
        if self.editing.is_some_and(|e| e.id == id) {
            self.editing = None;
            self.composition = Composition::default();
        }
        if self.hover == Some(id) {
            self.hover = None;
        }
        if let Some(press) = &mut self.press
            && press.widget == Some(id)
        {
            press.widget = None;
            press.cancelled = true;
        }
        for screen in self.screens.iter_mut().flatten() {
            if screen.remembered == Some(id) {
                screen.remembered = None;
            }
        }
    }

    pub fn spec(&self, id: WidgetId) -> &Spec {
        &self.node(id).spec
    }

    /// Replaces a widget's spec, keeping its children, focus and place in the tree.
    pub fn set_spec(&mut self, id: WidgetId, spec: Spec) {
        let had = has_text(&self.node(id).spec.kind);
        let wants = has_text(&spec.kind);
        if had && !wants {
            let text = self.node_mut(id).text.take();
            if let Some(text) = text {
                self.give_back_text(text);
            }
            self.node_mut(id).sent = None;
        } else if wants && !had {
            let text = self.take_text();
            self.node_mut(id).text = Some(text);
        }
        let screen = self.node(id).screen;
        self.node_mut(id).spec = spec;
        // A different kind or background draws a different number of pieces.
        self.screen_mut(screen).rebuild = true;
    }

    /// Changes a label's, button's or toggle's text, or a text field's (cut to its max length;
    /// a caret past the new end moves to it).
    pub fn set_text(&mut self, id: WidgetId, text: &str) {
        match &mut self.node_mut(id).spec.kind {
            Kind::Label { text: t, .. }
            | Kind::Button { text: t }
            | Kind::Toggle { text: t, .. } => {
                *t = text.to_string();
            }
            Kind::TextField {
                text: t, max_len, ..
            } => {
                *t = text.chars().take(*max_len).collect();
                let length = t.chars().count();
                if let Some(editing) = &mut self.editing
                    && editing.id == id
                {
                    editing.caret = editing.caret.min(length);
                }
            }
            _ => {}
        }
    }

    pub fn set_enabled(&mut self, id: WidgetId, enabled: bool) {
        self.node_mut(id).spec.enabled = enabled;
    }

    pub fn set_visible(&mut self, id: WidgetId, visible: bool) {
        self.node_mut(id).spec.visible = visible;
    }

    pub fn toggle_on(&self, id: WidgetId) -> Option<bool> {
        match self.node(id).spec.kind {
            Kind::Toggle { on, .. } => Some(on),
            _ => None,
        }
    }

    pub fn slider_value(&self, id: WidgetId) -> Option<f64> {
        match self.node(id).spec.kind {
            Kind::Slider { value, .. } => Some(value),
            _ => None,
        }
    }

    pub fn choice_index(&self, id: WidgetId) -> Option<usize> {
        match self.node(id).spec.kind {
            Kind::Choice { index, .. } => Some(index),
            _ => None,
        }
    }

    pub fn list_scroll(&self, id: WidgetId) -> Option<f64> {
        match self.node(id).spec.kind {
            Kind::List { scroll, .. } => Some(scroll),
            _ => None,
        }
    }

    /// Scrolls a list (clamped to its content when next laid out).
    pub fn set_list_scroll(&mut self, id: WidgetId, to: f64) {
        if let Kind::List { scroll, .. } = &mut self.node_mut(id).spec.kind {
            *scroll = to;
        }
    }

    /// Where a widget was last laid out, in logical pixels.
    pub fn rect(&self, id: WidgetId) -> Rect {
        self.node(id).rect
    }

    /// Whether a widget is drawn: it and its parents visible, on an open screen, and not
    /// scrolled out of a list.
    pub fn is_shown(&self, id: WidgetId) -> bool {
        let node = self.node(id);
        node.shown && self.stack.contains(&node.screen)
    }

    pub fn children(&self, id: WidgetId) -> &[WidgetId] {
        &self.node(id).children
    }

    /// The immediate-style builder for lists that change: `items` become `list`'s children in
    /// order. A child whose key matches one already there keeps its widget (and so its focus
    /// and hover); the others are made new, and children not given again are removed. If the
    /// focused child goes, focus moves to the child now at its place (or the last).
    pub fn set_list(&mut self, list: WidgetId, items: Vec<Spec>) {
        let old = self.node(list).children.clone();
        let focused_at = self.focus.and_then(|f| old.iter().position(|&c| c == f));
        let mut unused: Vec<Option<WidgetId>> = old.iter().copied().map(Some).collect();
        let mut children = Vec::with_capacity(items.len());
        for spec in items {
            let reuse = unused
                .iter_mut()
                .find(|slot| slot.is_some_and(|c| self.node(c).spec.key == spec.key))
                .and_then(Option::take);
            let id = match reuse {
                Some(id) => {
                    if self.node(id).spec != spec {
                        self.set_spec(id, spec);
                    }
                    id
                }
                None => {
                    let screen = self.node(list).screen;
                    self.push_node(spec, Some(list), screen)
                }
            };
            children.push(id);
        }
        for id in unused.into_iter().flatten() {
            self.drop_subtree(id);
        }
        let screen = self.node(list).screen;
        if children != old {
            self.screen_mut(screen).rebuild = true;
        }
        self.node_mut(list).children = children.clone();
        if self.focus.is_none()
            && let Some(at) = focused_at
            && !children.is_empty()
        {
            let id = children[at.min(children.len() - 1)];
            if self.is_focusable(id) {
                self.focus = Some(id);
            }
        }
    }

    // Screens.

    /// Opens `screen` on top. It takes input; focus returns to the widget it last had, else
    /// its default, else its first focusable widget.
    pub fn open(&mut self, screen: ScreenId) {
        if self.stack.contains(&screen) {
            return;
        }
        self.remember();
        self.stack.push(screen);
        self.press = None;
        self.hover = None;
        self.restore();
        self.ring_jump();
    }

    /// Closes the top screen and returns it; the one below takes input again.
    pub fn close(&mut self) -> Option<ScreenId> {
        self.remember();
        let closed = self.stack.pop()?;
        self.press = None;
        self.hover = None;
        self.restore();
        self.ring_jump();
        Some(closed)
    }

    pub fn top(&self) -> Option<ScreenId> {
        self.stack.last().copied()
    }

    fn remember(&mut self) {
        if let Some(top) = self.top() {
            let focus = self.focus;
            self.screen_mut(top).remembered = focus;
        }
    }

    fn restore(&mut self) {
        self.focus = None;
        let Some(top) = self.top() else {
            return;
        };
        let screen = self.screen(top);
        let wanted = [screen.remembered, screen.spec.default_focus];
        self.focus = wanted
            .into_iter()
            .flatten()
            .find(|&id| self.contains(id) && self.is_focusable(id))
            .or_else(|| self.focusables(top).first().copied());
    }

    /// Focuses `id` (it must be focusable on the top screen to take).
    pub fn focus(&mut self, id: WidgetId) {
        if self.is_focusable(id) && self.focus != Some(id) {
            self.focus = Some(id);
            self.ring_glide();
            self.reveal(id);
        }
    }

    /// Whether keys and pads can focus `id`: interactive, enabled, visible with its parents,
    /// and on the top screen.
    pub(crate) fn is_focusable(&self, id: WidgetId) -> bool {
        if !self.contains(id) {
            return false;
        }
        let node = self.node(id);
        if Some(node.screen) != self.top() || !node.spec.kind.is_interactive() || !node.spec.enabled
        {
            return false;
        }
        let mut at = Some(id);
        while let Some(n) = at {
            let node = self.node(n);
            if !node.spec.visible {
                return false;
            }
            at = node.parent;
        }
        true
    }

    /// The focusable widgets of `screen`, in tree order (depth-first, parents first).
    pub(crate) fn focusables(&self, screen: ScreenId) -> Vec<WidgetId> {
        let mut out = Vec::new();
        let mut stack = vec![self.screen(screen).root];
        while let Some(id) = stack.pop() {
            let node = self.node(id);
            if !node.spec.visible {
                continue;
            }
            if node.spec.kind.is_interactive() && node.spec.enabled && node.screen == screen {
                out.push(id);
            }
            stack.extend(node.children.iter().rev());
        }
        if Some(screen) != self.top() {
            out.clear();
        }
        out
    }

    /// Every widget of `screen` in tree order.
    pub(crate) fn tree(&self, screen: ScreenId) -> Vec<WidgetId> {
        let mut out = Vec::new();
        let mut stack = vec![self.screen(screen).root];
        while let Some(id) = stack.pop() {
            out.push(id);
            stack.extend(self.node(id).children.iter().rev());
        }
        out
    }

    // The fixed step.

    /// One fixed step: lays out, applies the step's pointers and the game's bound actions to
    /// the top screen, moves the focus ring, and lays out again. Returns what happened.
    pub fn step<A: Copy + Ord>(
        &mut self,
        input: &InputFrame<A>,
        bindings: &UiBindings<A>,
        fonts: &Fonts,
    ) -> Vec<UiEvent> {
        self.layout(fonts);
        // The ring follows its widget wherever layout moved it.
        if let Some(to) = self.ring_target() {
            self.ring.to = to;
        }
        let mut events = Vec::new();
        self.pointer_step(input, &mut events);
        // A field being edited takes the step's text, and its confirm, back and sideways
        // actions; moving up, down or along the tab order leaves it and goes on below.
        if !self.text_step(input, bindings, &mut events) {
            self.navigate_step(input, bindings, &mut events);
        }
        self.layout(fonts);
        self.ring_step();
        events
    }

    fn top_hit(&self, at: (f64, f64)) -> Option<WidgetId> {
        let top = self.top()?;
        self.tree(top).into_iter().rev().find(|&id| {
            let node = self.node(id);
            node.shown
                && node.spec.enabled
                && node.spec.kind.is_interactive()
                && node.rect.contains(at)
        })
    }

    fn list_at(&self, at: (f64, f64)) -> Option<WidgetId> {
        let top = self.top()?;
        self.tree(top).into_iter().rev().find(|&id| {
            let node = self.node(id);
            node.shown && matches!(node.spec.kind, Kind::List { .. }) && node.rect.contains(at)
        })
    }

    /// Every sub-rectangle the UI draws from, for the gutter lint
    /// (`engine_render::atlas::AtlasBuilder::gutter_lints`, `DECISIONS.md`, 2026-11-12, "Track
    /// G, M2's demo: bleed between packed pieces"): the theme's ([`Theme::sources`]), then each
    /// screen's backdrop, then each widget's image and background, hidden ones too, in the
    /// order added. A nine-slice counts as its whole source. A game checks them once at load,
    /// after building its screens.
    pub fn sources(&self) -> Vec<(TextureId, Source)> {
        let mut sources = self.config.theme.sources();
        let backdrops = self.screens.iter().flatten();
        sources.extend(
            backdrops
                .filter_map(|screen| screen.spec.backdrop)
                .map(|b| (b.texture, b.source)),
        );
        for node in self.nodes.iter().flatten() {
            if let Kind::Image { sprite, .. } = &node.spec.kind {
                sources.push((sprite.texture, sprite.source));
            }
            if let Kind::TextField { look, .. } = &node.spec.kind {
                sources.push((look.caret.texture, look.caret.source));
                sources.push((look.underline.texture, look.underline.source));
            }
            if let Some(background) = &node.spec.background {
                sources.push((background.texture, background.source));
            }
        }
        sources
    }

    /// Where a finger landing would be the UI's: the top screen's shown, enabled, interactive
    /// widgets and its shown lists (what a press starts on), as last laid out, in tree order.
    /// A game passes these to its on-screen controls after each step
    /// (`TouchControls::set_reserved`), so the UI gets a finger first (`DECISIONS.md`, "Track
    /// G wave 2: M2 ...": fingers belong first to the UI, then the controls).
    pub fn pointer_areas(&self) -> Vec<Area> {
        let Some(top) = self.top() else {
            return Vec::new();
        };
        self.tree(top)
            .into_iter()
            .filter_map(|id| {
                let node = self.node(id);
                let takes = node.shown
                    && (matches!(node.spec.kind, Kind::List { .. })
                        || (node.spec.enabled && node.spec.kind.is_interactive()));
                let rect = node.rect;
                takes.then(|| Area::new(rect.x, rect.y, rect.width, rect.height))
            })
            .collect()
    }

    fn pointer_step<A: Copy + Ord>(&mut self, input: &InputFrame<A>, events: &mut Vec<UiEvent>) {
        let current = input.pointers().to_vec();
        let previous = std::mem::take(&mut self.pointers);
        let before = |id: u64| previous.iter().find(|p| p.id == id).copied();
        for p in &current {
            let prev = before(p.id);
            let changed = prev.is_none_or(|q| q.x != p.x || q.y != p.y || q.buttons != p.buttons);
            match p.kind {
                PointerKind::Mouse | PointerKind::Pen if changed => self.mode = InputMode::Pointer,
                PointerKind::Touch if prev.is_none() => self.mode = InputMode::Touch,
                _ => {}
            }
        }
        let presses: Vec<PointerPress> = input
            .pointer_presses()
            .iter()
            .copied()
            .filter(|e| e.button == MouseButton::Left)
            .collect();
        // A tap shorter than a step has no pointer left in the frame, only its presses.
        for e in &presses {
            match e.kind {
                PointerKind::Touch if e.down => self.mode = InputMode::Touch,
                PointerKind::Mouse | PointerKind::Pen if e.down => self.mode = InputMode::Pointer,
                _ => {}
            }
        }
        if self.top().is_none() {
            self.pointers = current;
            return;
        }
        // Hover: the mouse or pen, in pointer mode.
        self.hover = if self.mode == InputMode::Pointer {
            current
                .iter()
                .find(|p| p.kind != PointerKind::Touch)
                .and_then(|p| self.top_hit((p.x, p.y)))
        } else {
            None
        };
        // The step's presses and releases, in order, where they happened.
        for e in &presses {
            let at = (e.x, e.y);
            if e.down {
                if self.press.is_none() {
                    self.start_press(e.id, at, events);
                }
            } else if let Some(press) = self.press.filter(|p| p.pointer == e.id) {
                let press = self.track(press, at, events);
                self.release(press, at, events);
            }
        }
        // A press still held follows its pointer; one whose pointer went without lifting (a
        // cancelled touch) is cancelled.
        if let Some(press) = self.press {
            match current.iter().find(|p| p.id == press.pointer) {
                Some(p) => {
                    let press = self.track(press, (p.x, p.y), events);
                    self.press = Some(press);
                }
                None => self.press = None,
            }
        }
        // The wheel scrolls the list under the mouse.
        let (_, dy) = input.wheel();
        if dy != 0.0
            && let Some(mouse) = current.iter().find(|p| p.kind != PointerKind::Touch)
            && let Some(list) = self.list_at((mouse.x, mouse.y))
        {
            let scroll = self.list_scroll(list).unwrap_or(0.0) + dy;
            self.set_list_scroll(list, scroll);
        }
        self.pointers = current;
    }

    /// A press lands at `at`: on the widget under it, and the list it is in (for dragging).
    fn start_press(&mut self, pointer: u64, at: (f64, f64), events: &mut Vec<UiEvent>) {
        let widget = self.top_hit(at);
        let list = self.list_at(at);
        if widget.is_none() && list.is_none() {
            return;
        }
        self.press = Some(Press {
            pointer,
            widget,
            list,
            start: at,
            last: at,
            cancelled: false,
        });
        if let Some(w) = widget
            && matches!(self.node(w).spec.kind, Kind::Slider { .. })
        {
            self.slide_to(w, at.0, events);
        }
    }

    /// A press's pointer is at `at`: a slider follows it; anything else is cancelled once it
    /// moves past the drag allowance, and then drags its list.
    fn track(&mut self, mut press: Press, at: (f64, f64), events: &mut Vec<UiEvent>) -> Press {
        let slider = press
            .widget
            .filter(|&w| self.contains(w))
            .filter(|&w| matches!(self.node(w).spec.kind, Kind::Slider { .. }));
        if let Some(slider) = slider {
            self.slide_to(slider, at.0, events);
        } else {
            let (dx, dy) = (at.0 - press.start.0, at.1 - press.start.1);
            let allowance = self.config.theme.drag_cancel * self.settings.ui_scale();
            if (dx * dx + dy * dy).sqrt() > allowance {
                press.cancelled = true;
            }
            if press.cancelled
                && let Some(list) = press.list
                && self.contains(list)
            {
                let by = press.last.1 - at.1;
                let scroll = self.list_scroll(list).unwrap_or(0.0) + by;
                self.set_list_scroll(list, scroll);
            }
        }
        press.last = at;
        press
    }

    fn release(&mut self, press: Press, at: (f64, f64), events: &mut Vec<UiEvent>) {
        self.press = None;
        let Some(widget) = press.widget else {
            return;
        };
        if press.cancelled || !self.contains(widget) {
            return;
        }
        let node = self.node(widget);
        let rect = node.rect;
        if matches!(node.spec.kind, Kind::Slider { .. }) || !rect.contains(at) {
            return;
        }
        if self.is_focusable(widget) && self.focus != Some(widget) {
            self.focus = Some(widget);
            self.ring_jump();
            events.push(UiEvent::FocusMoved(widget));
        }
        let left_half = at.0 < rect.center().0;
        self.activate(widget, Some(left_half), events);
    }

    /// Acts on a widget: a button activates, a toggle flips, a choice steps (left or right by
    /// where it was pressed; `None`, from a confirm, does nothing to it).
    fn activate(&mut self, id: WidgetId, left: Option<bool>, events: &mut Vec<UiEvent>) {
        if matches!(self.node(id).spec.kind, Kind::TextField { .. }) {
            if self.editing.is_none_or(|e| e.id != id) {
                self.begin_editing(id);
                events.push(UiEvent::TextStarted(id));
            }
            return;
        }
        let is_choice = matches!(self.node(id).spec.kind, Kind::Choice { .. });
        if is_choice {
            if let Some(left) = left {
                self.step_choice(id, if left { -1 } else { 1 }, events);
            }
            return;
        }
        match &mut self.node_mut(id).spec.kind {
            Kind::Button { .. } => events.push(UiEvent::Activated(id)),
            Kind::Toggle { on, .. } => {
                *on = !*on;
                events.push(UiEvent::Toggled(id, *on));
            }
            _ => {}
        }
    }

    fn step_choice(&mut self, id: WidgetId, by: i64, events: &mut Vec<UiEvent>) {
        if let Kind::Choice { options, index } = &mut self.node_mut(id).spec.kind {
            let last = options.len().saturating_sub(1) as i64;
            let to = (*index as i64 + by).clamp(0, last) as usize;
            if to != *index {
                *index = to;
                events.push(UiEvent::ChoiceChanged(id, to));
            }
        }
    }

    fn step_slider(&mut self, id: WidgetId, by: f64, events: &mut Vec<UiEvent>) {
        if let Kind::Slider { value, step, .. } = self.node(id).spec.kind {
            self.set_slider(id, value + by * step, events);
        }
    }

    /// Sets a slider's value, snapped to its steps from `min` and clamped.
    fn set_slider(&mut self, id: WidgetId, to: f64, events: &mut Vec<UiEvent>) {
        if let Kind::Slider {
            value,
            min,
            max,
            step,
        } = &mut self.node_mut(id).spec.kind
        {
            let snapped = if *step > 0.0 {
                *min + ((to - *min) / *step).round() * *step
            } else {
                to
            };
            let clamped = snapped.clamp(min.min(*max), max.max(*min));
            if clamped != *value {
                *value = clamped;
                events.push(UiEvent::SliderChanged(id, clamped));
            }
        }
    }

    /// A slider pressed or dragged at `x`: its knob's centre follows.
    fn slide_to(&mut self, id: WidgetId, x: f64, events: &mut Vec<UiEvent>) {
        let (min, max) = match self.node(id).spec.kind {
            Kind::Slider { min, max, .. } => (min, max),
            _ => return,
        };
        let rect = self
            .node(id)
            .rect
            .inset(self.scaled(self.node(id).spec.padding));
        let knob = self.config.theme.slider.knob_size * self.settings.ui_scale();
        let (x0, x1) = (rect.x + knob / 2.0, rect.right() - knob / 2.0);
        let t = if x1 > x0 {
            ((x - x0) / (x1 - x0)).clamp(0.0, 1.0)
        } else {
            0.0
        };
        self.set_slider(id, min + t * (max - min), events);
    }

    pub(crate) fn scaled(&self, insets: Insets) -> Insets {
        let s = self.settings.ui_scale();
        Insets {
            top: insets.top * s,
            right: insets.right * s,
            bottom: insets.bottom * s,
            left: insets.left * s,
        }
    }

    /// Which directions act this step: a new press at once, then, while it stays held, after
    /// the repeat's delay and at each interval after it.
    fn repeat_step<A: Copy + Ord>(
        &mut self,
        input: &InputFrame<A>,
        directions: &[(A, Direction); 4],
    ) -> [bool; 4] {
        let step = self.config.step_seconds;
        let in_steps = |seconds: f64| -> u32 {
            if step > 0.0 && seconds.is_finite() {
                (seconds / step).round().max(1.0) as u32
            } else {
                1
            }
        };
        let repeat = self.config.repeat;
        let delay = in_steps(repeat.delay);
        let every = (repeat.every > 0.0).then(|| in_steps(repeat.every));
        let mut fires = [false; 4];
        for (i, &(action, _)) in directions.iter().enumerate() {
            if input.presses(action) > 0 {
                self.held[i] = 0;
                fires[i] = true;
            } else if input.held(action) {
                self.held[i] = self.held[i].saturating_add(1);
                let held = self.held[i];
                fires[i] = every
                    .is_some_and(|every| held >= delay && (held - delay).is_multiple_of(every));
            } else {
                self.held[i] = 0;
            }
        }
        fires
    }

    fn navigate_step<A: Copy + Ord>(
        &mut self,
        input: &InputFrame<A>,
        b: &UiBindings<A>,
        events: &mut Vec<UiEvent>,
    ) {
        let pressed = |a: A| input.presses(a) > 0;
        let optional = |a: Option<A>| a.is_some_and(pressed);
        let directions = [
            (b.up, Direction::Up),
            (b.down, Direction::Down),
            (b.left, Direction::Left),
            (b.right, Direction::Right),
        ];
        let fires = self.repeat_step(input, &directions);
        let any = fires.iter().any(|&f| f)
            || pressed(b.confirm)
            || pressed(b.back)
            || optional(b.next)
            || optional(b.previous);
        let Some(top) = self.top() else {
            return;
        };
        if !any {
            return;
        }
        if self.focus.is_none_or(|f| !self.is_focusable(f)) {
            self.restore();
            self.ring_jump();
        }
        if self.mode != InputMode::Navigate {
            // The first press reveals the focus without acting.
            self.mode = InputMode::Navigate;
            self.ring_jump();
            return;
        }
        if pressed(b.back) {
            events.push(UiEvent::Back(top));
        }
        if pressed(b.confirm)
            && let Some(focus) = self.focus
        {
            self.activate(focus, None, events);
        }
        for (i, (_, direction)) in directions.into_iter().enumerate() {
            if !fires[i] {
                continue;
            }
            let Some(focus) = self.focus else {
                break;
            };
            let sideways = matches!(direction, Direction::Left | Direction::Right);
            let by = if direction == Direction::Left { -1 } else { 1 };
            match self.node(focus).spec.kind {
                Kind::Slider { .. } if sideways => self.step_slider(focus, by as f64, events),
                Kind::Choice { .. } if sideways => self.step_choice(focus, by, events),
                _ => self.move_focus(direction, events),
            }
        }
        if optional(b.next) {
            self.tab(1, events);
        }
        if optional(b.previous) {
            self.tab(-1, events);
        }
    }

    fn move_focus(&mut self, direction: Direction, events: &mut Vec<UiEvent>) {
        let (Some(focus), Some(top)) = (self.focus, self.top()) else {
            return;
        };
        let target = match self.node(focus).spec.neighbours[direction.index()] {
            Some(Neighbour::Stop) => None,
            Some(Neighbour::To(id)) => self.is_focusable(id).then_some(id),
            None => {
                let candidates: Vec<WidgetId> = self
                    .focusables(top)
                    .into_iter()
                    .filter(|&id| id != focus)
                    .collect();
                let rects: Vec<Rect> = candidates.iter().map(|&id| self.node(id).rect).collect();
                let wrap = self.screen(top).spec.wrap;
                focus::nearest(&self.node(focus).rect, direction, &rects, wrap)
                    .map(|i| candidates[i])
            }
        };
        if let Some(to) = target
            && to != focus
        {
            self.focus = Some(to);
            self.ring_glide();
            self.reveal(to);
            events.push(UiEvent::FocusMoved(to));
        }
    }

    fn tab(&mut self, by: i64, events: &mut Vec<UiEvent>) {
        let (Some(focus), Some(top)) = (self.focus, self.top()) else {
            return;
        };
        let order = self.focusables(top);
        let Some(at) = order.iter().position(|&id| id == focus) else {
            return;
        };
        let n = order.len() as i64;
        let to = at as i64 + by;
        let to = if self.screen(top).spec.wrap {
            to.rem_euclid(n)
        } else if (0..n).contains(&to) {
            to
        } else {
            return;
        };
        let id = order[to as usize];
        if id != focus {
            self.focus = Some(id);
            self.ring_glide();
            self.reveal(id);
            events.push(UiEvent::FocusMoved(id));
        }
    }

    /// Scrolls the lists around `id` so it is wholly inside each.
    fn reveal(&mut self, id: WidgetId) {
        let rect = self.node(id).rect;
        let mut at = self.node(id).parent;
        while let Some(parent) = at {
            if let Kind::List { scroll, .. } = self.node(parent).spec.kind {
                let content = self
                    .node(parent)
                    .rect
                    .inset(self.scaled(self.node(parent).spec.padding));
                let by = if rect.y < content.y {
                    rect.y - content.y
                } else if rect.bottom() > content.bottom() {
                    (rect.bottom() - content.bottom()).min(rect.y - content.y)
                } else {
                    0.0
                };
                if by != 0.0 {
                    self.set_list_scroll(parent, scroll + by);
                }
            }
            at = self.node(parent).parent;
        }
    }

    // The focus ring.

    /// Where the ring is drawn now.
    pub(crate) fn ring_rect(&self) -> Rect {
        let steps = self.config.theme.ring_steps;
        if steps == 0 || self.ring.step >= steps {
            return self.ring.to;
        }
        let t = ease::out_cubic(self.ring.step as f64 / steps as f64);
        let (a, b) = (self.ring.from, self.ring.to);
        let mix = |p: f64, q: f64| p + (q - p) * t;
        Rect::new(
            mix(a.x, b.x),
            mix(a.y, b.y),
            mix(a.width, b.width),
            mix(a.height, b.height),
        )
    }

    fn ring_target(&self) -> Option<Rect> {
        let focus = self.focus?;
        let margin = self.config.theme.ring_margin * self.settings.ui_scale();
        Some(self.node(focus).rect.outset(margin))
    }

    /// The ring glides from where it is to the newly focused widget.
    fn ring_glide(&mut self) {
        self.ring.from = self.ring_rect();
        self.ring.step = 0;
    }

    /// The ring jumps to the focused widget.
    fn ring_jump(&mut self) {
        self.ring.step = self.config.theme.ring_steps;
        if let Some(to) = self.ring_target() {
            self.ring.to = to;
            self.ring.from = to;
        }
    }

    fn ring_step(&mut self) {
        if let Some(to) = self.ring_target() {
            self.ring.to = to;
        }
        if self.ring.step < self.config.theme.ring_steps {
            self.ring.step += 1;
        }
    }

    /// Whether the focus ring is drawn: navigating, with a focused widget.
    pub fn ring_shown(&self) -> bool {
        self.mode == InputMode::Navigate && self.focus.is_some()
    }

    /// Where the focus ring is drawn, if it is.
    pub fn ring(&self) -> Option<Rect> {
        self.ring_shown().then(|| self.ring_rect())
    }
}

impl StateHash for Rect {
    fn hash_state(&self, hasher: &mut StateHasher) {
        (self.x, self.y).hash_state(hasher);
        (self.width, self.height).hash_state(hasher);
    }
}

fn hash_option<T: StateHash>(value: &Option<T>, hasher: &mut StateHasher) {
    match value {
        None => 0u8.hash_state(hasher),
        Some(v) => {
            1u8.hash_state(hasher);
            v.hash_state(hasher);
        }
    }
}

impl StateHash for WidgetId {
    fn hash_state(&self, hasher: &mut StateHasher) {
        self.0.hash_state(hasher);
    }
}

impl StateHash for ScreenId {
    fn hash_state(&self, hasher: &mut StateHasher) {
        self.0.hash_state(hasher);
    }
}

/// The UI's state for replay goldens: mode, focus, hover, press, the screen stack and each
/// screen's remembered focus, every widget's value and place, the settings and area, and the
/// focus ring. Scene handles and text ids are not state.
impl StateHash for Ui {
    fn hash_state(&self, hasher: &mut StateHasher) {
        let mode: u8 = match self.mode {
            InputMode::Pointer => 0,
            InputMode::Touch => 1,
            InputMode::Navigate => 2,
        };
        mode.hash_state(hasher);
        hash_option(&self.focus, hasher);
        hash_option(&self.hover, hasher);
        match &self.press {
            None => 0u8.hash_state(hasher),
            Some(p) => {
                1u8.hash_state(hasher);
                p.pointer.hash_state(hasher);
                hash_option(&p.widget, hasher);
                hash_option(&p.list, hasher);
                p.start.hash_state(hasher);
                p.last.hash_state(hasher);
                p.cancelled.hash_state(hasher);
            }
        }
        self.stack.hash_state(hasher);
        for screen in &self.screens {
            match screen {
                None => 0u8.hash_state(hasher),
                Some(s) => {
                    1u8.hash_state(hasher);
                    hash_option(&s.remembered, hasher);
                }
            }
        }
        (self.nodes.len() as u64).hash_state(hasher);
        for node in &self.nodes {
            let Some(node) = node else {
                0u8.hash_state(hasher);
                continue;
            };
            1u8.hash_state(hasher);
            node.rect.hash_state(hasher);
            node.shown.hash_state(hasher);
            node.spec.enabled.hash_state(hasher);
            node.spec.visible.hash_state(hasher);
            match &node.spec.kind {
                Kind::Toggle { on, .. } => on.hash_state(hasher),
                Kind::Slider { value, .. } => value.hash_state(hasher),
                Kind::Choice { index, .. } => (*index as u64).hash_state(hasher),
                Kind::List { scroll, .. } => scroll.hash_state(hasher),
                Kind::TextField { text, .. } => {
                    let chars: Vec<u32> = text.chars().map(|c| c as u32).collect();
                    chars.hash_state(hasher);
                }
                _ => {}
            }
        }
        self.settings.ui_scale().hash_state(hasher);
        self.settings.text_size().hash_state(hasher);
        self.full.hash_state(hasher);
        self.safe.hash_state(hasher);
        self.ring.from.hash_state(hasher);
        self.ring.to.hash_state(hasher);
        self.ring.step.hash_state(hasher);
        self.held.hash_state(hasher);
        // Only while a field is edited, so a UI that never edits hashes as before text fields
        // existed and its goldens hold.
        if let Some(editing) = self.editing {
            editing.id.hash_state(hasher);
            (editing.caret as u64).hash_state(hasher);
            let chars: Vec<u32> = self.composition.text.chars().map(|c| c as u32).collect();
            chars.hash_state(hasher);
            match self.composition.caret {
                None => 0u8.hash_state(hasher),
                Some((start, end)) => {
                    1u8.hash_state(hasher);
                    (start as u64, end as u64).hash_state(hasher);
                }
            }
        }
    }
}
