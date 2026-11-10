//! JSON for reflected values and entities (`docs/design/ecs.md`, "Reflection, schema and
//! serialization"; `DECISIONS.md`, "ECS formats, step 4"). It's the crate's own small writer and reader,
//! driven by a value's [`Shape`], so it needs no serde.
//!
//! The forms are serde_json's usual ones:
//! - a struct is an object with its fields in declared order;
//! - a tuple struct with one field is that field, one with more is an array, and a unit struct is
//!   `null`;
//! - a unit variant is `"Calm"`, and a variant with data is `{"Angry": 3}`, `{"Torn": [3, true]}` or
//!   `{"Lost": {"since": 12}}`;
//! - an option is `null` or its value;
//! - a map with string keys is an object, and any other map an array of `[key, value]` pairs;
//! - an entity is its handle, `"12v0"`.
//!
//! JSON can't hold NaN or the infinities, and many readers lose integers beyond ±2^53, so those are
//! written as strings: `"NaN"`, `"inf"`, `"-inf"`, `"9007199254740993"`. The reader takes either form.

use crate::entity::Entity;
use crate::reflect::{Reflect, ReflectError, Shape, Value, VariantFields};
use crate::world::World;
use std::fmt::Write as _;

/// The largest integer every JSON reader holds exactly: 2^53.
const EXACT: u64 = 1 << 53;

/// What went wrong reading JSON.
#[derive(Clone, Debug, PartialEq)]
pub enum JsonError {
    /// The text isn't JSON: where, counting from 1, and what was wrong.
    Syntax {
        line: usize,
        column: usize,
        message: String,
    },
    /// The JSON doesn't fit the type.
    Value(ReflectError),
}

impl std::fmt::Display for JsonError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            JsonError::Syntax {
                line,
                column,
                message,
            } => write!(f, "line {line}, column {column}: {message}"),
            JsonError::Value(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for JsonError {}

impl From<ReflectError> for JsonError {
    fn from(error: ReflectError) -> JsonError {
        JsonError::Value(error)
    }
}

/// A reflected value as JSON.
pub fn write<T: Reflect>(value: &T) -> String {
    to_json(&value.to_value(), &T::schema().shape)
}

/// A reflected value read from JSON.
pub fn read<T: Reflect>(text: &str) -> Result<T, JsonError> {
    let value = from_json(text, &T::schema().shape)?;
    Ok(T::from_value(&value)?)
}

/// A value as JSON, in the forms its shape calls for.
pub fn to_json(value: &Value, shape: &Shape) -> String {
    let mut out = String::new();
    write_value(&mut out, value, shape);
    out
}

/// A value read from JSON, in the forms its shape calls for. The value is checked against the
/// shape, not yet against the type, which `Reflect::from_value` does.
pub fn from_json(text: &str, shape: &Shape) -> Result<Value, JsonError> {
    let json = parse(text)?;
    Ok(to_value(&json, shape)?)
}

/// Whether a struct's fields are a tuple struct's, named `"0"`, `"1"` and so on.
fn tuple_fields(names: impl Iterator<Item = &'static str>) -> bool {
    names.enumerate().all(|(i, n)| n == i.to_string())
}

/// Text as a JSON string, quoted and escaped.
pub fn quote(text: &str) -> String {
    let mut out = String::new();
    write_str(&mut out, text);
    out
}

pub(crate) fn write_str(out: &mut String, text: &str) {
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

/// Whether a float reads better with an exponent: from 1e16 up, or below 1e-5.
fn exponent_form(magnitude: f64) -> bool {
    magnitude >= 1e16 || (magnitude != 0.0 && magnitude < 1e-5)
}

/// A finite float in the shortest text that reads back as itself, with an exponent when very large
/// or very small. NaN and the infinities are strings.
fn write_float(out: &mut String, value: f64, bits: u8) {
    if value.is_nan() {
        out.push_str("\"NaN\"");
    } else if value.is_infinite() {
        out.push_str(if value > 0.0 { "\"inf\"" } else { "\"-inf\"" });
    } else if bits == 32 {
        // The shortest text that reads back as this f32, not the f64 it was widened to.
        #[allow(
            clippy::cast_possible_truncation,
            reason = "it was an f32 before it was widened"
        )]
        let narrow = value as f32;
        if exponent_form(value.abs()) {
            let _ = write!(out, "{narrow:e}");
        } else {
            let _ = write!(out, "{narrow}");
        }
    } else if exponent_form(value.abs()) {
        let _ = write!(out, "{value:e}");
    } else {
        let _ = write!(out, "{value}");
    }
}

