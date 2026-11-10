//! Reflection and schema (`docs/design/ecs.md`, "Reflection, schema and serialization"; `DECISIONS.md`,
//! "ECS Phase 3 plan" step 1 and "ECS reflection, step 1").
//!
//! A reflected type describes itself as a [`Schema`] and converts to and from a dynamic [`Value`], so
//! code that doesn't know the type (JSON, diffs, agents, migrations) can read and write it. Typed
//! access by field name serves code that knows the field's type. A component is reflected when its
//! [`crate::component::Component::REFLECT`] is set; one that isn't is opaque.

use crate::component::{Component, ComponentId};
use crate::entity::Entity;
use crate::world::World;
use std::any::Any;
use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap};
use std::hash::{BuildHasher, Hash};

/// A reflected value, with no type attached: what JSON, diffs and migrations read and write.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Bool(bool),
    Int(i64),
    UInt(u64),
    Float(f64),
    Str(String),
    Entity(Entity),
    /// A `Vec`, an array or a tuple.
    List(Vec<Value>),
    /// A map's entries, in key order.
    Map(Vec<(Value, Value)>),
    Option(Option<Box<Value>>),
    /// A struct's fields, in declared order.
    Struct(Vec<(String, Value)>),
    /// An enum's variant, and its fields: a `List` for a tuple variant, a `Struct` for a struct
    /// variant, nothing for a unit variant.
    Enum {
        variant: String,
        value: Option<Box<Value>>,
    },
}

/// The fields of a unit variant, read as an empty list.
static NO_FIELDS: Value = Value::List(Vec::new());

impl Value {
    /// What kind of value it is, as an error message says it.
    pub fn kind(&self) -> &'static str {
        match self {
            Value::Bool(_) => "a bool",
            Value::Int(_) => "an integer",
            Value::UInt(_) => "an unsigned integer",
            Value::Float(_) => "a float",
            Value::Str(_) => "a string",
            Value::Entity(_) => "an entity",
            Value::List(_) => "a list",
            Value::Map(_) => "a map",
            Value::Option(_) => "an option",
            Value::Struct(_) => "a struct",
            Value::Enum { .. } => "an enum",
        }
    }

    /// A struct's field, read as `T`. An error names the field.
    pub fn field<T: Reflect>(&self, name: &str) -> Result<T, ReflectError> {
        let Value::Struct(fields) = self else {
            return Err(ReflectError::mismatch("a struct", self));
        };
        let value = fields
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v)
            .ok_or_else(|| ReflectError::Missing {
                path: name.to_owned(),
            })?;
        T::from_value(value).map_err(|e| e.within(name))
    }

    /// A list's element, read as `T`. An error names its index.
    pub fn element<T: Reflect>(&self, index: usize) -> Result<T, ReflectError> {
        let Value::List(items) = self else {
            return Err(ReflectError::mismatch("a list", self));
        };
        let value = items.get(index).ok_or_else(|| ReflectError::Missing {
            path: format!("[{index}]"),
        })?;
        T::from_value(value).map_err(|e| e.within(&format!("[{index}]")))
    }

    /// An enum's variant name and its fields; a unit variant's fields are an empty list.
    pub fn variant(&self) -> Result<(&str, &Value), ReflectError> {
        match self {
            Value::Enum { variant, value } => Ok((variant, value.as_deref().unwrap_or(&NO_FIELDS))),
            other => Err(ReflectError::mismatch("an enum", other)),
        }
    }

    /// Its place in a total order: by kind, then by content, floats by `total_cmp`. Maps are written in
    /// this order, so their output doesn't depend on how they were filled.
    pub fn order(&self, other: &Value) -> Ordering {
        fn rank(v: &Value) -> u8 {
            match v {
                Value::Bool(_) => 0,
                Value::Int(_) => 1,
                Value::UInt(_) => 2,
                Value::Float(_) => 3,
                Value::Str(_) => 4,
                Value::Entity(_) => 5,
                Value::List(_) => 6,
                Value::Map(_) => 7,
                Value::Option(_) => 8,
                Value::Struct(_) => 9,
                Value::Enum { .. } => 10,
            }
        }
        fn lists(a: &[Value], b: &[Value]) -> Ordering {
            for (x, y) in a.iter().zip(b) {
                let o = x.order(y);
                if o != Ordering::Equal {
                    return o;
                }
            }
            a.len().cmp(&b.len())
        }
        match (self, other) {
            (Value::Bool(a), Value::Bool(b)) => a.cmp(b),
            (Value::Int(a), Value::Int(b)) => a.cmp(b),
            (Value::UInt(a), Value::UInt(b)) => a.cmp(b),
            (Value::Float(a), Value::Float(b)) => a.total_cmp(b),
            (Value::Str(a), Value::Str(b)) => a.cmp(b),
            (Value::Entity(a), Value::Entity(b)) => a.cmp(b),
            (Value::List(a), Value::List(b)) => lists(a, b),
            (Value::Map(a), Value::Map(b)) => {
                let keys = |m: &[(Value, Value)]| {
                    m.iter()
                        .flat_map(|(k, v)| [k.clone(), v.clone()])
                        .collect::<Vec<_>>()
                };
                lists(&keys(a), &keys(b))
            }
            (Value::Option(a), Value::Option(b)) => match (a, b) {
                (None, None) => Ordering::Equal,
                (None, Some(_)) => Ordering::Less,
                (Some(_), None) => Ordering::Greater,
                (Some(a), Some(b)) => a.order(b),
            },
            (Value::Struct(a), Value::Struct(b)) => {
                for ((na, va), (nb, vb)) in a.iter().zip(b) {
                    let o = na.cmp(nb).then_with(|| va.order(vb));
                    if o != Ordering::Equal {
                        return o;
                    }
                }
                a.len().cmp(&b.len())
            }
            (
                Value::Enum {
                    variant: va,
                    value: a,
                },
                Value::Enum {
                    variant: vb,
                    value: b,
                },
            ) => va
                .cmp(vb)
                .then_with(|| Value::Option(a.clone()).order(&Value::Option(b.clone()))),
            (a, b) => rank(a).cmp(&rank(b)),
        }
    }
}

