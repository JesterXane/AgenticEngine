//! The UI drawn as screen-pass nodes of the game's scene: nine-slice panels from nine sprites
//! (there is no nine-slice visual), sprites, and texts the game registers with the renderer
//! ([`TextChanges`]). Each open screen draws on its own two layers up from the config's layer,
//! and the focus ring on the layer above the top screen. Nodes move with `set_transform`, so the
//! scene blends them by the frame's alpha like any other node.

use crate::spec::{Kind, WidgetId};
use crate::style::{NineSlice, Rect, SpriteStyle};
use crate::ui::{InputMode, ScreenId, Ui};
use engine_render::color::Color;
use engine_render::scene::NodeId;
use engine_render::scene::{Pass, Rect as Source, Scene, Sprite, TextId, Visual};
use engine_render::text::TextSpec;
use engine_render::transform::Transform;

/// Texts to give the renderer after a sync (`Renderer::set_text` and `remove_text`), so the
/// UI's text nodes draw what it laid out.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TextChanges {
    pub set: Vec<(TextId, TextSpec)>,
    pub removed: Vec<TextId>,
}

/// One scene node a widget draws.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Piece {
    pub(crate) visual: Visual,
    pub(crate) transform: Transform,
    pub(crate) visible: bool,
}

/// A sprite stretched over `rect`: a unit quad scaled by its transform, so the scene blends
/// its size too.
fn stretched(
    texture_source: (engine_render::scene::TextureId, Source, Color),
    rect: Rect,
) -> Piece {
    let (texture, source, tint) = texture_source;
    Piece {
        visual: Visual::Sprite(Sprite {
            texture,
            source,
            size: (1.0, 1.0),
            anchor: (0.0, 0.0),
            tint,
        }),
        transform: Transform {
            translation: (rect.x, rect.y),
            rotation: 0.0,
            scale: (rect.width, rect.height),
        },
        visible: rect.width > 0.0 && rect.height > 0.0 && source.width > 0.0 && source.height > 0.0,
    }
}

pub(crate) fn sprite(style: &SpriteStyle, rect: Rect) -> Piece {
    stretched((style.texture, style.source, style.tint), rect)
}

/// A nine-slice over `rect` at UI scale `scale`: corners keep their size (shrunk together when
/// the rect is smaller than two corners), edges stretch one way, the middle both.
fn nine(ns: &NineSlice, rect: Rect, scale: f64) -> [Piece; 9] {
    let b = ns.border;
    let k = ns.scale * scale;
    let (mut l, mut r, mut t, mut bo) = (b.left * k, b.right * k, b.top * k, b.bottom * k);
    if l + r > rect.width && l + r > 0.0 {
        let f = rect.width / (l + r);
        l *= f;
        r *= f;
    }
    if t + bo > rect.height && t + bo > 0.0 {
        let f = rect.height / (t + bo);
        t *= f;
        bo *= f;
    }
    let src = ns.source;
    let src_x = [
        src.x,
        src.x + b.left,
        src.x + src.width - b.right,
        src.x + src.width,
    ];
    let src_y = [
        src.y,
        src.y + b.top,
        src.y + src.height - b.bottom,
        src.y + src.height,
    ];
    let dst_x = [rect.x, rect.x + l, rect.right() - r, rect.right()];
    let dst_y = [rect.y, rect.y + t, rect.bottom() - bo, rect.bottom()];
    std::array::from_fn(|i| {
        let (row, col) = (i / 3, i % 3);
        let source = Source {
            x: src_x[col],
            y: src_y[row],
            width: src_x[col + 1] - src_x[col],
            height: src_y[row + 1] - src_y[row],
        };
        let dst = Rect::new(
            dst_x[col],
            dst_y[row],
            dst_x[col + 1] - dst_x[col],
            dst_y[row + 1] - dst_y[row],
        );
        stretched((ns.texture, source, ns.tint), dst)
    })
}

impl Ui {
    /// The button look for a widget's state now.
    fn button_look(&self, id: WidgetId) -> NineSlice {
        let look = &self.config.theme.button;
        let node = self.node(id);
        let pressed = self
            .press
            .is_some_and(|p| p.widget == Some(id) && !p.cancelled && node.rect.contains(p.last));
        if !node.spec.enabled {
            look.disabled
        } else if pressed {
            look.pressed
        } else if self.hover == Some(id) && self.mode == InputMode::Pointer {
            look.hover
        } else {
            look.normal
        }
    }

