//! The web's hidden input on the page (track G; `DECISIONS.md`, 2026-11-15, "Track G, text
//! input as built, and the web keyboard"): a transparent `<input>` the window host keeps over
//! the field being edited, focused by the canvas's own tap handler when a tap lands on a field
//! the game reported, with its events turned into the engine's by [`crate::hidden_input`] and
//! queued for the next frame. The logic is there; this is only the page's side.

use crate::hidden_input::{
    CssArea, KeyDown, TapFocus, before_input, composition_end, composition_update, key_down,
    key_up, tap_lands,
};
use engine_platform::input::InputEvent;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use wasm_bindgen::JsCast;
use wasm_bindgen::closure::Closure;
use web_sys::{Event, EventTarget, HtmlCanvasElement, HtmlInputElement};

/// The hidden input's style: fixed over the page, invisible, and letting every pointer through
/// to the canvas underneath. Its text is 16 px, below which iPhones zoom in on focus (the
/// owner's row: unconfirmed).
pub const INPUT_STYLE: [(&str, &str); 12] = [
    ("position", "fixed"),
    ("opacity", "0"),
    ("font-size", "16px"),
    ("border", "0"),
    ("padding", "0"),
    ("margin", "0"),
    ("outline", "none"),
    ("background", "transparent"),
    ("color", "transparent"),
    ("caret-color", "transparent"),
    ("pointer-events", "none"),
    ("z-index", "0"),
];

/// What the page's listeners share with the frame.
#[derive(Default)]
struct Shared {
    queue: RefCell<Vec<InputEvent>>,
    areas: RefCell<Vec<CssArea>>,
    tap: RefCell<TapFocus>,
    composing: Cell<bool>,
    /// The host is moving focus to the input (so the canvas's blur isn't a focus loss).
    focusing: Cell<bool>,
    /// The host is moving focus back to the canvas.
    releasing: Cell<bool>,
    /// The input lost focus by the player's doing (a keyboard dismissed, a tap off the page).
    blurred: Cell<bool>,
    /// The input got focus back by the browser's doing (the window returned to it).
    refocused: Cell<bool>,
}