/// What went wrong reading a [`Value`] as a type, or reaching a component by name.
#[derive(Clone, Debug, PartialEq)]
pub enum ReflectError {
    /// The value was the wrong kind.
    Mismatch {
        path: String,
        expected: &'static str,
        found: &'static str,
    },
    /// A struct lacked a field, or a list an element.
    Missing { path: String },
    /// A number that doesn't fit the field's type.
    OutOfRange {
        path: String,
        value: String,
        target: &'static str,
    },
    /// An enum value named a variant the type doesn't have.
    UnknownVariant { path: String, name: String },
    /// A struct value named a field the type doesn't have.
    UnknownField { path: String, name: String },
    /// An array or tuple of the wrong length.
    WrongLength {
        path: String,
        expected: usize,
        found: usize,
    },
    /// No component has this name.
    UnknownComponent { name: String },
    /// More than one component has this name; the full type path tells them apart.
    Ambiguous { name: String },
    /// The component isn't reflected.
    Opaque { name: String },
    /// The entity isn't live.
    NoEntity,
    /// A field that was to be added is already there.
    AlreadyThere { path: String },
    /// The world refused a change, such as a relation pair.
    Refused { message: String },
    /// Data saved by a later build than this one.
    NewerVersion {
        name: String,
        found: u32,
        current: u32,
    },
    /// No migration steps from this version.
    NoMigration { name: String, from: u32 },
    /// A migration step failed.
    Migrating {
        name: String,
        from: u32,
        error: Box<ReflectError>,
    },
}

impl ReflectError {
    fn mismatch(expected: &'static str, found: &Value) -> ReflectError {
        ReflectError::Mismatch {
            path: String::new(),
            expected,
            found: found.kind(),
        }
    }

    /// The same error, one step further out: `name` goes before its path.
    pub fn within(self, name: &str) -> ReflectError {
        let join = |path: String| {
            if path.is_empty() {
                name.to_owned()
            } else if path.starts_with('[') {
                format!("{name}{path}")
            } else {
                format!("{name}.{path}")
            }
        };
        match self {
            ReflectError::Mismatch {
                path,
                expected,
                found,
            } => ReflectError::Mismatch {
                path: join(path),
                expected,
                found,
            },
            ReflectError::Missing { path } => ReflectError::Missing { path: join(path) },
            ReflectError::OutOfRange {
                path,
                value,
                target,
            } => ReflectError::OutOfRange {
                path: join(path),
                value,
                target,
            },
            ReflectError::UnknownVariant { path, name: n } => ReflectError::UnknownVariant {
                path: join(path),
                name: n,
            },
            ReflectError::UnknownField { path, name: n } => ReflectError::UnknownField {
                path: join(path),
                name: n,
            },
            ReflectError::AlreadyThere { path } => ReflectError::AlreadyThere { path: join(path) },
            ReflectError::WrongLength {
                path,
                expected,
                found,
            } => ReflectError::WrongLength {
                path: join(path),
                expected,
                found,
            },
            other => other,
        }
    }
}

impl std::fmt::Display for ReflectError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let at = |f: &mut std::fmt::Formatter<'_>, path: &str| {
            if path.is_empty() {
                Ok(())
            } else {
                write!(f, "{path}: ")
            }
        };
        match self {
            ReflectError::Mismatch {
                path,
                expected,
                found,
            } => {
                at(f, path)?;
                write!(f, "expected {expected}, found {found}")
            }
            ReflectError::Missing { path } => {
                at(f, path)?;
                write!(f, "missing")
            }
            ReflectError::OutOfRange {
                path,
                value,
                target,
            } => {
                at(f, path)?;
                write!(f, "{value} doesn't fit in {target}")
            }
            ReflectError::UnknownVariant { path, name } => {
                at(f, path)?;
                write!(f, "no variant named `{name}`")
            }
            ReflectError::UnknownField { path, name } => {
                at(f, path)?;
                write!(f, "no field named `{name}`")
            }
            ReflectError::WrongLength {
                path,
                expected,
                found,
            } => {
                at(f, path)?;
                write!(f, "expected {expected} elements, found {found}")
            }
            ReflectError::UnknownComponent { name } => write!(f, "no component is named `{name}`"),
            ReflectError::Ambiguous { name } => write!(
                f,
                "more than one component is named `{name}`; use its full type path"
            ),
            ReflectError::Opaque { name } => write!(f, "`{name}` isn't reflected"),
            ReflectError::NoEntity => write!(f, "the entity isn't live"),
            ReflectError::AlreadyThere { path } => {
                at(f, path)?;
                write!(f, "already there")
            }
            ReflectError::NewerVersion {
                name,
                found,
                current,
            } => write!(
                f,
                "{name} was saved at version {found}, newer than this build's {current}"
            ),
            ReflectError::Refused { message } => write!(f, "{message}"),
            ReflectError::NoMigration { name, from } => {
                write!(f, "{name} has no migration from version {from}")
            }
            ReflectError::Migrating { name, from, error } => {
                write!(f, "{name}, migrating from version {from}: {error}")
            }
        }
    }
}

impl std::error::Error for ReflectError {}

/// A type's description: what tools and agents read about it.
#[derive(Clone, Debug, PartialEq)]
pub struct Schema {
    /// Its name, as its derive or impl gives it.
    pub name: &'static str,
    /// Its path, which its stable id hashes: `module::Name` by default, or what
    /// `#[component(id = "...")]` fixes, so moving the code keeps it (`DECISIONS.md`, "ECS stable ids,
    /// step 3").
    pub path: &'static str,
    /// Its doc comment.
    pub docs: &'static str,
    /// Its data's version, which migrations step between.
    pub version: u32,
    pub shape: Shape,
}

impl Schema {
    /// Its stable id: its path hashed with 64-bit FNV-1a. The version isn't part of it, so a type keeps
    /// its id across versions and a save names the version beside it.
    pub fn stable_id(&self) -> StableTypeId {
        StableTypeId(fnv1a_64(self.path.as_bytes()))
    }
}

/// A type's id that's the same in every build and on every platform.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct StableTypeId(pub u64);

/// 64-bit FNV-1a: XOR each byte in, then multiply by the prime (RFC 9923, "The FNV Non-Cryptographic
/// Hash Algorithm", Table 1 and section 2).
pub fn fnv1a_64(bytes: &[u8]) -> u64 {
    const OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
    const PRIME: u64 = 0x0000_0100_0000_01b3;
    let mut hash = OFFSET_BASIS;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(PRIME);
    }
    hash
}