fn write_value(out: &mut String, value: &Value, shape: &Shape) {
    match (value, shape) {
        (Value::Bool(b), _) => out.push_str(if *b { "true" } else { "false" }),
        (Value::Int(i), _) => {
            if i.unsigned_abs() > EXACT {
                let _ = write!(out, "\"{i}\"");
            } else {
                let _ = write!(out, "{i}");
            }
        }
        (Value::UInt(u), _) => {
            if *u > EXACT {
                let _ = write!(out, "\"{u}\"");
            } else {
                let _ = write!(out, "{u}");
            }
        }
        (Value::Float(f), Shape::Float { bits }) => write_float(out, *f, *bits),
        (Value::Float(f), _) => write_float(out, *f, 64),
        (Value::Str(s), _) => write_str(out, s),
        (Value::Entity(e), _) => write_str(out, &e.to_string()),
        (Value::List(items), shape) => {
            let element = |i: usize| match shape {
                Shape::List(inner) | Shape::Array(inner, _) => (**inner).clone(),
                Shape::Tuple(shapes) => shapes.get(i).cloned().unwrap_or(Shape::Bool),
                _ => Shape::Bool,
            };
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_value(out, item, &element(i));
            }
            out.push(']');
        }
        (Value::Map(entries), Shape::Map(key, inner)) => {
            if **key == Shape::String {
                out.push('{');
                for (i, (k, v)) in entries.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    write_value(out, k, key);
                    out.push(':');
                    write_value(out, v, inner);
                }
                out.push('}');
            } else {
                out.push('[');
                for (i, (k, v)) in entries.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    out.push('[');
                    write_value(out, k, key);
                    out.push(',');
                    write_value(out, v, inner);
                    out.push(']');
                }
                out.push(']');
            }
        }
        (Value::Option(None), _) => out.push_str("null"),
        (Value::Option(Some(v)), Shape::Option(inner)) => write_value(out, v, inner),
        (Value::Struct(fields), Shape::Struct { fields: shapes, .. }) => {
            let shape_of = |name: &str| {
                shapes
                    .iter()
                    .find(|f| f.name == name)
                    .map_or(Shape::Bool, |f| f.shape.clone())
            };
            if shapes.is_empty() {
                out.push_str("null");
            } else if tuple_fields(shapes.iter().map(|f| f.name)) {
                if fields.len() == 1 {
                    write_value(out, &fields[0].1, &shape_of(&fields[0].0));
                } else {
                    out.push('[');
                    for (i, (name, v)) in fields.iter().enumerate() {
                        if i > 0 {
                            out.push(',');
                        }
                        write_value(out, v, &shape_of(name));
                    }
                    out.push(']');
                }
            } else {
                write_fields(out, fields, &shape_of);
            }
        }
        (Value::Enum { variant, value }, Shape::Enum { variants, .. }) => {
            let fields = variants
                .iter()
                .find(|v| v.name == variant)
                .map(|v| &v.fields);
            match (value, fields) {
                (None, _) | (_, None | Some(VariantFields::Unit)) => write_str(out, variant),
                (Some(inner), Some(VariantFields::Tuple(shapes))) => {
                    out.push('{');
                    write_str(out, variant);
                    out.push(':');
                    match (&**inner, shapes.as_slice()) {
                        (Value::List(items), [only]) if items.len() == 1 => {
                            write_value(out, &items[0], only);
                        }
                        (inner, _) => write_value(out, inner, &Shape::Tuple(shapes.clone())),
                    }
                    out.push('}');
                }
                (Some(inner), Some(VariantFields::Struct(shapes))) => {
                    out.push('{');
                    write_str(out, variant);
                    out.push(':');
                    if let Value::Struct(fields) = &**inner {
                        let shape_of = |name: &str| {
                            shapes
                                .iter()
                                .find(|f| f.name == name)
                                .map_or(Shape::Bool, |f| f.shape.clone())
                        };
                        write_fields(out, fields, &shape_of);
                    }
                    out.push('}');
                }
            }
        }
        // A value that doesn't match its shape has no JSON; `to_value` never makes one.
        _ => out.push_str("null"),
    }
}

fn write_fields(out: &mut String, fields: &[(String, Value)], shape_of: &dyn Fn(&str) -> Shape) {
    out.push('{');
    for (i, (name, v)) in fields.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        write_str(out, name);
        out.push(':');
        write_value(out, v, &shape_of(name));
    }
    out.push('}');
}

/// Parsed JSON, before it's fitted to a shape. Numbers keep their text so integers stay exact. Public
/// so the agent API can read requests with the same parser (`DECISIONS.md`, "ECS agent service, Phase
/// 4 steps 1 and 2").
#[derive(Clone, Debug, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    Number(String),
    Str(String),
    Array(Vec<Json>),
    Object(Vec<(String, Json)>),
}