    /// What a widget draws, in order, with its text spec if it has one.
    fn pieces(&self, id: WidgetId, fonts: &crate::Fonts) -> (Vec<Piece>, Option<TextSpec>) {
        let node = self.node(id);
        let s = self.settings.ui_scale();
        let theme = &self.config.theme;
        let mut pieces = Vec::new();
        if let Some(background) = &node.spec.background {
            pieces.extend(nine(background, node.rect, s));
        }
        let content = node.rect.inset(self.scaled(node.spec.padding));
        match &node.spec.kind {
            Kind::Button { .. } => pieces.extend(nine(&self.button_look(id), content, s)),
            Kind::Image { sprite: style, .. } => pieces.push(sprite(style, content)),
            Kind::Toggle { on, .. } => {
                let look = &theme.toggle;
                let side = look.box_size * s;
                let at = Rect::new(
                    content.x,
                    content.y + (content.height - side) / 2.0,
                    side,
                    side,
                );
                pieces.push(sprite(if *on { &look.on } else { &look.off }, at));
            }
            Kind::Slider {
                value, min, max, ..
            } => {
                let look = &theme.slider;
                let (track_h, knob) = (look.height * s, look.knob_size * s);
                let track = Rect::new(
                    content.x,
                    content.y + (content.height - track_h) / 2.0,
                    content.width,
                    track_h,
                );
                let t = if max > min {
                    ((value - min) / (max - min)).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let travel = (content.width - knob).max(0.0);
                let knob_x = content.x + t * travel;
                let filled = Rect::new(
                    track.x,
                    track.y,
                    knob_x + knob / 2.0 - track.x,
                    track.height,
                );
                pieces.extend(nine(&look.track, track, s));
                pieces.extend(nine(&look.fill, filled, s));
                pieces.push(sprite(
                    &look.knob,
                    Rect::new(
                        knob_x,
                        content.y + (content.height - knob) / 2.0,
                        knob,
                        knob,
                    ),
                ));
            }
            Kind::Choice { .. } => {
                let look = &theme.choice;
                let side = look.arrow_size * s;
                let y = content.y + (content.height - side) / 2.0;
                pieces.push(sprite(&look.left, Rect::new(content.x, y, side, side)));
                pieces.push(sprite(
                    &look.right,
                    Rect::new(content.right() - side, y, side, side),
                ));
            }
            Kind::TextField { look, .. } => {
                // The caret, after the text before it, a line tall and centred like the text,
                // and the composition's underline from its start to its end along the line's
                // bottom (owner's answer, 2026-11-15, "Track G, text input as built, and the
                // web keyboard", 3). Always two pieces, shown only while this field is edited
                // (the underline only while something is composed), so editing never rebuilds
                // the screen.
                let area = self.text_box(id);
                let shown = self.shown_field_text(id);
                let advance = |chars: usize| -> f64 {
                    let before: String = shown.chars().take(chars).collect();
                    if before.is_empty() {
                        return 0.0;
                    }
                    let spec = crate::Fonts::spec(
                        &look.text,
                        &before,
                        self.text_scale(),
                        engine_render::text::Align::Left,
                        None,
                    );
                    let m = fonts.measure(&spec);
                    m.ink_right.max(m.width)
                };
                let line = self.field_line_height(&look.text, fonts);
                let top = area.y + (area.height - line) / 2.0;
                let editing = self.editing.filter(|e| e.id == id);
                let composed = self.composition.text.chars().count();
                let composing = editing.is_some() && composed > 0;
                // The caret: at the typed caret, or inside the composition where the input
                // method puts it (hidden when it hides it, as winit's `Preedit` says).
                let caret = editing.and_then(|e| {
                    if composing {
                        self.composition.caret.map(|(start, _)| e.caret + start)
                    } else {
                        Some(e.caret)
                    }
                });
                let width = look.caret_width * s;
                let at = Rect::new(
                    area.x + advance(caret.unwrap_or(0)) - width / 2.0,
                    top,
                    width,
                    line,
                );
                let mut piece = sprite(&look.caret, at);
                piece.visible &= caret.is_some();
                pieces.push(piece);
                let start = editing.map_or(0, |e| e.caret);
                let (from, to) = (advance(start), advance(start + composed));
                let thick = look.underline_height * s;
                let under = Rect::new(area.x + from, top + line - thick, to - from, thick);
                let mut piece = sprite(&look.underline, under);
                piece.visible &= composing;
                pieces.push(piece);
            }
            Kind::Group | Kind::Label { .. } | Kind::List { .. } => {}
        }
        let mut spec = None;
        if let Some(text) = node.text {
            let area = self.text_box(id);
            if let Some(text_spec) = self.text_spec(id, area.width) {
                let m = fonts.measure(&text_spec);
                let (x, y) = self.text_origin(id, m);
                pieces.push(Piece {
                    visual: Visual::Text {
                        text,
                        tint: Color::WHITE,
                    },
                    transform: Transform::at(x, y),
                    visible: !text_spec.string.is_empty(),
                });
                spec = Some(text_spec);
            }
        }
        let shown = node.shown;
        for piece in &mut pieces {
            piece.visible &= shown;
        }
        (pieces, spec)
    }

    /// The backdrop over the whole view behind `screen`, if it has one.
    fn backdrop_pieces(&self, screen: ScreenId) -> Vec<Piece> {
        self.screen(screen)
            .spec
            .backdrop
            .iter()
            .map(|style| sprite(style, self.full))
            .collect()
    }

    /// Brings the game's scene up to date with the UI: call it after each [`Ui::step`] (after
    /// the scene's `begin_step`). Returns the texts to give the renderer.
    pub fn sync(&mut self, scene: &mut Scene, fonts: &crate::Fonts) -> TextChanges {
        let mut changes = TextChanges {
            removed: std::mem::take(&mut self.removed_texts),
            ..TextChanges::default()
        };
        for handle in std::mem::take(&mut self.doomed) {
            scene.remove(handle);
        }
        let screens: Vec<ScreenId> = (0..self.screens.len() as u32)
            .map(ScreenId)
            .filter(|&id| self.screens[id.0 as usize].is_some())
            .collect();
        for screen in screens {
            let place = self.stack.iter().position(|&s| s == screen);
            let open = place.is_some();
            let layer = self.config.layer + 2 * place.unwrap_or(0) as i32;
            let ids = self.tree(screen);
            let drawn: Vec<(WidgetId, Vec<Piece>, Option<TextSpec>)> = ids
                .iter()
                .map(|&id| {
                    let (pieces, spec) = self.pieces(id, fonts);
                    (id, pieces, spec)
                })
                .collect();
            let backdrop = self.backdrop_pieces(screen);
            let mismatch = self.screen(screen).backdrop.len() != backdrop.len()
                || drawn
                    .iter()
                    .any(|(id, pieces, _)| self.node(*id).handles.len() != pieces.len());
            let rebuild =
                self.screen(screen).rebuild || self.screen(screen).layer != Some(layer) || mismatch;
            if rebuild {
                for handle in std::mem::take(&mut self.screen_mut(screen).backdrop) {
                    scene.remove(handle);
                }
                for &id in &ids {
                    for handle in std::mem::take(&mut self.node_mut(id).handles) {
                        scene.remove(handle);
                    }
                }
                let add = |scene: &mut Scene, piece: &Piece| {
                    let handle =
                        scene.add(Pass::Screen, None, layer, piece.visual, piece.transform);
                    scene.set_visible(handle, piece.visible && open);
                    handle
                };
                let handles: Vec<NodeId> = backdrop.iter().map(|p| add(scene, p)).collect();
                self.screen_mut(screen).backdrop = handles;
                for (id, pieces, _) in &drawn {
                    let handles: Vec<NodeId> = pieces.iter().map(|p| add(scene, p)).collect();
                    self.node_mut(*id).handles = handles;
                }
                let screen_data = self.screen_mut(screen);
                screen_data.rebuild = false;
                screen_data.layer = Some(layer);
            } else {
                let update = |scene: &mut Scene, handle: NodeId, piece: &Piece| {
                    scene.set_visual(handle, piece.visual);
                    scene.set_transform(handle, piece.transform);
                    scene.set_visible(handle, piece.visible && open);
                };
                for (handle, piece) in self.screen(screen).backdrop.iter().zip(&backdrop) {
                    update(scene, *handle, piece);
                }
                for (id, pieces, _) in &drawn {
                    for (handle, piece) in self.node(*id).handles.iter().zip(pieces) {
                        update(scene, *handle, piece);
                    }
                }
            }
            for (id, _, spec) in drawn {
                let node = self.node_mut(id);
                if let (Some(text), Some(spec)) = (node.text, spec)
                    && node.sent.as_ref() != Some(&spec)
                {
                    node.sent = Some(spec.clone());
                    changes.set.push((text, spec));
                }
            }
        }
        self.sync_ring(scene);
        changes
    }

    fn sync_ring(&mut self, scene: &mut Scene) {
        let layer = self.config.layer + 2 * self.stack.len() as i32;
        let rect = self.ring_rect();
        let shown = self.ring_shown();
        let pieces = nine(
            &self.config.theme.focus_ring,
            rect,
            self.settings.ui_scale(),
        );
        if self.ring_handles.is_empty() {
            self.ring_handles = pieces
                .iter()
                .map(|p| scene.add(Pass::Screen, None, layer, p.visual, p.transform))
                .collect();
        }
        for (handle, piece) in self.ring_handles.iter().zip(&pieces) {
            scene.set_layer(*handle, layer);
            scene.set_visual(*handle, piece.visual);
            // Hidden, it follows without blending, so it never sweeps in from where it was.
            if shown {
                scene.set_transform(*handle, piece.transform);
            } else {
                scene.teleport(*handle, piece.transform);
            }
            scene.set_visible(*handle, piece.visible && shown);
        }
    }
}
