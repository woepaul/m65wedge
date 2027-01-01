// SPDX-FileCopyrightText: 2026-2027 Paul David Wögerer
// SPDX-License-Identifier: GPL-3.0-only
//! JSON in memory. Clones are cheap, and an object keeps the order of its keys. serde_json reads it.
use serde::de::{DeserializeSeed, Deserializer, Error, MapAccess, SeqAccess, Visitor};
use std::cell::RefCell;
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::fmt;
use std::rc::Rc;

pub type Object = Vec<(Rc<str>, Value)>;

#[derive(Clone)]
pub enum Value {
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    Text(Rc<str>),
    Array(Rc<Vec<Value>>),
    Object(Rc<Object>),
}
use Value::*;

impl Value {
    pub fn text(s: &str) -> Value {
        Text(s.into())
    }
    pub fn array(v: Vec<Value>) -> Value {
        Array(Rc::new(v))
    }
    pub fn object(o: Object) -> Value {
        Object(Rc::new(o))
    }
    /// A result of a computation: 3, not 3.0
    pub fn number(f: f64) -> Value {
        if f == f.trunc() && f.abs() < 1e17 { Int(f as i64) } else { Float(f) }
    }
    pub fn as_float(&self) -> Option<f64> {
        match *self {
            Int(i) => Some(i as f64),
            Float(f) => Some(f),
            _ => None,
        }
    }
    pub fn is_true(&self) -> bool {
        !matches!(self, Null | Bool(false))
    }
    pub fn kind(&self) -> &'static str {
        match self {
            Null => "null",
            Bool(_) => "boolean",
            Int(_) | Float(_) => "number",
            Text(_) => "string",
            Array(_) => "array",
            Object(_) => "object",
        }
    }
    fn rank(&self) -> u8 {
        match self {
            Null => 0,
            Bool(false) => 1,
            Bool(true) => 2,
            Int(_) | Float(_) => 3,
            Text(_) => 4,
            Array(_) => 5,
            Object(_) => 6,
        }
    }
}

pub fn get<'a>(object: &'a Object, key: &str) -> Option<&'a Value> {
    object.iter().find(|(k, _)| **k == *key).map(|(_, v)| v)
}

pub fn set(object: &mut Object, key: Rc<str>, value: Value) {
    match object.iter_mut().find(|(k, _)| *k == key) {
        Some((_, old)) => *old = value,
        None => object.push((key, value)),
    }
}

/// The keys in jq's order: sorted
pub fn sorted(object: &Object) -> Vec<&(Rc<str>, Value)> {
    let mut all: Vec<_> = object.iter().collect();
    all.sort_unstable_by(|a, b| a.0.cmp(&b.0));
    all
}

/// jq's order of all values
impl Ord for Value {
    fn cmp(&self, other: &Value) -> Ordering {
        match (self, other) {
            (Int(a), Int(b)) => a.cmp(b),
            (Int(_) | Float(_), Int(_) | Float(_)) => self.as_float().partial_cmp(&other.as_float()).unwrap_or(Ordering::Less),
            (Text(a), Text(b)) => a.cmp(b),
            (Array(a), Array(b)) => a.cmp(b),
            (Object(a), Object(b)) => {
                let (a, b) = (sorted(a), sorted(b));
                a.iter().map(|x| &x.0).cmp(b.iter().map(|x| &x.0)).then_with(|| a.iter().map(|x| &x.1).cmp(b.iter().map(|x| &x.1)))
            }
            _ => self.rank().cmp(&other.rank()),
        }
    }
}
impl PartialOrd for Value {
    fn partial_cmp(&self, other: &Value) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl PartialEq for Value {
    fn eq(&self, other: &Value) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}
impl Eq for Value {}

/// What a part of the output is, for its color
#[derive(Clone, Copy, PartialEq)]
pub enum Part {
    Sign,
    Key,
    Text,
    Number,
    Word,
}

pub trait Output: fmt::Write {
    fn part(&mut self, _: Part) {}
}
impl Output for String {}

fn write_text(s: &str, out: &mut dyn Output) -> fmt::Result {
    out.write_str("\"")?;
    let mut shown = 0;
    for (i, b) in s.bytes().enumerate() {
        let short = match b {
            b'"' | b'\\' => b as char,
            b'\n' => 'n',
            b'\r' => 'r',
            b'\t' => 't',
            8 => 'b',
            12 => 'f',
            0..32 | 127 => 'u',
            _ => continue,
        };
        out.write_str(&s[shown..i])?;
        shown = i + 1;
        if short == 'u' { write!(out, "\\u{b:04x}")? } else { write!(out, "\\{short}")? }
    }
    out.write_str(&s[shown..])?;
    out.write_str("\"")
}

fn new_line(level: Option<usize>, out: &mut dyn Output) -> fmt::Result {
    match level {
        Some(level) => write!(out, "\n{:1$}", "", 2 * level),
        None => Ok(()),
    }
}

impl Value {
    /// With LEVEL on several lines, indented; None: in one line
    pub fn write(&self, level: Option<usize>, out: &mut dyn Output) -> fmt::Result {
        let inner = level.map(|l| l + 1);
        match self {
            Null | Bool(_) => {
                out.part(Part::Word);
                out.write_str(match self {
                    Null => "null",
                    Bool(true) => "true",
                    _ => "false",
                })
            }
            Int(i) => {
                out.part(Part::Number);
                match i32::try_from(*i) {
                    Ok(i) => write!(out, "{i}"),
                    Err(_) => write!(out, "{i}"),
                }
            }
            Float(f) => {
                out.part(Part::Number);
                if f.is_nan() {
                    out.write_str("null")
                } else if f.is_infinite() {
                    out.write_str(if *f > 0.0 { "1.7976931348623157e+308" } else { "-1.7976931348623157e+308" })
                } else if (1e-5..1e17).contains(&f.abs()) || *f == 0.0 {
                    write!(out, "{f:?}")
                } else {
                    let s = format!("{f:e}");
                    let (digits, e) = s.split_once('e').unwrap_or((&s, "0"));
                    let (sign, e) = e.strip_prefix('-').map_or(('+', e), |e| ('-', e));
                    write!(out, "{digits}e{sign}{e:0>2}")
                }
            }
            Text(s) => {
                out.part(Part::Text);
                write_text(s, out)
            }
            Array(a) => {
                out.part(Part::Sign);
                out.write_str("[")?;
                for (i, v) in a.iter().enumerate() {
                    if i > 0 {
                        out.part(Part::Sign);
                        out.write_str(",")?;
                    }
                    new_line(inner, out)?;
                    v.write(inner, out)?;
                }
                if !a.is_empty() {
                    new_line(level, out)?;
                }
                out.part(Part::Sign);
                out.write_str("]")
            }
            Object(o) => {
                out.part(Part::Sign);
                out.write_str("{")?;
                for (i, (k, v)) in o.iter().enumerate() {
                    if i > 0 {
                        out.part(Part::Sign);
                        out.write_str(",")?;
                    }
                    new_line(inner, out)?;
                    out.part(Part::Key);
                    write_text(k, out)?;
                    out.part(Part::Sign);
                    out.write_str(if level.is_some() { ": " } else { ":" })?;
                    v.write(inner, out)?;
                }
                if !o.is_empty() {
                    new_line(level, out)?;
                }
                out.part(Part::Sign);
                out.write_str("}")
            }
        }
    }
    pub fn to_json(&self) -> String {
        let mut s = String::new();
        let _ = self.write(None, &mut s);
        s
    }
}

/// Reads a value. The same keys come again and again in a file: each one is stored only once.
#[derive(Clone, Copy)]
struct Reader<'a>(&'a RefCell<HashSet<Rc<str>>>);