impl Json {
    /// A member of an object by key; none for a missing key or anything but an object.
    pub fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Json::Object(members) => members.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Json::Str(text) => Some(text),
            _ => None,
        }
    }

    /// A whole number that fits `u64`, from a number or a decimal string.
    pub fn as_u64(&self) -> Option<u64> {
        match self {
            Json::Number(text) | Json::Str(text) => text.parse().ok(),
            _ => None,
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Json::Bool(b) => Some(*b),
            _ => None,
        }
    }

    pub fn as_array(&self) -> Option<&[Json]> {
        match self {
            Json::Array(items) => Some(items),
            _ => None,
        }
    }

    pub fn as_object(&self) -> Option<&[(String, Json)]> {
        match self {
            Json::Object(members) => Some(members),
            _ => None,
        }
    }

    /// It as JSON text, compact, numbers as they were written.
    pub fn to_text(&self) -> String {
        match self {
            Json::Null => "null".to_owned(),
            Json::Bool(b) => b.to_string(),
            Json::Number(text) => text.clone(),
            Json::Str(text) => quote(text),
            Json::Array(items) => format!(
                "[{}]",
                items
                    .iter()
                    .map(Json::to_text)
                    .collect::<Vec<_>>()
                    .join(",")
            ),
            Json::Object(members) => format!(
                "{{{}}}",
                members
                    .iter()
                    .map(|(k, v)| format!("{}:{}", quote(k), v.to_text()))
                    .collect::<Vec<_>>()
                    .join(",")
            ),
        }
    }

    /// What kind of JSON it is, for an error: "an object", "a string" and so on.
    pub fn kind(&self) -> &'static str {
        match self {
            Json::Null => "null",
            Json::Bool(_) => "a bool",
            Json::Number(_) => "a number",
            Json::Str(_) => "a string",
            Json::Array(_) => "an array",
            Json::Object(_) => "an object",
        }
    }
}

fn mismatch(expected: &'static str, found: &Json) -> ReflectError {
    ReflectError::Mismatch {
        path: String::new(),
        expected,
        found: found.kind(),
    }
}

/// An integer from a JSON number or a decimal string, as `i128` so both signs fit before narrowing.
fn integer(json: &Json, expected: &'static str) -> Result<i128, ReflectError> {
    let text = match json {
        Json::Number(n) | Json::Str(n) => n,
        other => return Err(mismatch(expected, other)),
    };
    text.parse::<i128>().map_err(|_| match json {
        Json::Number(_) => ReflectError::Mismatch {
            path: String::new(),
            expected,
            found: "a fraction",
        },
        _ => ReflectError::Mismatch {
            path: String::new(),
            expected,
            found: "a string",
        },
    })
}

