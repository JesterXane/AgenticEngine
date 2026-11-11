//! The self-describing columnar binary format (`docs/design/ecs.md`, "Reflection, schema and
//! serialization"; `DECISIONS.md`, "ECS formats, step 4"), what saves and on-disk snapshots are made of.
//!
//! A file carries each stored component's schema once (stable id, version, path and shape), and
//! values are encoded from that shape, little-endian, a column at a time per chunk. Old data decodes by
//! its stored shape, without the old type, so migrations can read it. The reader never panics on
//! damaged bytes: it returns where the damage is.
//!
//! Values, by shape:
//! - bool, one byte;
//! - an integer, its width in bytes, two's complement;
//! - a float, its IEEE bits;
//! - a string, a `u32` byte count then UTF-8;
//! - an entity, its handle's `u64` bits;
//! - an option, a tag byte then the value if present;
//! - a list or map, a `u32` count then the items, or each key then its value;
//! - an array or tuple, its items;
//! - a struct, its fields in schema order;
//! - an enum, a `u32` variant index in schema order, then its fields.

use crate::entity::Entity;
use crate::reflect::{Schema, Shape, StableTypeId, Value, VariantFields};

/// A shape as stored in a file: like [`Shape`], but owning its names, since they come from bytes.
#[derive(Clone, Debug, PartialEq)]
pub enum StoredShape {
    Bool,
    Int {
        bits: u8,
    },
    UInt {
        bits: u8,
    },
    Float {
        bits: u8,
    },
    String,
    Entity,
    Option(Box<StoredShape>),
    List(Box<StoredShape>),
    Array(Box<StoredShape>, u32),
    Tuple(Vec<StoredShape>),
    Map(Box<StoredShape>, Box<StoredShape>),
    Struct {
        name: String,
        fields: Vec<(String, StoredShape)>,
    },
    Enum {
        name: String,
        variants: Vec<(String, StoredVariant)>,
    },
}

/// What a stored enum variant carries.
#[derive(Clone, Debug, PartialEq)]
pub enum StoredVariant {
    Unit,
    Tuple(Vec<StoredShape>),
    Struct(Vec<(String, StoredShape)>),
}

impl From<&Shape> for StoredShape {
    fn from(shape: &Shape) -> StoredShape {
        let boxed = |s: &Shape| Box::new(StoredShape::from(s));
        let fields = |fields: &[crate::reflect::Field]| {
            fields
                .iter()
                .map(|f| (f.name.to_owned(), StoredShape::from(&f.shape)))
                .collect()
        };
        match shape {
            Shape::Bool => StoredShape::Bool,
            Shape::Int { bits } => StoredShape::Int { bits: *bits },
            Shape::UInt { bits } => StoredShape::UInt { bits: *bits },
            Shape::Float { bits } => StoredShape::Float { bits: *bits },
            Shape::String => StoredShape::String,
            Shape::Entity => StoredShape::Entity,
            Shape::Option(inner) => StoredShape::Option(boxed(inner)),
            Shape::List(inner) => StoredShape::List(boxed(inner)),
            Shape::Array(inner, len) => StoredShape::Array(
                boxed(inner),
                u32::try_from(*len).expect("an array under 2^32 elements"),
            ),
            Shape::Tuple(shapes) => {
                StoredShape::Tuple(shapes.iter().map(StoredShape::from).collect())
            }
            Shape::Map(key, value) => StoredShape::Map(boxed(key), boxed(value)),
            Shape::Struct { name, fields: f } => StoredShape::Struct {
                name: (*name).to_owned(),
                fields: fields(f),
            },
            Shape::Enum { name, variants } => StoredShape::Enum {
                name: (*name).to_owned(),
                variants: variants
                    .iter()
                    .map(|v| {
                        let carried = match &v.fields {
                            VariantFields::Unit => StoredVariant::Unit,
                            VariantFields::Tuple(shapes) => {
                                StoredVariant::Tuple(shapes.iter().map(StoredShape::from).collect())
                            }
                            VariantFields::Struct(f) => StoredVariant::Struct(fields(f)),
                        };
                        (v.name.to_owned(), carried)
                    })
                    .collect(),
            },
        }
    }
}