struct Key<'a>(Reader<'a>);

impl<'de> DeserializeSeed<'de> for Key<'_> {
    type Value = Rc<str>;
    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<Rc<str>, D::Error> {
        d.deserialize_str(self)
    }
}
impl Visitor<'_> for Key<'_> {
    type Value = Rc<str>;
    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("a key")
    }
    fn visit_str<E: Error>(self, s: &str) -> Result<Rc<str>, E> {
        let mut keys = self.0.0.borrow_mut();
        if let Some(key) = keys.get(s) {
            return Ok(key.clone());
        }
        let key: Rc<str> = s.into();
        keys.insert(key.clone());
        Ok(key)
    }
}

impl<'de> DeserializeSeed<'de> for Reader<'_> {
    type Value = Value;
    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<Value, D::Error> {
        d.deserialize_any(self)
    }
}
impl<'de> Visitor<'de> for Reader<'_> {
    type Value = Value;
    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("JSON")
    }
    fn visit_unit<E>(self) -> Result<Value, E> {
        Ok(Null)
    }
    fn visit_bool<E>(self, b: bool) -> Result<Value, E> {
        Ok(Bool(b))
    }
    fn visit_i64<E>(self, i: i64) -> Result<Value, E> {
        Ok(Int(i))
    }
    fn visit_u64<E>(self, u: u64) -> Result<Value, E> {
        Ok(i64::try_from(u).map_or(Float(u as f64), Int))
    }
    fn visit_f64<E>(self, f: f64) -> Result<Value, E> {
        Ok(Float(f))
    }
    fn visit_str<E>(self, s: &str) -> Result<Value, E> {
        Ok(Value::text(s))
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut a: A) -> Result<Value, A::Error> {
        let mut all = Vec::new();
        while let Some(v) = a.next_element_seed(self)? {
            all.push(v);
        }
        Ok(Value::array(all))
    }
    fn visit_map<A: MapAccess<'de>>(self, mut a: A) -> Result<Value, A::Error> {
        let mut all = Object::new();
        let mut places = HashMap::new(); // only of large objects: a key that comes twice replaces the first one
        while let Some(key) = a.next_key_seed(Key(self))? {
            let value = a.next_value_seed(self)?;
            if all.len() < 16 {
                set(&mut all, key, value);
                continue;
            }
            if places.is_empty() {
                places.extend(all.iter().enumerate().map(|(i, (k, _))| (k.clone(), i)));
            }
            match places.get(&key) {
                Some(&i) => all[i].1 = value,
                None => {
                    places.insert(key.clone(), all.len());
                    all.push((key, value));
                }
            }
        }
        Ok(Value::object(all))
    }
}

/// All values of a file: mostly one, but there can be more behind each other
pub fn read(json: &[u8]) -> Result<Vec<Value>, serde_json::Error> {
    let keys = RefCell::new(HashSet::new());
    let mut d = serde_json::Deserializer::from_slice(json);
    let mut all = Vec::new();
    while d.end().is_err() {
        all.push(Reader(&keys).deserialize(&mut d)?);
    }
    Ok(all)
}