pub(crate) fn to_value(json: &Json, shape: &Shape) -> Result<Value, ReflectError> {
    match shape {
        Shape::Bool => match json {
            Json::Bool(b) => Ok(Value::Bool(*b)),
            other => Err(mismatch("a bool", other)),
        },
        Shape::Int { .. } => {
            let i = integer(json, "an integer")?;
            i64::try_from(i)
                .map(Value::Int)
                .map_err(|_| ReflectError::OutOfRange {
                    path: String::new(),
                    value: i.to_string(),
                    target: "a 64-bit integer",
                })
        }
        Shape::UInt { .. } => {
            let i = integer(json, "an unsigned integer")?;
            u64::try_from(i)
                .map(Value::UInt)
                .map_err(|_| ReflectError::OutOfRange {
                    path: String::new(),
                    value: i.to_string(),
                    target: "a 64-bit unsigned integer",
                })
        }
        Shape::Float { .. } => match json {
            Json::Number(n) => {
                n.parse::<f64>()
                    .map(Value::Float)
                    .map_err(|_| ReflectError::Mismatch {
                        path: String::new(),
                        expected: "a float",
                        found: "a malformed number",
                    })
            }
            Json::Str(s) => match s.as_str() {
                "NaN" => Ok(Value::Float(f64::NAN)),
                "inf" => Ok(Value::Float(f64::INFINITY)),
                "-inf" => Ok(Value::Float(f64::NEG_INFINITY)),
                _ => Err(mismatch("a float", json)),
            },
            other => Err(mismatch("a float", other)),
        },
        Shape::String => match json {
            Json::Str(s) => Ok(Value::Str(s.clone())),
            other => Err(mismatch("a string", other)),
        },
        Shape::Entity => match json {
            Json::Str(s) => crate::dsl::parse_entity(s)
                .map(Value::Entity)
                .ok_or_else(|| ReflectError::Mismatch {
                    path: String::new(),
                    expected: "an entity handle such as \"12v0\"",
                    found: "another string",
                }),
            other => Err(mismatch("an entity", other)),
        },
        Shape::Option(inner) => match json {
            Json::Null => Ok(Value::Option(None)),
            other => Ok(Value::Option(Some(Box::new(to_value(other, inner)?)))),
        },
        Shape::List(inner) => match json {
            Json::Array(items) => elements(items, |_| inner),
            other => Err(mismatch("an array", other)),
        },
        Shape::Array(inner, len) => match json {
            Json::Array(items) if items.len() == *len => elements(items, |_| inner),
            Json::Array(items) => Err(ReflectError::WrongLength {
                path: String::new(),
                expected: *len,
                found: items.len(),
            }),
            other => Err(mismatch("an array", other)),
        },
        Shape::Tuple(shapes) => match json {
            Json::Array(items) if items.len() == shapes.len() => elements(items, |i| &shapes[i]),
            Json::Array(items) => Err(ReflectError::WrongLength {
                path: String::new(),
                expected: shapes.len(),
                found: items.len(),
            }),
            other => Err(mismatch("an array", other)),
        },
        Shape::Map(key, inner) => {
            let mut entries = Vec::new();
            match json {
                Json::Object(fields) if **key == Shape::String => {
                    for (k, v) in fields {
                        let value = to_value(v, inner).map_err(|e| e.within(k))?;
                        entries.push((Value::Str(k.clone()), value));
                    }
                }
                Json::Array(pairs) => {
                    for (i, pair) in pairs.iter().enumerate() {
                        let at = format!("[{i}]");
                        let Json::Array(kv) = pair else {
                            return Err(mismatch("a [key, value] pair", pair).within(&at));
                        };
                        let [k, v] = kv.as_slice() else {
                            return Err(ReflectError::WrongLength {
                                path: at,
                                expected: 2,
                                found: kv.len(),
                            });
                        };
                        entries.push((
                            to_value(k, key).map_err(|e| e.within(&format!("{at}.key")))?,
                            to_value(v, inner).map_err(|e| e.within(&format!("{at}.value")))?,
                        ));
                    }
                }
                other => {
                    let expected = if **key == Shape::String {
                        "an object"
                    } else {
                        "an array of [key, value] pairs"
                    };
                    return Err(mismatch(expected, other));
                }
            }
            entries.sort_by(|a, b| a.0.order(&b.0));
            Ok(Value::Map(entries))
        }
        Shape::Struct { fields, .. } => {
            if fields.is_empty() {
                return match json {
                    Json::Null => Ok(Value::Struct(Vec::new())),
                    other => Err(mismatch("null", other)),
                };
            }
            if tuple_fields(fields.iter().map(|f| f.name)) {
                if let [only] = fields.as_slice() {
                    let value = to_value(json, &only.shape).map_err(|e| e.within(only.name))?;
                    return Ok(Value::Struct(vec![(only.name.to_owned(), value)]));
                }
                let Json::Array(items) = json else {
                    return Err(mismatch("an array", json));
                };
                if items.len() != fields.len() {
                    return Err(ReflectError::WrongLength {
                        path: String::new(),
                        expected: fields.len(),
                        found: items.len(),
                    });
                }
                return fields
                    .iter()
                    .zip(items)
                    .map(|(f, item)| {
                        Ok((
                            f.name.to_owned(),
                            to_value(item, &f.shape).map_err(|e| e.within(f.name))?,
                        ))
                    })
                    .collect::<Result<_, _>>()
                    .map(Value::Struct);
            }
            named_fields(json, fields).map(Value::Struct)
        }
        Shape::Enum { variants, .. } => {
            let (name, payload) = match json {
                Json::Str(name) => (name.as_str(), None),
                Json::Object(entries) if entries.len() == 1 => {
                    (entries[0].0.as_str(), Some(&entries[0].1))
                }
                other => return Err(mismatch("a variant name or {\"Variant\": ...}", other)),
            };
            let variant = variants.iter().find(|v| v.name == name).ok_or_else(|| {
                ReflectError::UnknownVariant {
                    path: String::new(),
                    name: name.to_owned(),
                }
            })?;
            let value = match (&variant.fields, payload) {
                (VariantFields::Unit, None) => None,
                (VariantFields::Unit, Some(other)) => {
                    return Err(mismatch("nothing, for a unit variant", other).within(name));
                }
                (_, None) => {
                    return Err(ReflectError::Missing {
                        path: name.to_owned(),
                    });
                }
                (VariantFields::Tuple(shapes), Some(payload)) => {
                    let list = if let [only] = shapes.as_slice() {
                        Value::List(vec![to_value(payload, only).map_err(|e| e.within(name))?])
                    } else {
                        to_value(payload, &Shape::Tuple(shapes.clone()))
                            .map_err(|e| e.within(name))?
                    };
                    Some(Box::new(list))
                }
                (VariantFields::Struct(fields), Some(payload)) => Some(Box::new(Value::Struct(
                    named_fields(payload, fields).map_err(|e| e.within(name))?,
                ))),
            };
            Ok(Value::Enum {
                variant: name.to_owned(),
                value,
            })
        }
    }
}

fn elements<'s>(items: &[Json], shape: impl Fn(usize) -> &'s Shape) -> Result<Value, ReflectError> {
    items
        .iter()
        .enumerate()
        .map(|(i, item)| to_value(item, shape(i)).map_err(|e| e.within(&format!("[{i}]"))))
        .collect::<Result<_, _>>()
        .map(Value::List)
}

/// An object's fields in the schema's order: every field present, nothing unknown.
fn named_fields(
    json: &Json,
    fields: &[crate::reflect::Field],
) -> Result<Vec<(String, Value)>, ReflectError> {
    let Json::Object(entries) = json else {
        return Err(mismatch("an object", json));
    };
    if let Some((unknown, _)) = entries
        .iter()
        .find(|(k, _)| !fields.iter().any(|f| f.name == k))
    {
        return Err(ReflectError::UnknownField {
            path: String::new(),
            name: unknown.clone(),
        });
    }
    fields
        .iter()
        .map(|f| {
            let json = entries
                .iter()
                .find(|(k, _)| k == f.name)
                .map(|(_, v)| v)
                .ok_or_else(|| ReflectError::Missing {
                    path: f.name.to_owned(),
                })?;
            Ok((
                f.name.to_owned(),
                to_value(json, &f.shape).map_err(|e| e.within(f.name))?,
            ))
        })
        .collect()
}