/// A component's schema as a file records it.
#[derive(Clone, Debug, PartialEq)]
pub struct SchemaRecord {
    pub stable_id: StableTypeId,
    pub version: u32,
    pub path: String,
    pub shape: StoredShape,
}

/// Damaged or truncated bytes: where, and what was wrong.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecodeError {
    pub at: usize,
    pub message: String,
}

impl std::fmt::Display for DecodeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "byte {}: {}", self.at, self.message)
    }
}

impl std::error::Error for DecodeError {}

// Shape tags.
const BOOL: u8 = 0;
const INT: u8 = 1;
const UINT: u8 = 2;
const FLOAT: u8 = 3;
const STRING: u8 = 4;
const ENTITY: u8 = 5;
const OPTION: u8 = 6;
const LIST: u8 = 7;
const ARRAY: u8 = 8;
const TUPLE: u8 = 9;
const MAP: u8 = 10;
const STRUCT: u8 = 11;
const ENUM: u8 = 12;
// Variant kinds.
const UNIT: u8 = 0;
const TUPLE_VARIANT: u8 = 1;
const STRUCT_VARIANT: u8 = 2;

/// How deep shapes and values may nest, so damaged bytes can't overflow the stack.
const MAX_DEPTH: usize = 128;

/// Builds bytes in the format.
#[derive(Clone, Debug, Default)]
pub struct Writer {
    bytes: Vec<u8>,
}

impl Writer {
    pub fn new() -> Writer {
        Writer::default()
    }

    /// What's been written.
    pub fn into_bytes(self) -> Vec<u8> {
        self.bytes
    }

    pub fn u8(&mut self, value: u8) {
        self.bytes.push(value);
    }

    pub fn u32(&mut self, value: u32) {
        self.bytes.extend_from_slice(&value.to_le_bytes());
    }

    pub fn u64(&mut self, value: u64) {
        self.bytes.extend_from_slice(&value.to_le_bytes());
    }

    fn count(&mut self, count: usize) {
        self.u32(u32::try_from(count).expect("under 2^32 items"));
    }

    pub fn str(&mut self, text: &str) {
        self.count(text.len());
        self.bytes.extend_from_slice(text.as_bytes());
    }

    /// A shape, so a reader can decode values without the type.
    pub fn shape(&mut self, shape: &Shape) {
        match shape {
            Shape::Bool => self.u8(BOOL),
            Shape::Int { bits } => {
                self.u8(INT);
                self.u8(*bits);
            }
            Shape::UInt { bits } => {
                self.u8(UINT);
                self.u8(*bits);
            }
            Shape::Float { bits } => {
                self.u8(FLOAT);
                self.u8(*bits);
            }
            Shape::String => self.u8(STRING),
            Shape::Entity => self.u8(ENTITY),
            Shape::Option(inner) => {
                self.u8(OPTION);
                self.shape(inner);
            }
            Shape::List(inner) => {
                self.u8(LIST);
                self.shape(inner);
            }
            Shape::Array(inner, len) => {
                self.u8(ARRAY);
                self.count(*len);
                self.shape(inner);
            }
            Shape::Tuple(shapes) => {
                self.u8(TUPLE);
                self.count(shapes.len());
                for s in shapes {
                    self.shape(s);
                }
            }
            Shape::Map(key, value) => {
                self.u8(MAP);
                self.shape(key);
                self.shape(value);
            }
            Shape::Struct { name, fields } => {
                self.u8(STRUCT);
                self.str(name);
                self.fields(fields);
            }
            Shape::Enum { name, variants } => {
                self.u8(ENUM);
                self.str(name);
                self.count(variants.len());
                for v in variants {
                    self.str(v.name);
                    match &v.fields {
                        VariantFields::Unit => self.u8(UNIT),
                        VariantFields::Tuple(shapes) => {
                            self.u8(TUPLE_VARIANT);
                            self.count(shapes.len());
                            for s in shapes {
                                self.shape(s);
                            }
                        }
                        VariantFields::Struct(fields) => {
                            self.u8(STRUCT_VARIANT);
                            self.fields(fields);
                        }
                    }
                }
            }
        }
    }