/// The shape of a type's data.
#[derive(Clone, Debug, PartialEq)]
pub enum Shape {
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
    Option(Box<Shape>),
    /// A `Vec`.
    List(Box<Shape>),
    /// A fixed-length array.
    Array(Box<Shape>, usize),
    Tuple(Vec<Shape>),
    /// A map's key and value.
    Map(Box<Shape>, Box<Shape>),
    Struct {
        name: &'static str,
        fields: Vec<Field>,
    },
    Enum {
        name: &'static str,
        variants: Vec<Variant>,
    },
}

/// A struct's or a struct variant's field.
#[derive(Clone, Debug, PartialEq)]
pub struct Field {
    pub name: &'static str,
    pub docs: &'static str,
    pub shape: Shape,
    pub hints: Hints,
}

impl Field {
    /// A field with no docs and no hints.
    pub fn new(name: &'static str, shape: Shape) -> Field {
        Field {
            name,
            docs: "",
            shape,
            hints: Hints::NONE,
        }
    }
}

/// An enum's variant.
#[derive(Clone, Debug, PartialEq)]
pub struct Variant {
    pub name: &'static str,
    pub docs: &'static str,
    pub fields: VariantFields,
}

/// What a variant carries.
#[derive(Clone, Debug, PartialEq)]
pub enum VariantFields {
    Unit,
    Tuple(Vec<Shape>),
    Struct(Vec<Field>),
}

/// What tools show and agents read about a field, beside its docs (`DECISIONS.md`, "ECS reflection,
/// step 1"). Hints describe; they aren't enforced here.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hints {
    /// Its unit, as written: `hp`, `m/s`.
    pub unit: Option<&'static str>,
    /// Its lowest and highest values.
    pub range: Option<(f64, f64)>,
    /// How far one nudge moves it.
    pub step: Option<f64>,
    /// Show its range as a slider.
    pub slider: bool,
    /// It's a colour, in this space.
    pub color: Option<ColorSpace>,
    /// It's an angle, in this unit.
    pub angle: Option<AngleUnit>,
    /// Tools don't show it.
    pub hidden: bool,
    /// Tools and agents may see it but not change it.
    pub read_only: bool,
    /// A string shown as a text area.
    pub multiline: bool,
}

impl Hints {
    /// No hints.
    pub const NONE: Hints = Hints {
        unit: None,
        range: None,
        step: None,
        slider: false,
        color: None,
        angle: None,
        hidden: false,
        read_only: false,
        multiline: false,
    };
}

impl Default for Hints {
    fn default() -> Hints {
        Hints::NONE
    }
}

/// The space a colour field's channels are in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorSpace {
    Srgb,
    Linear,
}

/// The unit an angle field is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AngleUnit {
    Degrees,
    Radians,
}

/// A type that describes itself and converts to and from a [`Value`].
pub trait Reflect: Any {
    /// Its description.
    fn schema() -> Schema
    where
        Self: Sized;

    /// Its data as a value.
    fn to_value(&self) -> Value;

    /// A new one read from a value, or what didn't fit, and where.
    fn from_value(value: &Value) -> Result<Self, ReflectError>
    where
        Self: Sized;

    /// Its migrations: one step from each earlier version to the next (`DECISIONS.md`, "ECS migrations,
    /// step 5"). None by default; the derive writes them from `#[component(migrate(...))]`.
    fn migrations() -> Vec<Migration>
    where
        Self: Sized,
    {
        Vec::new()
    }

    /// Its `Default` as a value, if it declared one with `#[reflect(default)]`: where a field it
    /// gained since a save takes its value from (`DECISIONS.md`, "ECS Phase 5 plan" step 2).
    fn default_value() -> Option<Value>
    where
        Self: Sized,
    {
        None
    }

    /// The fields `#[reflect(skip)]` leaves out, for the lint: `field`, or `Variant.field` in an enum.
    /// None by default; the derive lists them.
    fn skipped_fields() -> Vec<&'static str>
    where
        Self: Sized,
    {
        Vec::new()
    }

    /// A field by name, for a struct; none by default.
    fn field_any(&self, _name: &str) -> Option<&dyn Any> {
        None
    }

    /// A field by name, to change, for a struct; none by default.
    fn field_any_mut(&mut self, _name: &str) -> Option<&mut dyn Any> {
        None
    }

    /// A field by name, if it has that type.
    fn field<T: Any>(&self, name: &str) -> Option<&T>
    where
        Self: Sized,
    {
        self.field_any(name)?.downcast_ref()
    }

    /// A field by name, to change, if it has that type.
    fn field_mut<T: Any>(&mut self, name: &str) -> Option<&mut T>
    where
        Self: Sized,
    {
        self.field_any_mut(name)?.downcast_mut()
    }
}

/// A schema for a type with no docs, at version 1, its path its name.
fn plain(name: &'static str, shape: Shape) -> Schema {
    Schema {
        name,
        path: name,
        docs: "",
        version: 1,
        shape,
    }
}

impl Reflect for bool {
    fn schema() -> Schema {
        plain("bool", Shape::Bool)
    }
    fn to_value(&self) -> Value {
        Value::Bool(*self)
    }
    fn from_value(value: &Value) -> Result<bool, ReflectError> {
        match value {
            Value::Bool(b) => Ok(*b),
            other => Err(ReflectError::mismatch("a bool", other)),
        }
    }
}

macro_rules! reflect_int {
    ($($t:ty, $signed:literal);+) => {$(
        impl Reflect for $t {
            fn schema() -> Schema {
                let bits = (std::mem::size_of::<$t>() * 8) as u8;
                if $signed {
                    plain(stringify!($t), Shape::Int { bits })
                } else {
                    plain(stringify!($t), Shape::UInt { bits })
                }
            }
            fn to_value(&self) -> Value {
                if $signed {
                    Value::Int(*self as i64)
                } else {
                    Value::UInt(*self as u64)
                }
            }
            fn from_value(value: &Value) -> Result<$t, ReflectError> {
                let out_of_range = |v: String| ReflectError::OutOfRange {
                    path: String::new(),
                    value: v,
                    target: stringify!($t),
                };
                match value {
                    Value::Int(i) => <$t>::try_from(*i).map_err(|_| out_of_range(i.to_string())),
                    Value::UInt(u) => <$t>::try_from(*u).map_err(|_| out_of_range(u.to_string())),
                    other => Err(ReflectError::mismatch(
                        if $signed { "an integer" } else { "an unsigned integer" },
                        other,
                    )),
                }
            }
        }
    )+};
}

reflect_int!(i8, true; i16, true; i32, true; i64, true; isize, true; u8, false; u16, false; u32, false; u64, false; usize, false);