/// Reads JSON text, refusing anything but one value surrounded by whitespace.
/// Text read as JSON, not yet fitted to any shape.
pub fn parse(text: &str) -> Result<Json, JsonError> {
    let mut parser = Parser {
        bytes: text.as_bytes(),
        at: 0,
    };
    let value = parser.value(0)?;
    parser.skip_space();
    if parser.at < parser.bytes.len() {
        return Err(parser.error("more after the value"));
    }
    Ok(value)
}

/// How deep arrays and objects may nest, so a hostile document can't overflow the stack.
const MAX_DEPTH: usize = 128;

struct Parser<'t> {
    bytes: &'t [u8],
    at: usize,
}

impl Parser<'_> {
    fn error(&self, message: &str) -> JsonError {
        let before = &self.bytes[..self.at.min(self.bytes.len())];
        let line = before.iter().filter(|b| **b == b'\n').count() + 1;
        let line_start = before
            .iter()
            .rposition(|b| *b == b'\n')
            .map_or(0, |p| p + 1);
        let column = String::from_utf8_lossy(&before[line_start..])
            .chars()
            .count()
            + 1;
        JsonError::Syntax {
            line,
            column,
            message: message.to_owned(),
        }
    }

    fn skip_space(&mut self) {
        while let Some(b' ' | b'\t' | b'\n' | b'\r') = self.bytes.get(self.at) {
            self.at += 1;
        }
    }

    fn eat(&mut self, literal: &str) -> bool {
        if self.bytes[self.at..].starts_with(literal.as_bytes()) {
            self.at += literal.len();
            true
        } else {
            false
        }
    }

    fn value(&mut self, depth: usize) -> Result<Json, JsonError> {
        if depth > MAX_DEPTH {
            return Err(self.error("nested too deeply"));
        }
        self.skip_space();
        match self.bytes.get(self.at) {
            None => Err(self.error("expected a value, found the end")),
            Some(b'n') if self.eat("null") => Ok(Json::Null),
            Some(b't') if self.eat("true") => Ok(Json::Bool(true)),
            Some(b'f') if self.eat("false") => Ok(Json::Bool(false)),
            Some(b'"') => self.string().map(Json::Str),
            Some(b'[') => {
                self.at += 1;
                let mut items = Vec::new();
                self.skip_space();
                if self.eat("]") {
                    return Ok(Json::Array(items));
                }
                loop {
                    items.push(self.value(depth + 1)?);
                    self.skip_space();
                    if self.eat(",") {
                        continue;
                    }
                    if self.eat("]") {
                        return Ok(Json::Array(items));
                    }
                    return Err(self.error("expected , or ]"));
                }
            }
            Some(b'{') => {
                self.at += 1;
                let mut entries = Vec::new();
                self.skip_space();
                if self.eat("}") {
                    return Ok(Json::Object(entries));
                }
                loop {
                    self.skip_space();
                    if self.bytes.get(self.at) != Some(&b'"') {
                        return Err(self.error("expected a field name in quotes"));
                    }
                    let key = self.string()?;
                    self.skip_space();
                    if !self.eat(":") {
                        return Err(self.error("expected :"));
                    }
                    let value = self.value(depth + 1)?;
                    entries.push((key, value));
                    self.skip_space();
                    if self.eat(",") {
                        continue;
                    }
                    if self.eat("}") {
                        return Ok(Json::Object(entries));
                    }
                    return Err(self.error("expected , or }"));
                }
            }
            Some(b'-' | b'0'..=b'9') => self.number(),
            Some(_) => Err(self.error("expected a value")),
        }
    }

    /// A number as JSON writes it: `-`, digits without a leading zero, then an optional fraction and
    /// exponent.
    fn number(&mut self) -> Result<Json, JsonError> {
        let start = self.at;
        let digits = |p: &mut Self| {
            let from = p.at;
            while let Some(b'0'..=b'9') = p.bytes.get(p.at) {
                p.at += 1;
            }
            p.at > from
        };
        self.eat("-");
        if self.eat("0") {
            if let Some(b'0'..=b'9') = self.bytes.get(self.at) {
                return Err(self.error("a number can't start with 0"));
            }
        } else if !digits(self) {
            return Err(self.error("expected digits"));
        }
        if self.eat(".") && !digits(self) {
            return Err(self.error("expected digits after ."));
        }
        if let Some(b'e' | b'E') = self.bytes.get(self.at) {
            self.at += 1;
            if let Some(b'+' | b'-') = self.bytes.get(self.at) {
                self.at += 1;
            }
            if !digits(self) {
                return Err(self.error("expected an exponent"));
            }
        }
        let text = std::str::from_utf8(&self.bytes[start..self.at]).expect("ASCII digits");
        Ok(Json::Number(text.to_owned()))
    }

    fn hex4(&mut self) -> Result<u32, JsonError> {
        let digits = self
            .bytes
            .get(self.at..self.at + 4)
            .and_then(|d| std::str::from_utf8(d).ok())
            .and_then(|d| u32::from_str_radix(d, 16).ok())
            .ok_or_else(|| self.error("expected 4 hex digits after \\u"))?;
        self.at += 4;
        Ok(digits)
    }

    fn string(&mut self) -> Result<String, JsonError> {
        self.at += 1;
        let mut out = String::new();
        loop {
            let start = self.at;
            while let Some(b) = self.bytes.get(self.at) {
                if *b == b'"' || *b == b'\\' || *b < 0x20 {
                    break;
                }
                self.at += 1;
            }
            out.push_str(
                std::str::from_utf8(&self.bytes[start..self.at])
                    .map_err(|_| self.error("not UTF-8"))?,
            );
            match self.bytes.get(self.at) {
                None => return Err(self.error("unterminated string")),
                Some(b'"') => {
                    self.at += 1;
                    return Ok(out);
                }
                Some(b'\\') => {
                    self.at += 1;
                    let escape = self.bytes.get(self.at).copied();
                    self.at += 1;
                    match escape {
                        Some(b'"') => out.push('"'),
                        Some(b'\\') => out.push('\\'),
                        Some(b'/') => out.push('/'),
                        Some(b'b') => out.push('\u{8}'),
                        Some(b'f') => out.push('\u{c}'),
                        Some(b'n') => out.push('\n'),
                        Some(b'r') => out.push('\r'),
                        Some(b't') => out.push('\t'),
                        Some(b'u') => {
                            let high = self.hex4()?;
                            let code = if (0xd800..0xdc00).contains(&high) {
                                if !self.eat("\\u") {
                                    return Err(self.error("a high surrogate needs its low half"));
                                }
                                let low = self.hex4()?;
                                if !(0xdc00..0xe000).contains(&low) {
                                    return Err(self.error("expected a low surrogate"));
                                }
                                0x10000 + ((high - 0xd800) << 10) + (low - 0xdc00)
                            } else {
                                high
                            };
                            out.push(
                                char::from_u32(code)
                                    .ok_or_else(|| self.error("not a character"))?,
                            );
                        }
                        _ => return Err(self.error("unknown escape")),
                    }
                }
                Some(_) => return Err(self.error("a control character must be escaped")),
            }
        }
    }
}