    fn fields(&mut self, fields: &[crate::reflect::Field]) {
        self.count(fields.len());
        for f in fields {
            self.str(f.name);
            self.shape(&f.shape);
        }
    }

    /// A component's schema record: its stable id, version, path and shape.
    pub fn schema(&mut self, schema: &Schema) {
        self.schema_as(schema, schema.stable_id());
    }

    /// A schema record under another stable id, as a special kind's is.
    pub fn schema_as(&mut self, schema: &Schema, id: StableTypeId) {
        self.u64(id.0);
        self.u32(schema.version);
        self.str(schema.path);
        self.shape(&schema.shape);
    }

    /// A value encoded from its shape. A value that doesn't match its shape is a bug in the caller,
    /// since every value comes from `Reflect::to_value`.
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a reflected integer fits its width, and two's complement keeps its bits"
    )]
    pub fn value(&mut self, value: &Value, shape: &Shape) {
        match (value, shape) {
            (Value::Bool(b), Shape::Bool) => self.u8(u8::from(*b)),
            (Value::Int(i), Shape::Int { bits }) => {
                self.bytes
                    .extend_from_slice(&i.to_le_bytes()[..usize::from(*bits / 8)]);
            }
            (Value::UInt(u), Shape::UInt { bits }) => {
                self.bytes
                    .extend_from_slice(&u.to_le_bytes()[..usize::from(*bits / 8)]);
            }
            (Value::Float(f), Shape::Float { bits: 32 }) => {
                self.bytes.extend_from_slice(&(*f as f32).to_le_bytes());
            }
            (Value::Float(f), Shape::Float { .. }) => {
                self.bytes.extend_from_slice(&f.to_le_bytes())
            }
            (Value::Str(s), Shape::String) => self.str(s),
            (Value::Entity(e), Shape::Entity) => self.u64(e.to_bits()),
            (Value::Option(None), Shape::Option(_)) => self.u8(0),
            (Value::Option(Some(v)), Shape::Option(inner)) => {
                self.u8(1);
                self.value(v, inner);
            }
            (Value::List(items), Shape::List(inner)) => {
                self.count(items.len());
                for item in items {
                    self.value(item, inner);
                }
            }
            (Value::List(items), Shape::Array(inner, _)) => {
                for item in items {
                    self.value(item, inner);
                }
            }
            (Value::List(items), Shape::Tuple(shapes)) => {
                for (item, s) in items.iter().zip(shapes) {
                    self.value(item, s);
                }
            }
            (Value::Map(entries), Shape::Map(key, inner)) => {
                self.count(entries.len());
                for (k, v) in entries {
                    self.value(k, key);
                    self.value(v, inner);
                }
            }
            (Value::Struct(values), Shape::Struct { fields, .. }) => {
                for f in fields {
                    let v = values
                        .iter()
                        .find(|(n, _)| n == f.name)
                        .map(|(_, v)| v)
                        .expect("a reflected struct's value has every field");
                    self.value(v, &f.shape);
                }
            }
            (Value::Enum { variant, value }, Shape::Enum { variants, .. }) => {
                let index = variants
                    .iter()
                    .position(|v| v.name == variant)
                    .expect("a reflected enum's value names one of its variants");
                self.count(index);
                match (&variants[index].fields, value.as_deref()) {
                    (VariantFields::Unit, _) | (_, None) => {}
                    (VariantFields::Tuple(shapes), Some(inner)) => {
                        self.value(inner, &Shape::Tuple(shapes.clone()));
                    }
                    (VariantFields::Struct(fields), Some(inner)) => {
                        self.value(
                            inner,
                            &Shape::Struct {
                                name: "",
                                fields: fields.clone(),
                            },
                        );
                    }
                }
            }
            (value, shape) => panic!("{} doesn't fit the shape {shape:?}", value.kind()),
        }
    }

    /// A chunk's column: a count, then each value.
    pub fn column(&mut self, values: &[Value], shape: &Shape) {
        self.count(values.len());
        for v in values {
            self.value(v, shape);
        }
    }
}