macro_rules! reflect_float {
    ($($t:ty),+) => {$(
        impl Reflect for $t {
            fn schema() -> Schema {
                plain(stringify!($t), Shape::Float { bits: (std::mem::size_of::<$t>() * 8) as u8 })
            }
            fn to_value(&self) -> Value {
                Value::Float(f64::from(*self))
            }
            #[allow(clippy::cast_possible_truncation, reason = "a float field takes the nearest value")]
            fn from_value(value: &Value) -> Result<$t, ReflectError> {
                match value {
                    Value::Float(f) => Ok(*f as $t),
                    Value::Int(i) => Ok(*i as $t),
                    Value::UInt(u) => Ok(*u as $t),
                    other => Err(ReflectError::mismatch("a float", other)),
                }
            }
        }
    )+};
}

reflect_float!(f32, f64);

/// The unit type: an empty tuple, so a dataless relation's data reflects.
impl Reflect for () {
    fn schema() -> Schema {
        plain("()", Shape::Tuple(Vec::new()))
    }
    fn to_value(&self) -> Value {
        Value::List(Vec::new())
    }
    fn from_value(value: &Value) -> Result<(), ReflectError> {
        match value {
            Value::List(items) if items.is_empty() => Ok(()),
            Value::List(items) => Err(ReflectError::WrongLength {
                path: String::new(),
                expected: 0,
                found: items.len(),
            }),
            other => Err(ReflectError::mismatch("an empty list", other)),
        }
    }
}

impl Reflect for String {
    fn schema() -> Schema {
        plain("String", Shape::String)
    }
    fn to_value(&self) -> Value {
        Value::Str(self.clone())
    }
    fn from_value(value: &Value) -> Result<String, ReflectError> {
        match value {
            Value::Str(s) => Ok(s.clone()),
            other => Err(ReflectError::mismatch("a string", other)),
        }
    }
}

impl Reflect for Entity {
    fn schema() -> Schema {
        plain("Entity", Shape::Entity)
    }
    fn to_value(&self) -> Value {
        Value::Entity(*self)
    }
    fn from_value(value: &Value) -> Result<Entity, ReflectError> {
        match value {
            Value::Entity(e) => Ok(*e),
            other => Err(ReflectError::mismatch("an entity", other)),
        }
    }
}

impl<T: Reflect> Reflect for Option<T> {
    fn schema() -> Schema {
        plain("Option", Shape::Option(Box::new(T::schema().shape)))
    }
    fn to_value(&self) -> Value {
        Value::Option(self.as_ref().map(|v| Box::new(v.to_value())))
    }
    fn from_value(value: &Value) -> Result<Option<T>, ReflectError> {
        match value {
            Value::Option(None) => Ok(None),
            Value::Option(Some(v)) => T::from_value(v).map(Some),
            other => Err(ReflectError::mismatch("an option", other)),
        }
    }
}

/// Each element of a list, read in turn, an error naming its index.
fn elements<T: Reflect>(value: &Value) -> Result<Vec<T>, ReflectError> {
    let Value::List(items) = value else {
        return Err(ReflectError::mismatch("a list", value));
    };
    items
        .iter()
        .enumerate()
        .map(|(i, v)| T::from_value(v).map_err(|e| e.within(&format!("[{i}]"))))
        .collect()
}

impl<T: Reflect> Reflect for Vec<T> {
    fn schema() -> Schema {
        plain("Vec", Shape::List(Box::new(T::schema().shape)))
    }
    fn to_value(&self) -> Value {
        Value::List(self.iter().map(Reflect::to_value).collect())
    }
    fn from_value(value: &Value) -> Result<Vec<T>, ReflectError> {
        elements(value)
    }
}

impl<T: Reflect, const N: usize> Reflect for [T; N] {
    fn schema() -> Schema {
        plain("array", Shape::Array(Box::new(T::schema().shape), N))
    }
    fn to_value(&self) -> Value {
        Value::List(self.iter().map(Reflect::to_value).collect())
    }
    fn from_value(value: &Value) -> Result<[T; N], ReflectError> {
        let items = elements::<T>(value)?;
        let found = items.len();
        items.try_into().map_err(|_| ReflectError::WrongLength {
            path: String::new(),
            expected: N,
            found,
        })
    }
}

macro_rules! reflect_tuple {
    ($($name:ident $index:tt),+) => {
        impl<$($name: Reflect),+> Reflect for ($($name,)+) {
            fn schema() -> Schema {
                plain("tuple", Shape::Tuple(vec![$($name::schema().shape),+]))
            }
            fn to_value(&self) -> Value {
                Value::List(vec![$(self.$index.to_value()),+])
            }
            fn from_value(value: &Value) -> Result<Self, ReflectError> {
                let expected = [$($index),+].len();
                if let Value::List(items) = value
                    && items.len() != expected
                {
                    return Err(ReflectError::WrongLength {
                        path: String::new(),
                        expected,
                        found: items.len(),
                    });
                }
                Ok(($(value.element::<$name>($index)?,)+))
            }
        }
    };
}

reflect_tuple!(A 0);
reflect_tuple!(A 0, B 1);
reflect_tuple!(A 0, B 1, C 2);
reflect_tuple!(A 0, B 1, C 2, D 3);
reflect_tuple!(A 0, B 1, C 2, D 3, E 4);
reflect_tuple!(A 0, B 1, C 2, D 3, E 4, F 5);

/// A map's entries as values, in key order.
fn map_value<'a, K: Reflect + 'a, V: Reflect + 'a>(
    entries: impl Iterator<Item = (&'a K, &'a V)>,
) -> Value {
    let mut entries: Vec<(Value, Value)> =
        entries.map(|(k, v)| (k.to_value(), v.to_value())).collect();
    entries.sort_by(|a, b| a.0.order(&b.0));
    Value::Map(entries)
}

/// A map's entries read from a value, an error naming the entry's place.
fn map_entries<K: Reflect, V: Reflect>(value: &Value) -> Result<Vec<(K, V)>, ReflectError> {
    let Value::Map(entries) = value else {
        return Err(ReflectError::mismatch("a map", value));
    };
    entries
        .iter()
        .enumerate()
        .map(|(i, (k, v))| {
            let at = format!("[{i}]");
            Ok((
                K::from_value(k).map_err(|e| e.within(&format!("{at}.key")))?,
                V::from_value(v).map_err(|e| e.within(&format!("{at}.value")))?,
            ))
        })
        .collect()
}