impl World {
    /// An entity's components it owns, in registration order, reflected or not, leaving out relation
    /// marks and `StableId`, which the JSON names on its own.
    pub(crate) fn listed_components(&self, entity: Entity) -> Vec<crate::component::ComponentId> {
        let Some(at) = self.location(entity) else {
            return Vec::new();
        };
        let components = &self.components;
        let dense = self.archetypes[at.archetype() as usize]
            .signature()
            .iter()
            .copied();
        let sparse = components.sparse_ids().filter(|id| {
            self.sparse
                .contains_erased(components.info(*id).type_id, entity)
        });
        let mut ids: Vec<_> = dense
            .chain(sparse)
            .filter(|id| {
                let info = components.info(*id);
                info.kind != Some("Pair")
                    && info.type_id != std::any::TypeId::of::<crate::reflect::StableId>()
            })
            .collect();
        ids.sort_by_key(|id| id.index());
        ids
    }

    /// One entity as JSON: its handle, its stable id if it has one, its reflected components by short
    /// name, and the names of its opaque ones. None if it isn't live.
    pub fn entity_json(&self, entity: Entity) -> Option<String> {
        if !self.contains(entity) {
            return None;
        }
        let mut out = String::from("{\"entity\":");
        write_str(&mut out, &entity.to_string());
        if let Some(id) = self.stable_id(entity) {
            out.push_str(",\"stable_id\":");
            write_str(&mut out, &format!("{:032x}", id.0));
        }
        out.push_str(",\"components\":{");
        let mut opaque = Vec::new();
        let mut first = true;
        for id in self.listed_components(entity) {
            let info = self.components.info(id);
            let Some(reflect) = info.reflect else {
                opaque.push(info.short_name());
                continue;
            };
            let Some(value) = (reflect.get)(self, entity) else {
                continue;
            };
            if !first {
                out.push(',');
            }
            first = false;
            write_str(&mut out, &info.short_name());
            out.push(':');
            write_value(&mut out, &value, &(reflect.schema)().shape);
        }
        out.push_str("},\"opaque\":[");
        for (i, name) in opaque.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            write_str(&mut out, name);
        }
        out.push_str("]}");
        Some(out)
    }

    /// Sets an entity's components from JSON shaped like [`World::entity_json`]'s: each named
    /// component, as `set_value` would. Every component is read and checked first, so a bad one
    /// changes nothing. Other keys are ignored.
    pub fn set_entity_json(&mut self, entity: Entity, text: &str) -> Result<(), JsonError> {
        if !self.contains(entity) {
            return Err(JsonError::Value(ReflectError::NoEntity));
        }
        let json = parse(text)?;
        let Json::Object(top) = &json else {
            return Err(JsonError::Value(mismatch("an object", &json)));
        };
        let Some((_, Json::Object(components))) = top.iter().find(|(k, _)| k == "components")
        else {
            return Err(JsonError::Value(ReflectError::Missing {
                path: "components".to_owned(),
            }));
        };
        let mut values = Vec::new();
        for (name, json) in components {
            let (_, reflect) = self.reflected_component(name)?;
            let value = to_value(json, &(reflect.schema)().shape).map_err(|e| e.within(name))?;
            (reflect.check)(&value).map_err(|e| e.within(name))?;
            values.push((name, reflect, value));
        }
        for (name, reflect, value) in values {
            (reflect.set)(self, entity, &value).map_err(|e| e.within(name))?;
        }
        Ok(())
    }
}