/// Reads bytes in the format.
#[derive(Clone, Debug)]
pub struct Reader<'b> {
    bytes: &'b [u8],
    at: usize,
}

impl<'b> Reader<'b> {
    pub fn new(bytes: &'b [u8]) -> Reader<'b> {
        Reader { bytes, at: 0 }
    }

    /// A reader picking up at `at`, where an earlier one over the same bytes stopped.
    pub(crate) fn resume(bytes: &'b [u8], at: usize) -> Reader<'b> {
        Reader { bytes, at }
    }

    /// Whether every byte has been read.
    pub fn is_done(&self) -> bool {
        self.at == self.bytes.len()
    }

    /// Where it is, in bytes from the start.
    pub fn position(&self) -> usize {
        self.at
    }

    fn error(&self, at: usize, message: impl Into<String>) -> DecodeError {
        DecodeError {
            at,
            message: message.into(),
        }
    }

    fn take(&mut self, len: usize) -> Result<&'b [u8], DecodeError> {
        let end = self
            .at
            .checked_add(len)
            .filter(|end| *end <= self.bytes.len())
            .ok_or_else(|| {
                self.error(
                    self.at,
                    format!("needs {len} bytes, {} left", self.bytes.len() - self.at),
                )
            })?;
        let slice = &self.bytes[self.at..end];
        self.at = end;
        Ok(slice)
    }

    pub fn u8(&mut self) -> Result<u8, DecodeError> {
        Ok(self.take(1)?[0])
    }

    pub fn u32(&mut self) -> Result<u32, DecodeError> {
        let b = self.take(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    pub fn u64(&mut self) -> Result<u64, DecodeError> {
        let mut word = [0; 8];
        word.copy_from_slice(self.take(8)?);
        Ok(u64::from_le_bytes(word))
    }

    /// A count of items each at least `least` bytes long, refused if the bytes left can't hold them,
    /// so damaged data can't ask for a huge allocation or loop. An item is taken to be at least a byte,
    /// so a list of zero-byte items can't count more items than bytes left (my judgment: no reflected
    /// game data is known to need that).
    fn count(&mut self, least: usize) -> Result<usize, DecodeError> {
        let at = self.at;
        let count = self.u32()? as usize;
        let left = self.bytes.len() - self.at;
        if count.saturating_mul(least.max(1)) > left {
            return Err(self.error(
                at,
                format!("{count} items can't fit in the {left} bytes left"),
            ));
        }
        Ok(count)
    }

    pub fn str(&mut self) -> Result<String, DecodeError> {
        let at = self.at;
        let len = self.count(1)?;
        let bytes = self.take(len)?;
        String::from_utf8(bytes.to_vec()).map_err(|_| self.error(at, "a string that isn't UTF-8"))
    }

    /// A shape, as `Writer::shape` wrote it.
    pub fn shape(&mut self) -> Result<StoredShape, DecodeError> {
        self.shape_at(0)
    }

    fn shape_at(&mut self, depth: usize) -> Result<StoredShape, DecodeError> {
        let at = self.at;
        if depth > MAX_DEPTH {
            return Err(self.error(at, "shapes nested too deeply"));
        }
        let bits = |r: &mut Self| -> Result<u8, DecodeError> {
            let at = r.at;
            match r.u8()? {
                bits @ (8 | 16 | 32 | 64) => Ok(bits),
                other => Err(r.error(at, format!("{other} isn't a width"))),
            }
        };
        let next = depth + 1;
        Ok(match self.u8()? {
            BOOL => StoredShape::Bool,
            INT => StoredShape::Int { bits: bits(self)? },
            UINT => StoredShape::UInt { bits: bits(self)? },
            FLOAT => {
                let at = self.at;
                match self.u8()? {
                    bits @ (32 | 64) => StoredShape::Float { bits },
                    other => return Err(self.error(at, format!("{other} isn't a float width"))),
                }
            }
            STRING => StoredShape::String,
            ENTITY => StoredShape::Entity,
            OPTION => StoredShape::Option(Box::new(self.shape_at(next)?)),
            LIST => StoredShape::List(Box::new(self.shape_at(next)?)),
            ARRAY => {
                let len = self.u32()?;
                StoredShape::Array(Box::new(self.shape_at(next)?), len)
            }
            TUPLE => {
                let n = self.count(1)?;
                StoredShape::Tuple(
                    (0..n)
                        .map(|_| self.shape_at(next))
                        .collect::<Result<_, _>>()?,
                )
            }
            MAP => {
                let key = self.shape_at(next)?;
                StoredShape::Map(Box::new(key), Box::new(self.shape_at(next)?))
            }
            STRUCT => StoredShape::Struct {
                name: self.str()?,
                fields: self.fields(next)?,
            },
            ENUM => {
                let name = self.str()?;
                let n = self.count(1)?;
                let mut variants = Vec::with_capacity(n);
                for _ in 0..n {
                    let variant = self.str()?;
                    let at = self.at;
                    let carried = match self.u8()? {
                        UNIT => StoredVariant::Unit,
                        TUPLE_VARIANT => {
                            let k = self.count(1)?;
                            StoredVariant::Tuple(
                                (0..k)
                                    .map(|_| self.shape_at(next))
                                    .collect::<Result<_, _>>()?,
                            )
                        }
                        STRUCT_VARIANT => StoredVariant::Struct(self.fields(next)?),
                        other => {
                            return Err(self.error(at, format!("{other} isn't a variant kind")));
                        }
                    };
                    variants.push((variant, carried));
                }
                StoredShape::Enum { name, variants }
            }
            other => return Err(self.error(at, format!("{other} isn't a shape"))),
        })
    }

    fn fields(&mut self, depth: usize) -> Result<Vec<(String, StoredShape)>, DecodeError> {
        let n = self.count(1)?;
        (0..n)
            .map(|_| Ok((self.str()?, self.shape_at(depth)?)))
            .collect()
    }

    /// A schema record, as `Writer::schema` wrote it.
    pub fn schema(&mut self) -> Result<SchemaRecord, DecodeError> {
        Ok(SchemaRecord {
            stable_id: StableTypeId(self.u64()?),
            version: self.u32()?,
            path: self.str()?,
            shape: self.shape()?,
        })
    }

    /// A value, decoded by its stored shape.
    pub fn value(&mut self, shape: &StoredShape) -> Result<Value, DecodeError> {
        self.value_at(shape, 0)
    }

    #[allow(
        clippy::cast_possible_wrap,
        reason = "the bytes are two's complement, so the sign extends from the top bit"
    )]
    fn value_at(&mut self, shape: &StoredShape, depth: usize) -> Result<Value, DecodeError> {
        let at = self.at;
        if depth > MAX_DEPTH {
            return Err(self.error(at, "values nested too deeply"));
        }
        let next = depth + 1;
        Ok(match shape {
            StoredShape::Bool => match self.u8()? {
                0 => Value::Bool(false),
                1 => Value::Bool(true),
                other => return Err(self.error(at, format!("{other} isn't a bool"))),
            },
            StoredShape::Int { bits } => {
                let width = usize::from(*bits / 8);
                let mut word = [0u8; 8];
                word[..width].copy_from_slice(self.take(width)?);
                if word[width - 1] & 0x80 != 0 {
                    word[width..].fill(0xff);
                }
                Value::Int(i64::from_le_bytes(word))
            }
            StoredShape::UInt { bits } => {
                let width = usize::from(*bits / 8);
                let mut word = [0u8; 8];
                word[..width].copy_from_slice(self.take(width)?);
                Value::UInt(u64::from_le_bytes(word))
            }
            StoredShape::Float { bits: 32 } => {
                let b = self.take(4)?;
                Value::Float(f64::from(f32::from_le_bytes([b[0], b[1], b[2], b[3]])))
            }
            StoredShape::Float { .. } => Value::Float(f64::from_bits(self.u64()?)),
            StoredShape::String => Value::Str(self.str()?),
            StoredShape::Entity => Value::Entity(Entity::from_bits(self.u64()?)),
            StoredShape::Option(inner) => match self.u8()? {
                0 => Value::Option(None),
                1 => Value::Option(Some(Box::new(self.value_at(inner, next)?))),
                other => return Err(self.error(at, format!("{other} isn't an option tag"))),
            },
            StoredShape::List(inner) => {
                let n = self.count(least_bytes(inner))?;
                Value::List(
                    (0..n)
                        .map(|_| self.value_at(inner, next))
                        .collect::<Result<_, _>>()?,
                )
            }
            StoredShape::Array(inner, len) => Value::List(
                (0..*len)
                    .map(|_| self.value_at(inner, next))
                    .collect::<Result<_, _>>()?,
            ),
            StoredShape::Tuple(shapes) => Value::List(
                shapes
                    .iter()
                    .map(|s| self.value_at(s, next))
                    .collect::<Result<_, _>>()?,
            ),
            StoredShape::Map(key, inner) => {
                let n = self.count(least_bytes(key) + least_bytes(inner))?;
                let mut entries = Vec::with_capacity(n);
                for _ in 0..n {
                    let k = self.value_at(key, next)?;
                    entries.push((k, self.value_at(inner, next)?));
                }
                Value::Map(entries)
            }
            StoredShape::Struct { fields, .. } => Value::Struct(
                fields
                    .iter()
                    .map(|(name, s)| Ok((name.clone(), self.value_at(s, next)?)))
                    .collect::<Result<_, DecodeError>>()?,
            ),
            StoredShape::Enum { variants, .. } => {
                let index = self.u32()? as usize;
                let (name, carried) = variants.get(index).ok_or_else(|| {
                    self.error(at, format!("variant {index} of {}", variants.len()))
                })?;
                let value = match carried {
                    StoredVariant::Unit => None,
                    StoredVariant::Tuple(shapes) => Some(Box::new(
                        self.value_at(&StoredShape::Tuple(shapes.clone()), next)?,
                    )),
                    StoredVariant::Struct(fields) => Some(Box::new(self.value_at(
                        &StoredShape::Struct {
                            name: String::new(),
                            fields: fields.clone(),
                        },
                        next,
                    )?)),
                };
                Value::Enum {
                    variant: name.clone(),
                    value,
                }
            }
        })
    }

    /// A chunk's column, as `Writer::column` wrote it.
    pub fn column(&mut self, shape: &StoredShape) -> Result<Vec<Value>, DecodeError> {
        let n = self.count(least_bytes(shape))?;
        (0..n).map(|_| self.value(shape)).collect()
    }
}

/// The fewest bytes a value of this shape takes, for checking counts against what's left.
fn least_bytes(shape: &StoredShape) -> usize {
    match shape {
        StoredShape::Bool | StoredShape::Option(_) => 1,
        StoredShape::Int { bits } | StoredShape::UInt { bits } | StoredShape::Float { bits } => {
            usize::from(*bits / 8)
        }
        StoredShape::String
        | StoredShape::List(_)
        | StoredShape::Map(..)
        | StoredShape::Enum { .. } => 4,
        StoredShape::Entity => 8,
        StoredShape::Array(inner, len) => least_bytes(inner).saturating_mul(*len as usize),
        StoredShape::Tuple(shapes) => shapes.iter().map(least_bytes).sum(),
        StoredShape::Struct { fields, .. } => fields.iter().map(|(_, s)| least_bytes(s)).sum(),
    }
}