impl<K: Reflect + Eq + Hash, V: Reflect, S: BuildHasher + Default + 'static> Reflect
    for HashMap<K, V, S>
{
    fn schema() -> Schema {
        plain(
            "HashMap",
            Shape::Map(Box::new(K::schema().shape), Box::new(V::schema().shape)),
        )
    }
    fn to_value(&self) -> Value {
        map_value(self.iter())
    }
    fn from_value(value: &Value) -> Result<Self, ReflectError> {
        Ok(map_entries(value)?.into_iter().collect())
    }
}

impl<K: Reflect + Ord, V: Reflect> Reflect for BTreeMap<K, V> {
    fn schema() -> Schema {
        plain(
            "BTreeMap",
            Shape::Map(Box::new(K::schema().shape), Box::new(V::schema().shape)),
        )
    }
    fn to_value(&self) -> Value {
        map_value(self.iter())
    }
    fn from_value(value: &Value) -> Result<Self, ReflectError> {
        Ok(map_entries(value)?.into_iter().collect())
    }
}

/// How the world reaches a reflected component without its type: set as
/// [`crate::component::Component::REFLECT`].
#[derive(Clone, Copy)]
pub struct Reflection {
    pub(crate) schema: fn() -> Schema,
    pub(crate) get: fn(&World, Entity) -> Option<Value>,
    pub(crate) set: fn(&mut World, Entity, &Value) -> Result<(), ReflectError>,
    /// Whether a value reads as the type, changing nothing.
    pub(crate) check: fn(&Value) -> Result<(), ReflectError>,
    pub(crate) migrations: fn() -> Vec<Migration>,
    /// Its stable id: its type's, or for a special kind, the kind's name with its value type's path.
    pub(crate) stable_id: fn() -> StableTypeId,
    /// How a template writes it into a new row; none for a special kind, which templates refuse.
    pub(crate) row: Option<RowWriting>,
    /// The fields its value leaves out, for the lint.
    pub(crate) skipped: fn() -> Vec<&'static str>,
    /// Removes it from an entity, for an agent's edit; none for a special kind.
    pub(crate) remove: Option<fn(&mut World, Entity) -> bool>,
    /// Its declared `Default` as a value, for fields a save lacks.
    pub(crate) default: fn() -> Option<Value>,
}

/// A value read under its type's earlier shape at the same version, fitted to the current shape
/// (`DECISIONS.md`, "ECS Phase 5 plan" step 2): fields the type no longer has are dropped, and fields it
/// gained take their value from `default`, the type's declared `Default`. With none, a gained field is
/// refused, naming it: give the type `#[reflect(default)]`, or bump its version with a migration. A
/// field whose type changed is left for `from_value` to refuse, naming it.
pub(crate) fn fit_fields(
    value: Value,
    shape: &Shape,
    default: Option<&Value>,
) -> Result<Value, ReflectError> {
    let (Value::Struct(mut have), Shape::Struct { fields: wanted, .. }) = (value.clone(), shape)
    else {
        return Ok(value);
    };
    if wanted.is_empty() {
        return Ok(value);
    }
    let mut out = Vec::with_capacity(wanted.len());
    for field in wanted {
        let fallback = default.and_then(|d| match d {
            Value::Struct(fields) => fields.iter().find(|(n, _)| n == field.name).map(|(_, v)| v),
            _ => None,
        });
        match have.iter().position(|(n, _)| n == field.name) {
            Some(at) => {
                let (_, v) = have.swap_remove(at);
                let fitted =
                    fit_fields(v, &field.shape, fallback).map_err(|e| e.within(field.name))?;
                out.push((field.name.to_owned(), fitted));
            }
            None => match fallback {
                Some(v) => out.push((field.name.to_owned(), v.clone())),
                None => {
                    return Err(ReflectError::Missing {
                        path: field.name.to_owned(),
                    });
                }
            },
        }
    }
    Ok(Value::Struct(out))
}

/// Removes a component, saying whether the entity had it.
fn remove_component<T: Component>(world: &mut World, entity: Entity) -> bool {
    world.remove::<T>(entity).is_some()
}

/// How a template writes a plain component into a new row without its type (`DECISIONS.md`, "ECS
/// templates, step 10").
#[derive(Clone, Copy)]
pub(crate) struct RowWriting {
    /// The component's own type, to match a typed value a per-entity edit sets.
    pub(crate) type_id: fn() -> std::any::TypeId,
    /// Writes a checked value.
    pub(crate) from_value: fn(&Value, &mut crate::bundle::BundleWriter<'_, '_>),
    /// Writes a typed value, boxed.
    pub(crate) from_any: fn(Box<dyn Any + Send>, &mut crate::bundle::BundleWriter<'_, '_>),
}

/// Writes a template's value, checked when the template loaded, as its type.
fn write_from_value<T: Component + Reflect>(
    value: &Value,
    writer: &mut crate::bundle::BundleWriter<'_, '_>,
) {
    let value = T::from_value(value).expect("a template's values are checked when it loads");
    crate::bundle::BundleItem::write(value, writer);
}

/// Writes a typed value a per-entity edit set.
fn write_from_any<T: Component>(
    value: Box<dyn Any + Send>,
    writer: &mut crate::bundle::BundleWriter<'_, '_>,
) {
    let value = *value
        .downcast::<T>()
        .expect("a template row holds each value as its own type");
    crate::bundle::BundleItem::write(value, writer);
}

impl std::fmt::Debug for Reflection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Reflection")
    }
}

impl Reflection {
    /// The reflection of a component that implements [`Reflect`].
    pub const fn of<T: Component + Reflect>() -> Reflection {
        Reflection {
            schema: <T as Reflect>::schema,
            get: get_value::<T>,
            set: set_value::<T>,
            check: check_value::<T>,
            migrations: <T as Reflect>::migrations,
            stable_id: type_stable_id::<T>,
            skipped: <T as Reflect>::skipped_fields,
            remove: Some(remove_component::<T>),
            default: <T as Reflect>::default_value,
            row: Some(RowWriting {
                type_id: std::any::TypeId::of::<T>,
                from_value: write_from_value::<T>,
                from_any: write_from_any::<T>,
            }),
        }
    }
}

fn type_stable_id<T: Reflect>() -> StableTypeId {
    T::schema().stable_id()
}

