//! The text field (track G; `DECISIONS.md`, 2026-11-15, "Track G, text input"): a one-line
//! field edited at a caret from the frame's typed text and editing keys
//! (`InputFrame::text`), which the host gives while the game wants text
//! (`Game::text_input`, passed [`Ui::text_input`]). A max length and the game's character
//! filter decide what it takes; the game's other rules on the whole text stay the game's.
//!
//! - **Editing starts** when the field is activated: a click or tap released on it, or the
//!   confirm action while it is focused. The caret starts at the end.
//! - **While editing,** typed characters go in at the caret, and Backspace, Delete, left,
//!   right, Home and End edit and move it. The field takes the step's confirm, back and
//!   sideways actions.
//! - **Editing ends** ([`UiEvent::TextEnded`]) on confirm, on back (without the screen's
//!   `Back`), when up, down, next or previous move focus away, when a press lands outside the
//!   field, and when the field is hidden, disabled or covered by another screen. The text
//!   stays as it is in every case.

use crate::spec::{Kind, WidgetId};
use crate::ui::{Editing, TextEnd, Ui, UiBindings, UiEvent};
use engine_platform::input::{Composition, InputFrame, MouseButton, TextArea, TextEdit, TextInput};

impl Ui {
    /// The text field being edited, if one is.
    pub fn editing(&self) -> Option<WidgetId> {
        self.editing.map(|e| e.id)
    }

    /// The caret of the field being edited, in characters from its start.
    pub fn caret(&self) -> Option<usize> {
        self.editing.map(|e| e.caret)
    }

    /// A text field's text (`None` for any other widget).
    pub fn field_text(&self, id: WidgetId) -> Option<&str> {
        match &self.node(id).spec.kind {
            Kind::TextField { text, .. } => Some(text),
            _ => None,
        }
    }

    /// What the input method is composing for the field being edited, from the step's frame
    /// (empty when nothing is, or no field is being edited). It isn't drawn yet.
    pub fn composition(&self) -> &Composition {
        &self.composition
    }

    /// Where the field being edited is, while one is: what the game gives the host as the text
    /// it wants (`Game::text_input`), so the host types keys as text and puts the input method
    /// beside it. `None` while no field is being edited.
    pub fn text_input(&self) -> Option<TextArea> {
        let editing = self.editing?;
        let rect = self.node(editing.id).rect;
        Some(TextArea {
            x: rect.x,
            y: rect.y,
            width: rect.width,
            height: rect.height,
        })
    }

    /// Where a tap could start editing a field, ahead of time: the top screen's shown, enabled
    /// text fields, as last laid out, in tree order. The game gives these to the host every
    /// frame (`Game::text_field_areas`), so on the web the canvas focuses its hidden input
    /// inside the tap itself, which an iPhone needs to open its keyboard (`DECISIONS.md`,
    /// 2026-11-15, "Track G, text input as built, and the web keyboard", answer 2).
    pub fn text_field_areas(&self) -> Vec<TextArea> {
        let Some(top) = self.top() else {
            return Vec::new();
        };
        self.tree(top)
            .into_iter()
            .filter(|&id| {
                let node = self.node(id);
                node.shown && node.spec.enabled && matches!(node.spec.kind, Kind::TextField { .. })
            })
            .map(|id| {
                let rect = self.node(id).rect;
                TextArea {
                    x: rect.x,
                    y: rect.y,
                    width: rect.width,
                    height: rect.height,
                }
            })
            .collect()
    }

    /// Focuses a text field and starts editing it, caret at the end, as activating it would,
    /// for a game that wants typing to begin at once (a name screen). Nothing for a widget that
    /// isn't a focusable text field. No event is reported.
    pub fn start_editing(&mut self, id: WidgetId) {
        if !self.is_focusable(id) || !matches!(self.node(id).spec.kind, Kind::TextField { .. }) {
            return;
        }
        self.focus(id);
        self.begin_editing(id);
    }

    /// Stops editing, keeping the text. No event is reported.
    pub fn stop_editing(&mut self) {
        self.editing = None;
        self.composition = Composition::default();
    }