/// The JSON Schema meta-schema for draft 2020-12 (JSON Schema Validation 2020-12, section 5).
const DRAFT: &str = "https://json-schema.org/draft/2020-12/schema";

/// A JSON object written in the order its keys were added, each value already JSON text.
#[derive(Default)]
struct Object(Vec<(&'static str, String)>);

impl Object {
    fn with(mut self, key: &'static str, value: String) -> Object {
        self.0.push((key, value));
        self
    }

    fn text(&self) -> String {
        let mut out = String::from("{");
        for (i, (k, v)) in self.0.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            write_str(&mut out, k);
            out.push(':');
            out.push_str(v);
        }
        out.push('}');
        out
    }
}

fn quoted(text: &str) -> String {
    let mut out = String::new();
    write_str(&mut out, text);
    out
}

fn array(items: impl IntoIterator<Item = String>) -> String {
    format!("[{}]", items.into_iter().collect::<Vec<_>>().join(","))
}

/// A bound as JSON: whole numbers without a fraction.
fn bound(value: f64) -> String {
    let mut out = String::new();
    write_float(&mut out, value, 64);
    out
}

/// An integer's bounds: its width's, narrowed by a range hint.
#[allow(
    clippy::cast_possible_truncation,
    reason = "a hint's bound is rounded inward to a whole number inside the width's"
)]
fn integer_bounds(signed: bool, bits: u8, range: Option<(f64, f64)>) -> (i128, i128) {
    let (mut low, mut high) = if signed {
        (-(1i128 << (bits - 1)), (1i128 << (bits - 1)) - 1)
    } else {
        (0, (1i128 << bits) - 1)
    };
    if let Some((lo, hi)) = range {
        low = low.max(lo.ceil() as i128);
        high = high.min(hi.floor() as i128);
    }
    (low, high)
}

/// A closed tuple: an array with these element schemas and no others (`prefixItems` with
/// `items: false`, JSON Schema 2020-12 release notes, "Changes to items and additionalItems").
fn tuple_schema(shapes: &[Shape]) -> Object {
    Object::default()
        .with("type", quoted("array"))
        .with(
            "prefixItems",
            array(shapes.iter().map(|s| shape_schema(s, None).text())),
        )
        .with("items", "false".into())
        .with("minItems", shapes.len().to_string())
        .with("maxItems", shapes.len().to_string())
}

/// A shape's JSON Schema, with a range hint carried down to the numbers it holds, since `minimum`
/// and `maximum` only constrain numbers (JSON Schema Validation 2020-12, section 6.2).
fn shape_schema(shape: &Shape, range: Option<(f64, f64)>) -> Object {
    match shape {
        Shape::Bool => Object::default().with("type", quoted("boolean")),
        Shape::Int { bits } | Shape::UInt { bits } => {
            let signed = matches!(shape, Shape::Int { .. });
            let (low, high) = integer_bounds(signed, *bits, range);
            let object = if *bits > 53 {
                // Beyond 2^53 the JSON writer uses a decimal string.
                Object::default().with(
                    "anyOf",
                    array([
                        Object::default().with("type", quoted("integer")).text(),
                        Object::default()
                            .with("type", quoted("string"))
                            .with("pattern", quoted("^-?[0-9]+$"))
                            .text(),
                    ]),
                )
            } else {
                Object::default().with("type", quoted("integer"))
            };
            object
                .with("minimum", low.to_string())
                .with("maximum", high.to_string())
        }
        Shape::Float { .. } => {
            let object = Object::default().with(
                "anyOf",
                array([
                    Object::default().with("type", quoted("number")).text(),
                    Object::default()
                        .with("enum", array(["NaN", "inf", "-inf"].map(quoted)))
                        .text(),
                ]),
            );
            match range {
                Some((lo, hi)) => object.with("minimum", bound(lo)).with("maximum", bound(hi)),
                None => object,
            }
        }
        Shape::String => Object::default().with("type", quoted("string")),
        Shape::Entity => Object::default()
            .with("type", quoted("string"))
            .with("pattern", quoted("^[0-9]+v[0-9]+$"))
            .with("x-entity", "true".into()),
        Shape::Option(inner) => Object::default().with(
            "anyOf",
            array([
                shape_schema(inner, range).text(),
                Object::default().with("type", quoted("null")).text(),
            ]),
        ),
        Shape::List(inner) => Object::default()
            .with("type", quoted("array"))
            .with("items", shape_schema(inner, range).text()),
        Shape::Array(inner, len) => Object::default()
            .with("type", quoted("array"))
            .with("items", shape_schema(inner, range).text())
            .with("minItems", len.to_string())
            .with("maxItems", len.to_string()),
        Shape::Tuple(shapes) => tuple_schema(shapes),
        Shape::Map(key, inner) => {
            if **key == Shape::String {
                Object::default()
                    .with("type", quoted("object"))
                    .with("additionalProperties", shape_schema(inner, None).text())
            } else {
                Object::default().with("type", quoted("array")).with(
                    "items",
                    tuple_schema(&[(**key).clone(), (**inner).clone()]).text(),
                )
            }
        }
        Shape::Struct { fields, .. } => {
            if fields.is_empty() {
                Object::default().with("type", quoted("null"))
            } else if tuple_fields(fields.iter().map(|f| f.name)) {
                if let [only] = fields.as_slice() {
                    field_schema(only)
                } else {
                    let shapes: Vec<Shape> = fields.iter().map(|f| f.shape.clone()).collect();
                    tuple_schema(&shapes)
                }
            } else {
                object_schema(fields)
            }
        }
        Shape::Enum { variants, .. } => {
            let forms = variants.iter().map(|v| {
                let start = if v.docs.is_empty() {
                    Object::default()
                } else {
                    Object::default().with("description", quoted(v.docs))
                };
                let payload = match &v.fields {
                    VariantFields::Unit => return start.with("const", quoted(v.name)).text(),
                    VariantFields::Tuple(shapes) => match shapes.as_slice() {
                        [only] => shape_schema(only, None),
                        _ => tuple_schema(shapes),
                    },
                    VariantFields::Struct(fields) => object_schema(fields),
                };
                start
                    .with("type", quoted("object"))
                    .with("properties", Object(vec![(v.name, payload.text())]).text())
                    .with("required", array([quoted(v.name)]))
                    .with("additionalProperties", "false".into())
                    .text()
            });
            Object::default().with("oneOf", array(forms))
        }
    }
}