type Listener = (EventTarget, &'static str, Closure<dyn FnMut(Event)>);

/// The hidden input and its listeners, removed when it is dropped.
pub struct WebInput {
    input: HtmlInputElement,
    canvas: HtmlCanvasElement,
    shared: Rc<Shared>,
    listeners: Vec<Listener>,
}

impl Drop for WebInput {
    fn drop(&mut self) {
        for (target, kind, closure) in &self.listeners {
            let _ =
                target.remove_event_listener_with_callback(kind, closure.as_ref().unchecked_ref());
        }
        self.input.remove();
    }
}

fn listen(
    listeners: &mut Vec<Listener>,
    target: &EventTarget,
    kind: &'static str,
    handler: impl FnMut(Event) + 'static,
) {
    let closure = Closure::<dyn FnMut(Event)>::new(handler);
    let _ = target.add_event_listener_with_callback(kind, closure.as_ref().unchecked_ref());
    listeners.push((target.clone(), kind, closure));
}

impl WebInput {
    /// Appends the input to the page's body and listens on it and on `canvas`.
    pub fn new(canvas: HtmlCanvasElement) -> Option<WebInput> {
        let document = web_sys::window()?.document()?;
        let input: HtmlInputElement = document.create_element("input").ok()?.dyn_into().ok()?;
        input.set_type("text");
        for (name, value) in [
            ("autocomplete", "off"),
            ("autocorrect", "off"),
            ("spellcheck", "false"),
            ("enterkeyhint", "done"),
            ("aria-hidden", "true"),
            ("tabindex", "-1"),
        ] {
            let _ = input.set_attribute(name, value);
        }
        let style = input.style();
        for (property, value) in INPUT_STYLE {
            let _ = style.set_property(property, value);
        }
        document.body()?.append_child(&input).ok()?;
        let shared = Rc::new(Shared::default());
        let mut listeners = Vec::new();
        let target: &EventTarget = input.as_ref();

        let s = shared.clone();
        listen(&mut listeners, target, "keydown", move |e| {
            let Some(e) = e.dyn_ref::<web_sys::KeyboardEvent>() else {
                return;
            };
            let (code, key) = (e.code(), e.key());
            let handled = key_down(KeyDown {
                code: &code,
                key: &key,
                ctrl: e.ctrl_key(),
                meta: e.meta_key(),
                alt: e.alt_key(),
                composing: e.is_composing() || s.composing.get(),
                repeat: e.repeat(),
            });
            if handled.prevent {
                e.prevent_default();
            }
            s.queue.borrow_mut().extend(handled.events);
        });
        let s = shared.clone();
        listen(&mut listeners, target, "keyup", move |e| {
            if let Some(e) = e.dyn_ref::<web_sys::KeyboardEvent>() {
                s.queue.borrow_mut().extend(key_up(&e.code()));
            }
        });
        let s = shared.clone();
        listen(&mut listeners, target, "beforeinput", move |e| {
            let Some(e) = e.dyn_ref::<web_sys::InputEvent>() else {
                return;
            };
            let pasted = e
                .data_transfer()
                .and_then(|d| d.get_data("text/plain").ok());
            let data = e.data().or(pasted);
            let handled = before_input(
                &e.input_type(),
                data.as_deref(),
                e.is_composing() || s.composing.get(),
            );
            if handled.prevent {
                e.prevent_default();
            }
            s.queue.borrow_mut().extend(handled.events);
        });
        let s = shared.clone();
        listen(&mut listeners, target, "compositionstart", move |_| {
            s.composing.set(true);
        });
        let (s, field) = (shared.clone(), input.clone());
        listen(&mut listeners, target, "compositionupdate", move |e| {
            // The input's value is the composition (it is kept empty otherwise); the event's own
            // data is used before the value has caught up.
            let data = e
                .dyn_ref::<web_sys::CompositionEvent>()
                .and_then(|c| c.data())
                .unwrap_or_default();
            let value = field.value();
            let (text, selection) = if value.is_empty() {
                (data, None)
            } else {
                let start = field.selection_start().ok().flatten();
                let end = field.selection_end().ok().flatten();
                (value, start.zip(end))
            };
            s.queue
                .borrow_mut()
                .extend(composition_update(&text, selection));
        });
        let (s, field) = (shared.clone(), input.clone());
        listen(&mut listeners, target, "compositionend", move |e| {
            let data = e
                .dyn_ref::<web_sys::CompositionEvent>()
                .and_then(|c| c.data())
                .unwrap_or_default();
            s.composing.set(false);
            s.queue.borrow_mut().extend(composition_end(&data));
            field.set_value("");
        });
        let s = shared.clone();
        listen(&mut listeners, target, "focus", move |_| {
            if !s.focusing.replace(false) {
                s.refocused.set(true);
            }
        });
        let (s, field) = (shared.clone(), input.clone());
        listen(&mut listeners, target, "blur", move |_| {
            field.set_value("");
            if s.composing.replace(false) {
                s.queue.borrow_mut().push(InputEvent::ComposeClear);
            }
            if !s.releasing.replace(false) {
                s.blurred.set(true);
            }
        });

        // The canvas's own tap handler: a tap landing on a field focuses the input inside the
        // tap, which is when an iPhone opens its keyboard (WebKit bug 195884; not confirmed on
        // iOS 26). `touchend` too, since a page that stops a touch's mouse events may not see
        // every `pointerup` as a tap (not confirmed which iOS counts).
        let canvas_target: &EventTarget = canvas.as_ref();
        for kind in ["pointerup", "touchend"] {
            let (s, field) = (shared.clone(), input.clone());
            listen(&mut listeners, canvas_target, kind, move |e| {
                let at = if let Some(touch) = e.dyn_ref::<web_sys::TouchEvent>() {
                    touch
                        .changed_touches()
                        .get(0)
                        .map(|t| (t.client_x() as f64, t.client_y() as f64))
                } else {
                    e.dyn_ref::<web_sys::MouseEvent>()
                        .map(|m| (m.client_x() as f64, m.client_y() as f64))
                };
                let Some((x, y)) = at else {
                    return;
                };
                let hit = s.areas.borrow().iter().copied().find(|a| a.contains(x, y));
                if let Some(area) = hit
                    && tap_lands(&[area], x, y)
                {
                    place(&field, area);
                    focus_input(&s, &field);
                    s.tap.borrow_mut().tapped();
                }
            });
        }
        Some(WebInput {
            input,
            canvas,
            shared,
            listeners,
        })
    }

    /// The canvas's place in the page's viewport, in CSS pixels.
    pub fn canvas_at(&self) -> (f64, f64) {
        let rect = self.canvas.get_bounding_client_rect();
        (rect.left(), rect.top())
    }

    /// Where taps start editing, this frame.
    pub fn set_areas(&self, areas: Vec<CssArea>) {
        *self.shared.areas.borrow_mut() = areas;
    }

    /// Puts the input over `area`.
    pub fn place(&self, area: CssArea) {
        place(&self.input, area);
    }

    /// Whether the input has the page's focus, or the host is giving it focus.
    pub fn owns_focus(&self) -> bool {
        self.shared.focusing.get() || self.has_focus()
    }

    fn has_focus(&self) -> bool {
        let active = web_sys::window()
            .and_then(|w| w.document())
            .and_then(|d| d.active_element());
        active.is_some_and(|a| {
            let input: &web_sys::Element = self.input.as_ref();
            a == *input
        })
    }

    /// Gives the input focus from the frame (text started without a tap: a key, or the game).
    /// An iPhone may not open its keyboard for it (not inside a tap).
    pub fn focus(&self) {
        if !self.has_focus() {
            focus_input(&self.shared, &self.input);
        }
    }

    /// Gives focus back to the canvas, so its key events reach winit again.
    pub fn release(&self) {
        if self.has_focus() {
            self.shared.releasing.set(true);
            let _ = self.input.blur();
        }
        self.input.set_value("");
        let _ = self.canvas.focus();
    }

    /// At a frame's start, with whether the game wants text: lets the input go if it holds
    /// focus that a step has had the chance to use and text still isn't wanted.
    pub fn frame(&self, wanted: bool) {
        let release = self.shared.tap.borrow_mut().release(wanted);
        if release && !wanted && self.has_focus() {
            self.release();
        }
    }

    /// A frame ran `steps` steps.
    pub fn stepped(&self, steps: u32) {
        self.shared.tap.borrow_mut().stepped(steps);
    }

    /// The events queued since the last frame.
    pub fn drain(&self) -> Vec<InputEvent> {
        std::mem::take(&mut *self.shared.queue.borrow_mut())
    }

    /// Whether the input lost focus by the player's doing since the last call.
    pub fn take_blurred(&self) -> bool {
        self.shared.blurred.replace(false)
    }

    /// Whether the input got focus back by the browser's doing since the last call.
    pub fn take_refocused(&self) -> bool {
        self.shared.refocused.replace(false)
    }
}

fn place(input: &HtmlInputElement, area: CssArea) {
    let style = input.style();
    for (property, value) in [
        ("left", area.x),
        ("top", area.y),
        ("width", area.width),
        ("height", area.height),
    ] {
        let _ = style.set_property(property, &format!("{value}px"));
    }
}

fn focus_input(shared: &Shared, input: &HtmlInputElement) {
    shared.focusing.set(true);
    let _ = input.focus();
    // A focus that took fires the input's focus event at once, which clears the flag; one that
    // didn't must not leave it set.
    let took = web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.active_element())
        .is_some_and(|a| {
            let element: &web_sys::Element = input.as_ref();
            a == *element
        });
    if !took {
        shared.focusing.set(false);
    }
}