    /// What a text field shows: its text, with what the input method is composing put in at
    /// the caret while it is being edited.
    pub(crate) fn shown_field_text(&self, id: WidgetId) -> String {
        let text = self.field_text(id).unwrap_or("");
        match self.editing.filter(|e| e.id == id) {
            Some(editing) if !self.composition.text.is_empty() => {
                let mut shown: String = text.chars().take(editing.caret).collect();
                shown.push_str(&self.composition.text);
                shown.extend(text.chars().skip(editing.caret));
                shown
            }
            _ => text.to_string(),
        }
    }

    pub(crate) fn begin_editing(&mut self, id: WidgetId) {
        let caret = self.field_text(id).map_or(0, |t| t.chars().count());
        self.editing = Some(Editing { id, caret });
        self.composition = Composition::default();
    }

    fn end_editing(&mut self, end: TextEnd, events: &mut Vec<UiEvent>) {
        if let Some(editing) = self.editing.take() {
            events.push(UiEvent::TextEnded(editing.id, end));
        }
        self.composition = Composition::default();
    }

    /// The field being edited takes the step: its text and edits, and the confirm, back and
    /// sideways actions. Returns true when it took the step's actions, so navigation doesn't
    /// see them; false when no field is being edited, or editing ended in a way navigation
    /// goes on from (focus moving away).
    pub(crate) fn text_step<A: Copy + Ord>(
        &mut self,
        input: &InputFrame<A>,
        b: &UiBindings<A>,
        events: &mut Vec<UiEvent>,
    ) -> bool {
        let Some(editing) = self.editing else {
            return false;
        };
        let id = editing.id;
        if !self.is_focusable(id) || self.focus != Some(id) {
            self.end_editing(TextEnd::Away, events);
            return false;
        }
        let rect = self.node(id).rect;
        let outside = input
            .pointer_presses()
            .iter()
            .any(|p| p.down && p.button == MouseButton::Left && !rect.contains((p.x, p.y)));
        if outside {
            self.end_editing(TextEnd::Away, events);
            return false;
        }
        self.composition = input.composition().clone();
        if self.edit(id, input.text()) {
            events.push(UiEvent::TextChanged(id));
        }
        let pressed = |a: A| input.presses(a) > 0;
        if pressed(b.confirm) {
            self.end_editing(TextEnd::Confirm, events);
            return true;
        }
        if pressed(b.back) {
            self.end_editing(TextEnd::Back, events);
            return true;
        }
        let leaves = pressed(b.up)
            || pressed(b.down)
            || b.next.is_some_and(pressed)
            || b.previous.is_some_and(pressed);
        if leaves {
            self.end_editing(TextEnd::Away, events);
            return false;
        }
        true
    }

    /// Applies typed text and edits to field `id` at the caret; true if its text changed.
    fn edit(&mut self, id: WidgetId, typed: &[TextInput]) -> bool {
        let Some(editing) = self.editing else {
            return false;
        };
        let Kind::TextField {
            text,
            max_len,
            filter,
            ..
        } = &mut self.node_mut(id).spec.kind
        else {
            return false;
        };
        let mut chars: Vec<char> = text.chars().collect();
        let mut caret = editing.caret.min(chars.len());
        for &input in typed {
            match input {
                TextInput::Char(ch) => {
                    if chars.len() < *max_len && filter.is_none_or(|f| f.allows(ch)) {
                        chars.insert(caret, ch);
                        caret += 1;
                    }
                }
                TextInput::Edit(TextEdit::Backspace) => {
                    if caret > 0 {
                        caret -= 1;
                        chars.remove(caret);
                    }
                }
                TextInput::Edit(TextEdit::Delete) => {
                    if caret < chars.len() {
                        chars.remove(caret);
                    }
                }
                TextInput::Edit(TextEdit::Left) => caret = caret.saturating_sub(1),
                TextInput::Edit(TextEdit::Right) => caret = (caret + 1).min(chars.len()),
                TextInput::Edit(TextEdit::Home) => caret = 0,
                TextInput::Edit(TextEdit::End) => caret = chars.len(),
            }
        }
        let edited: String = chars.into_iter().collect();
        let changed = edited != *text;
        *text = edited;
        self.editing = Some(Editing { id, caret });
        changed
    }
}
