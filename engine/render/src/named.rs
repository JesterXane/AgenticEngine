//! Atlas images and shapes by name (track P step 3; `DECISIONS.md`, 2026-11-18, "Track P step 3,
//! names at runtime"). Each named builder collects `(name, item)`, rejecting a duplicate as it is
//! added; `finish` sorts the names, numbers them from the builder's base (clear of ids a game still
//! numbers by hand), refuses a clash with a numbered id, and hands each item to the existing id
//! API, returning the [`Registry`] for lookups.

use std::collections::BTreeMap;

use engine_assets::{Registry, RegistryBuilder, RegistryError, Texture};

use crate::atlas::AtlasBuilder;
use crate::image::Image;
use crate::scene::{MeshId, TextureId};
use crate::shapes::Shape;

/// Atlas images by name, numbered from a base.
#[derive(Clone, Debug)]
pub struct NamedAtlas {
    base: u32,
    names: RegistryBuilder<Texture>,
    images: BTreeMap<String, (Image, Option<[Image; 2]>)>,
}

impl NamedAtlas {
    /// Named images numbered from `base`.
    pub fn new(base: u32) -> NamedAtlas {
        NamedAtlas {
            base,
            names: RegistryBuilder::new(),
            images: BTreeMap::new(),
        }
    }

    /// Adds `image` as `name`, from `origin` (its file).
    pub fn add(&mut self, name: &str, origin: &str, image: Image) -> Result<(), RegistryError> {
        self.names.add(name, origin)?;
        self.images.insert(name.to_string(), (image, None));
        Ok(())
    }

    /// Adds `image` with its six-way light maps as `name`.
    pub fn add_lit(
        &mut self,
        name: &str,
        origin: &str,
        image: Image,
        maps: [Image; 2],
    ) -> Result<(), RegistryError> {
        self.names.add(name, origin)?;
        self.images.insert(name.to_string(), (image, Some(maps)));
        Ok(())
    }

    /// Numbers the names and adds each image to `atlas`; or, if a named id is already in `atlas`,
    /// an error naming it, with nothing added.
    pub fn finish(self, atlas: &mut AtlasBuilder) -> Result<Registry<Texture>, String> {
        let registry = self.names.finish_at(self.base);
        if let Some((h, name)) = registry.iter().find(|(h, _)| atlas.has(TextureId(h.id()))) {
            return Err(format!(
                "texture id {} for `{name}` is already numbered in the atlas",
                h.id()
            ));
        }
        let mut images = self.images;
        for (h, name) in registry.iter() {
            let (image, maps) = images.remove(name.as_str()).expect("added with its name");
            match maps {
                Some(maps) => atlas.add_lit(TextureId(h.id()), image, maps),
                None => atlas.add(TextureId(h.id()), image),
            }
        }
        Ok(registry)
    }
}

/// Vector shapes by name, numbered from a base.
#[derive(Clone, Debug)]
pub struct NamedShapes {
    base: u32,
    names: RegistryBuilder<engine_assets::Shape>,
    shapes: BTreeMap<String, Shape>,
}

impl NamedShapes {
    /// Named shapes numbered from `base`.
    pub fn new(base: u32) -> NamedShapes {
        NamedShapes {
            base,
            names: RegistryBuilder::new(),
            shapes: BTreeMap::new(),
        }
    }

    /// Adds `shape` as `name`, from `origin`.
    pub fn add(&mut self, name: &str, origin: &str, shape: Shape) -> Result<(), RegistryError> {
        self.names.add(name, origin)?;
        self.shapes.insert(name.to_string(), shape);
        Ok(())
    }

    /// Numbers the names: the registry, and each shape with its id for
    /// `Renderer::add_shape`. `taken` says whether an id is already used (`Renderer::has_shape`);
    /// a named id that is, is an error naming it.
    #[allow(clippy::type_complexity)]
    pub fn finish(
        self,
        taken: impl Fn(MeshId) -> bool,
    ) -> Result<(Registry<engine_assets::Shape>, Vec<(MeshId, Shape)>), String> {
        let registry = self.names.finish_at(self.base);
        if let Some((h, name)) = registry.iter().find(|(h, _)| taken(MeshId(h.id()))) {
            return Err(format!("shape id {} for `{name}` is already taken", h.id()));
        }
        let mut shapes = self.shapes;
        let out = registry
            .iter()
            .map(|(h, name)| {
                let shape = shapes.remove(name.as_str()).expect("added with its name");
                (MeshId(h.id()), shape)
            })
            .collect();
        Ok((registry, out))
    }
}