/// FNV-1a over several byte strings, as if joined.
fn fnv1a_64_parts(parts: &[&[u8]]) -> u64 {
    let mut joined = Vec::new();
    for part in parts {
        joined.extend_from_slice(part);
    }
    fnv1a_64(&joined)
}

/// A special kind's stable id: `Kind<path>` hashed, so one type's kinds don't collide.
fn kind_stable_id<T: Reflect>(kind: &str) -> StableTypeId {
    StableTypeId(fnv1a_64_parts(&[
        kind.as_bytes(),
        b"<",
        T::schema().path.as_bytes(),
        b">",
    ]))
}

fn shared_id<T: Reflect>() -> StableTypeId {
    kind_stable_id::<T>("Shared")
}

fn const_shared_id<T: Reflect>() -> StableTypeId {
    kind_stable_id::<T>("ConstShared")
}

fn per_chunk_id<T: Reflect>() -> StableTypeId {
    kind_stable_id::<T>("PerChunk")
}

fn get_shared<T: crate::component::SharedComponent + Reflect>(
    world: &World,
    entity: Entity,
) -> Option<Value> {
    world.shared::<T>(entity).map(Reflect::to_value)
}

fn set_shared<T: crate::component::SharedComponent + Reflect>(
    world: &mut World,
    entity: Entity,
    value: &Value,
) -> Result<(), ReflectError> {
    let value = T::from_value(value)?;
    if world.set_shared(entity, value) {
        Ok(())
    } else {
        Err(ReflectError::NoEntity)
    }
}

fn get_const_shared<T: crate::component::SharedComponent + Reflect>(
    world: &World,
    entity: Entity,
) -> Option<Value> {
    world.const_shared::<T>(entity).map(Reflect::to_value)
}

fn set_const_shared<T: crate::component::SharedComponent + Reflect>(
    world: &mut World,
    entity: Entity,
    value: &Value,
) -> Result<(), ReflectError> {
    let value = T::from_value(value)?;
    if world.set_const_shared(entity, value) {
        Ok(())
    } else {
        Err(ReflectError::NoEntity)
    }
}

fn get_per_chunk<T: crate::component::ChunkComponent + Reflect>(
    world: &World,
    entity: Entity,
) -> Option<Value> {
    world.chunk_component::<T>(entity).map(Reflect::to_value)
}

/// Gives the entity's chunk the component if it lacks it, then sets the chunk's value.
fn set_per_chunk<T: crate::component::ChunkComponent + Reflect>(
    world: &mut World,
    entity: Entity,
    value: &Value,
) -> Result<(), ReflectError> {
    let value = T::from_value(value)?;
    if !world.add_per_chunk::<T>(entity) {
        return Err(ReflectError::NoEntity);
    }
    *world
        .chunk_component_mut::<T>(entity)
        .ok_or(ReflectError::NoEntity)? = value;
    Ok(())
}

/// How saves reach a shared component type's values, both as `Shared<T>` and as `ConstShared<T>`:
/// set as [`crate::component::SharedComponent::REFLECT`] (`DECISIONS.md`, "ECS saves, step 6").
#[derive(Clone, Copy, Debug)]
pub struct SharedReflection {
    pub(crate) shared: Reflection,
    pub(crate) const_shared: Reflection,
}

impl SharedReflection {
    pub const fn of<T: crate::component::SharedComponent + Reflect>() -> SharedReflection {
        SharedReflection {
            shared: Reflection {
                schema: <T as Reflect>::schema,
                get: get_shared::<T>,
                set: set_shared::<T>,
                check: check_value::<T>,
                migrations: <T as Reflect>::migrations,
                stable_id: shared_id::<T>,
                row: None,
                remove: None,
                default: <T as Reflect>::default_value,
                skipped: <T as Reflect>::skipped_fields,
            },
            const_shared: Reflection {
                schema: <T as Reflect>::schema,
                get: get_const_shared::<T>,
                set: set_const_shared::<T>,
                check: check_value::<T>,
                migrations: <T as Reflect>::migrations,
                stable_id: const_shared_id::<T>,
                row: None,
                remove: None,
                default: <T as Reflect>::default_value,
                skipped: <T as Reflect>::skipped_fields,
            },
        }
    }
}

/// How saves reach a chunk component type's values: set as
/// [`crate::component::ChunkComponent::REFLECT`]. A row's value is its chunk's.
#[derive(Clone, Copy, Debug)]
pub struct ChunkReflection {
    pub(crate) per_chunk: Reflection,
}

impl ChunkReflection {
    pub const fn of<T: crate::component::ChunkComponent + Reflect>() -> ChunkReflection {
        ChunkReflection {
            per_chunk: Reflection {
                schema: <T as Reflect>::schema,
                get: get_per_chunk::<T>,
                set: set_per_chunk::<T>,
                check: check_value::<T>,
                migrations: <T as Reflect>::migrations,
                stable_id: per_chunk_id::<T>,
                row: None,
                remove: None,
                default: <T as Reflect>::default_value,
                skipped: <T as Reflect>::skipped_fields,
            },
        }
    }
}

fn check_value<T: Reflect>(value: &Value) -> Result<(), ReflectError> {
    T::from_value(value).map(|_| ())
}

fn get_value<T: Component + Reflect>(world: &World, entity: Entity) -> Option<Value> {
    world.get::<T>(entity).map(Reflect::to_value)
}

/// Reads the whole value first, so a bad one changes nothing, then inserts it as a game would.
fn set_value<T: Component + Reflect>(
    world: &mut World,
    entity: Entity,
    value: &Value,
) -> Result<(), ReflectError> {
    let value = T::from_value(value)?;
    if world.insert(entity, value) {
        Ok(())
    } else {
        Err(ReflectError::NoEntity)
    }
}

impl World {
    /// The one component with this name, short (`Health`) or as its full type path.
    pub(crate) fn reflected_component(
        &self,
        name: &str,
    ) -> Result<(ComponentId, Reflection), ReflectError> {
        let id = match self.components.by_name(name).as_slice() {
            [] => {
                return Err(ReflectError::UnknownComponent {
                    name: name.to_owned(),
                });
            }
            [id] => *id,
            _ => {
                return Err(ReflectError::Ambiguous {
                    name: name.to_owned(),
                });
            }
        };
        let reflect = self
            .components
            .info(id)
            .reflect
            .ok_or_else(|| ReflectError::Opaque {
                name: name.to_owned(),
            })?;
        Ok((id, reflect))
    }