/// A struct's or struct variant's fields as an object schema: every field required, no others.
fn object_schema(fields: &[crate::reflect::Field]) -> Object {
    let properties = Object(
        fields
            .iter()
            .map(|f| (f.name, field_schema(f).text()))
            .collect(),
    );
    Object::default()
        .with("type", quoted("object"))
        .with("properties", properties.text())
        .with("required", array(fields.iter().map(|f| quoted(f.name))))
        .with("additionalProperties", "false".into())
}

/// A field's schema: its docs, its shape with its range, then its other hints.
fn field_schema(field: &crate::reflect::Field) -> Object {
    let hints = field.hints;
    let mut object = Object::default();
    if !field.docs.is_empty() {
        object = object.with("description", quoted(field.docs));
    }
    object.0.extend(shape_schema(&field.shape, hints.range).0);
    if let Some(unit) = hints.unit {
        object = object.with("x-unit", quoted(unit));
    }
    if let Some(step) = hints.step {
        object = object.with("x-step", bound(step));
    }
    if hints.slider {
        object = object.with("x-slider", "true".into());
    }
    if let Some(space) = hints.color {
        let name = match space {
            crate::reflect::ColorSpace::Srgb => "srgb",
            crate::reflect::ColorSpace::Linear => "linear",
        };
        object = object.with("x-color", quoted(name));
    }
    if let Some(unit) = hints.angle {
        let name = match unit {
            crate::reflect::AngleUnit::Degrees => "degrees",
            crate::reflect::AngleUnit::Radians => "radians",
        };
        object = object.with("x-angle", quoted(name));
    }
    if hints.hidden {
        object = object.with("x-hidden", "true".into());
    }
    if hints.read_only {
        object = object
            .with("readOnly", "true".into())
            .with("x-readOnly", "true".into());
    }
    if hints.multiline {
        object = object.with("x-multiline", "true".into());
    }
    object
}

/// A type's JSON Schema, draft 2020-12: its title, docs, path and version, then its shape. Docs become
/// `description`; a range becomes `minimum` and `maximum` on the numbers it bounds; integer widths
/// bound too; the other hints are `x-` keywords, which validators treat as annotations (JSON Schema
/// Core 2020-12, section 6.5), with the standard `readOnly` beside `x-readOnly`.
pub fn schema(schema: &crate::reflect::Schema) -> String {
    let mut object = Object::default()
        .with("$schema", quoted(DRAFT))
        .with("title", quoted(schema.name));
    if !schema.docs.is_empty() {
        object = object.with("description", quoted(schema.docs));
    }
    object = object
        .with("x-path", quoted(schema.path))
        .with("x-version", schema.version.to_string());
    object.0.extend(shape_schema(&schema.shape, None).0);
    object.text()
}

/// A reflected type's JSON Schema.
pub fn schema_of<T: Reflect>() -> String {
    schema(&T::schema())
}

impl World {
    /// A reflected component's JSON Schema, by name; none for an unknown or opaque one.
    pub fn json_schema(&self, name: &str) -> Option<String> {
        self.schema(name).map(|s| schema(&s))
    }
}