    /// A reflected component's schema, by name; none for an unknown or opaque one.
    pub fn schema(&self, name: &str) -> Option<Schema> {
        self.reflected_component(name)
            .ok()
            .map(|(_, r)| (r.schema)())
    }

    /// An entity's component, by name, as a value. An entity without it has none.
    pub fn value(&self, entity: Entity, name: &str) -> Result<Value, ReflectError> {
        let (_, reflect) = self.reflected_component(name)?;
        if !self.contains(entity) {
            return Err(ReflectError::NoEntity);
        }
        (reflect.get)(self, entity).ok_or_else(|| ReflectError::Missing {
            path: name.to_owned(),
        })
    }

    /// Sets an entity's component, by name, from a value, as `insert` would: hooks fire and it counts
    /// as a change. A value that doesn't fit changes nothing, and the error names the field.
    pub fn set_value(
        &mut self,
        entity: Entity,
        name: &str,
        value: &Value,
    ) -> Result<(), ReflectError> {
        let (_, reflect) = self.reflected_component(name)?;
        (reflect.set)(self, entity, value).map_err(|e| e.within(name))
    }

    /// The registered components that are reflected, by short name, in registration order.
    pub fn reflected(&self) -> Vec<String> {
        self.named_components(true)
    }

    /// The registered components that aren't reflected, by short name, in registration order.
    pub fn opaque(&self) -> Vec<String> {
        self.named_components(false)
    }

    /// Components a game registered (not relation marks or the engine's own), reflected or not.
    fn named_components(&self, reflected: bool) -> Vec<String> {
        self.components
            .ids()
            .map(|id| self.components.info(id))
            .filter(|info| info.kind != Some("Pair") && !info.name.starts_with("engine_ecs::"))
            .filter(|info| info.reflect.is_some() == reflected)
            .map(crate::component::ComponentInfo::short_name)
            .collect()
    }
}

/// An entity's 128-bit id for saves, the network and agent references, opt-in
/// (`docs/design/ecs.md`, "Entities"; `DECISIONS.md`, "ECS stable ids, step 3"). The world keeps a map
/// from it to the entity, and `World::give_stable_id` draws one from the world's seed.
///
/// It's sparse, since few entities have one, and an instance of a prefab never copies it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct StableId(pub u128);

impl Component for StableId {
    const STORAGE: crate::component::Storage = crate::component::Storage::Sparse;
    const INSTANCE: crate::component::Instance = crate::component::Instance::Skip;
    const HOOKS: crate::component::Hooks = crate::component::Hooks {
        on_add: None,
        on_insert: Some(stable_inserted),
        on_replace: Some(stable_leaving),
        on_remove: Some(stable_leaving),
    };
    const REFLECT: Option<Reflection> = Some(Reflection::of::<StableId>());
}

/// Files the entity under its new id, refusing an id another entity holds.
fn stable_inserted(world: &mut crate::hook::HookWorld<'_>, entity: Entity) {
    let id = world.get::<StableId>(entity).expect("just inserted").0;
    let held = world.world.stable_ids.insert(id, entity);
    if let Some(other) = held
        && other != entity
    {
        world.world.stable_ids.insert(id, other);
        panic!("stable id {id:032x} is already {other:?}'s, so {entity:?} can't have it too");
    }
}

/// Unfiles the entity's id as it's replaced or removed.
fn stable_leaving(world: &mut crate::hook::HookWorld<'_>, entity: Entity) {
    let id = world.get::<StableId>(entity).expect("still there").0;
    if world.world.stable_ids.get(&id) == Some(&entity) {
        world.world.stable_ids.remove(&id);
    }
}

/// Written as 32 hex digits, which reads well in JSON and keeps all 128 bits.
impl Reflect for StableId {
    fn schema() -> Schema {
        Schema {
            name: "StableId",
            path: "engine_ecs::StableId",
            docs: "An entity's 128-bit id for saves, the network and agent references.",
            version: 1,
            shape: Shape::String,
        }
    }
    fn to_value(&self) -> Value {
        Value::Str(format!("{:032x}", self.0))
    }
    fn from_value(value: &Value) -> Result<StableId, ReflectError> {
        let Value::Str(text) = value else {
            return Err(ReflectError::mismatch("a string", value));
        };
        if text.len() != 32 || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(ReflectError::OutOfRange {
                path: String::new(),
                value: text.clone(),
                target: "a stable id of 32 hex digits",
            });
        }
        u128::from_str_radix(text, 16)
            .map(StableId)
            .map_err(|_| ReflectError::OutOfRange {
                path: String::new(),
                value: text.clone(),
                target: "a stable id of 32 hex digits",
            })
    }
}

impl World {
    /// The component registered under a stable type id, if any.
    pub fn component_by_stable_id(&self, id: StableTypeId) -> Option<ComponentId> {
        self.components.by_stable_id(id)
    }

    /// An entity's stable id, if it has one.
    pub fn stable_id(&self, entity: Entity) -> Option<StableId> {
        self.get::<StableId>(entity).copied()
    }

    /// The live entity with this stable id, if any.
    pub fn find_stable(&self, id: StableId) -> Option<Entity> {
        self.stable_ids.get(&id.0).copied()
    }

    /// The entity's stable id, drawn from the world's seed if it has none yet: four 32-bit draws from
    /// a `Pcg32` stream of its own, so the same seed and order give the same ids. An id another entity
    /// holds is drawn again. None if the entity isn't live.
    pub fn give_stable_id(&mut self, entity: Entity) -> Option<StableId> {
        if !self.contains(entity) {
            return None;
        }
        if let Some(id) = self.stable_id(entity) {
            return Some(id);
        }
        let id = loop {
            let draw = (0..4).fold(0u128, |id, _| {
                (id << 32) | u128::from(self.stable_rng.next_u32())
            });
            if !self.stable_ids.contains_key(&draw) {
                break StableId(draw);
            }
        };
        self.insert(entity, id);
        Some(id)
    }
}

/// One migration step: a value at version `from`, turned into version `from + 1`'s.
#[derive(Clone, Copy, Debug)]
pub struct Migration {
    pub from: u32,
    pub run: fn(Value) -> Result<Value, ReflectError>,
}

/// A value saved at version `from`, brought to the type's current version through its migrations,
/// one step at a time. Data from a later version than this build's is refused.
pub fn migrate<T: Reflect>(value: Value, from: u32) -> Result<Value, ReflectError> {
    run_migrations(&T::schema(), &T::migrations(), value, from)
}

pub(crate) fn run_migrations(
    schema: &Schema,
    migrations: &[Migration],
    mut value: Value,
    from: u32,
) -> Result<Value, ReflectError> {
    let name = schema.name.to_owned();
    if from > schema.version {
        return Err(ReflectError::NewerVersion {
            name,
            found: from,
            current: schema.version,
        });
    }
    for step in from..schema.version {
        let migration = migrations.iter().find(|m| m.from == step).ok_or_else(|| {
            ReflectError::NoMigration {
                name: name.clone(),
                from: step,
            }
        })?;
        value = (migration.run)(value).map_err(|error| ReflectError::Migrating {
            name: name.clone(),
            from: step,
            error: Box::new(error),
        })?;
    }
    Ok(value)
}

/// Edits for migrations, on a struct value.
impl Value {
    fn fields_mut(&mut self) -> Result<&mut Vec<(String, Value)>, ReflectError> {
        match self {
            Value::Struct(fields) => Ok(fields),
            other => Err(ReflectError::mismatch("a struct", other)),
        }
    }

    fn missing(name: &str) -> ReflectError {
        ReflectError::Missing {
            path: name.to_owned(),
        }
    }

    /// Renames a field, keeping its place.
    pub fn rename_field(&mut self, from: &str, to: &str) -> Result<(), ReflectError> {
        let fields = self.fields_mut()?;
        if fields.iter().any(|(n, _)| n == to) {
            return Err(ReflectError::AlreadyThere {
                path: to.to_owned(),
            });
        }
        let field = fields
            .iter_mut()
            .find(|(n, _)| n == from)
            .ok_or_else(|| Value::missing(from))?;
        to.clone_into(&mut field.0);
        Ok(())
    }

    /// Adds a field at the end.
    pub fn add_field(&mut self, name: &str, value: Value) -> Result<(), ReflectError> {
        let fields = self.fields_mut()?;
        if fields.iter().any(|(n, _)| n == name) {
            return Err(ReflectError::AlreadyThere {
                path: name.to_owned(),
            });
        }
        fields.push((name.to_owned(), value));
        Ok(())
    }

    /// Removes a field, returning its value.
    pub fn remove_field(&mut self, name: &str) -> Result<Value, ReflectError> {
        let fields = self.fields_mut()?;
        let at = fields
            .iter()
            .position(|(n, _)| n == name)
            .ok_or_else(|| Value::missing(name))?;
        Ok(fields.remove(at).1)
    }

    /// Changes a field through `change`; an error from it is named by the field.
    pub fn map_field(
        &mut self,
        name: &str,
        change: impl FnOnce(Value) -> Result<Value, ReflectError>,
    ) -> Result<(), ReflectError> {
        let fields = self.fields_mut()?;
        let field = fields
            .iter_mut()
            .find(|(n, _)| n == name)
            .ok_or_else(|| Value::missing(name))?;
        let old = std::mem::replace(&mut field.1, Value::Bool(false));
        field.1 = change(old).map_err(|e| e.within(name))?;
        Ok(())
    }
}

impl World {
    /// A component's value saved at version `from`, by name, brought to its current version.
    pub fn migrate(&self, name: &str, value: Value, from: u32) -> Result<Value, ReflectError> {
        let (_, reflect) = self.reflected_component(name)?;
        run_migrations(&(reflect.schema)(), &(reflect.migrations)(), value, from)
    }
}

/// A relation's pairs: each source, its target, and the pair's data.
pub type Pairs = Vec<(Entity, Entity, Value)>;

/// How saves reach a relation without its type: its stable path, and its data's reflection
/// (`DECISIONS.md`, "ECS saves, step 6"). Set as [`crate::relation::Relation::REFLECT`].
#[derive(Clone, Copy)]
pub struct RelationReflection {
    pub(crate) path: &'static str,
    pub(crate) data_schema: fn() -> Schema,
    pub(crate) data_migrations: fn() -> Vec<Migration>,
    /// Every pair the entities are sources of, in their order, with its data.
    pub(crate) pairs: fn(&World, &[Entity]) -> Pairs,
    /// Makes a pair, or sets an existing one's data, so each side of a symmetric pair keeps its own.
    pub(crate) set_pair: fn(&mut World, Entity, Entity, &Value) -> Result<(), ReflectError>,
    /// Removes a pair, saying whether it was there.
    pub(crate) unset_pair: fn(&mut World, Entity, Entity) -> bool,
}

fn relation_unset<R: crate::relation::Relation>(
    world: &mut World,
    source: Entity,
    target: Entity,
) -> bool {
    world.unrelate::<R>(source, target).is_some()
}

impl std::fmt::Debug for RelationReflection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RelationReflection")
            .field("path", &self.path)
            .finish_non_exhaustive()
    }
}

impl RelationReflection {
    /// The reflection of a relation whose data is reflected, filed under `path`, which its stable id
    /// hashes, so moving the code keeps it.
    pub const fn of<R: crate::relation::Relation>(path: &'static str) -> RelationReflection
    where
        R::Data: Reflect,
    {
        RelationReflection {
            path,
            data_schema: <R::Data as Reflect>::schema,
            data_migrations: <R::Data as Reflect>::migrations,
            pairs: relation_pairs::<R>,
            set_pair: relation_set::<R>,
            unset_pair: relation_unset::<R>,
        }
    }

    /// Its stable id: its path hashed with 64-bit FNV-1a, as a type's is.
    pub fn stable_id(&self) -> StableTypeId {
        StableTypeId(fnv1a_64(self.path.as_bytes()))
    }
}

fn relation_pairs<R: crate::relation::Relation>(world: &World, entities: &[Entity]) -> Pairs
where
    R::Data: Reflect,
{
    let mut out = Vec::new();
    for source in entities {
        for (target, data) in world.targets::<R>(*source) {
            out.push((*source, target, data.to_value()));
        }
    }
    out
}

fn relation_set<R: crate::relation::Relation>(
    world: &mut World,
    source: Entity,
    target: Entity,
    value: &Value,
) -> Result<(), ReflectError>
where
    R::Data: Reflect,
{
    let data = <R::Data as Reflect>::from_value(value)?;
    if let Some(pair) = world.pair_mut::<R>(source, target) {
        *pair = data;
        return Ok(());
    }
    world
        .try_relate::<R>(source, target, data)
        .map_err(|e| ReflectError::Refused {
            message: e.to_string(),
        })
}
