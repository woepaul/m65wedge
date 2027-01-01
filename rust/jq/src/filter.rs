// SPDX-FileCopyrightText: 2026-2027 Paul David Wögerer
// SPDX-License-Identifier: GPL-3.0-only
//! jq's language, the most used parts of it. A filter gets a value and gives any number of them: each one goes to a function.
use crate::value::Value::{self, *};
use crate::value::{self, get, set, sorted};
use std::cmp::Ordering;
use std::fmt::Write;
use std::rc::Rc;

pub enum Filter {
    Same,
    Everything,
    Literal(Value),
    /// "text \(filter) text"
    Format(Vec<Filter>),
    Field(Box<Filter>, Box<Filter>),
    Slice(Box<Filter>, Option<Box<Filter>>, Option<Box<Filter>>),
    Each(Box<Filter>),
    Try(Box<Filter>),
    Pipe(Box<Filter>, Box<Filter>),
    Both(Box<Filter>, Box<Filter>),
    Or(Box<Filter>, Box<Filter>),
    And(Box<Filter>, Box<Filter>),
    Else(Box<Filter>, Box<Filter>),
    Negative(Box<Filter>),
    Math(char, Box<Filter>, Box<Filter>),
    Compare(Sign, Box<Filter>, Box<Filter>),
    If(Box<Filter>, Box<Filter>, Option<Box<Filter>>),
    List(Option<Box<Filter>>),
    Make(Vec<(Filter, Filter)>),
    Call(Function, Vec<Filter>),
}
use Filter::*;

#[derive(Clone, Copy, PartialEq)]
pub enum Sign {
    Equal,
    Different,
    Less,
    LessOrEqual,
    Greater,
    GreaterOrEqual,
}

macro_rules! functions {
    ($($name:ident $arguments:literal,)*) => {
        #[allow(non_camel_case_types)]
        #[derive(Clone, Copy, PartialEq)]
        pub enum Function { $($name),* }
        /// Names, as "name", and the number of arguments; some names come with several numbers, as name_1.
        const FUNCTIONS: &[(&str, usize, Function)] = &[$((stringify!($name), $arguments, Function::$name)),*];
    };
}
functions! {
    abs 0, add 0, add_1 1, all 0, all_1 1, any 0, any_1 1, arrays 0, ascii_downcase 0, ascii_upcase 0, booleans 0, contains 1, empty 0, endswith 1, error 0, error_1 1, first 0,
    first_1 1, flatten 0, floor 0, from_entries 0, fromjson 0, group_by 1, has 1, join 1, keys 0, keys_unsorted 0, last 0, last_1 1, length 0, limit 2, ltrimstr 1, map 1, map_values 1,
    max 0, max_by 1, min 0, min_by 1, not 0, nulls 0, numbers 0, objects 0, range 1, range_2 2, recurse 0, reverse 0, round 0, rtrimstr 1, scalars 0, select 1, sort 0, sort_by 1,
    split 1, sqrt 0, startswith 1, strings 0, to_entries 0, tojson 0, tonumber 0, tostring 0, r#type 0, unique 0, unique_by 1, values 0, with_entries 1,
}

/// `type` is a word of Rust, too: r#type there
fn plain(name: &'static str) -> &'static str {
    name.strip_prefix("r#").unwrap_or(name)
}

/// All names, for the help
pub fn names() -> impl Iterator<Item = &'static str> {
    FUNCTIONS.iter().map(|f| plain(f.0)).filter(|n| !n.ends_with(|c: char| c.is_ascii_digit()))
}

// --- From text

/// What is wrong, and where: the number of characters before it
pub struct Mistake {
    pub at: usize,
    pub text: String,
}

struct Parser<'a> {
    text: &'a str,
    at: usize,
}

type Parsed = Result<Filter, Mistake>;

fn boxed(f: Filter) -> Box<Filter> {
    Box::new(f)
}

pub fn parse(text: &str) -> Parsed {
    let mut p = Parser { text, at: 0 };
    p.space();
    if p.rest().is_empty() {
        return Ok(Same);
    }
    let f = p.pipe()?;
    if p.rest().is_empty() { Ok(f) } else { p.wrong("this doesn't belong here") }
}

impl<'a> Parser<'a> {
    fn rest(&self) -> &'a str {
        &self.text[self.at..]
    }
    fn space(&mut self) {
        self.at = self.text.len() - self.rest().trim_start().len();
    }
    fn wrong<T>(&self, text: &str) -> Result<T, Mistake> {
        Err(Mistake { at: self.text[..self.at].chars().count(), text: text.into() })
    }
    /// Takes these signs if they come next
    fn sign(&mut self, s: &str) -> bool {
        let is = self.rest().starts_with(s);
        if is {
            self.at += s.len();
            self.space();
        }
        is
    }
    fn need(&mut self, s: &str) -> Result<(), Mistake> {
        if self.sign(s) { Ok(()) } else { self.wrong(&format!("{s} is missing")) }
    }
    fn peek_name(&self) -> &'a str {
        let r = self.rest();
        let end = r.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).unwrap_or(r.len());
        if r.starts_with(|c: char| c.is_ascii_digit()) { "" } else { &r[..end] }
    }
    fn word(&mut self, w: &str) -> bool {
        self.peek_name() == w && self.sign(w)
    }
    fn need_word(&mut self, w: &str) -> Result<(), Mistake> {
        if self.word(w) { Ok(()) } else { self.wrong(&format!("{w} is missing")) }
    }

    fn pipe(&mut self) -> Parsed {
        let f = self.comma()?;
        Ok(if self.sign("|") { Pipe(boxed(f), boxed(self.pipe()?)) } else { f })
    }
    fn comma(&mut self) -> Parsed {
        let mut f = self.otherwise()?;
        while self.sign(",") {
            f = Both(boxed(f), boxed(self.otherwise()?));
        }
        Ok(f)
    }
    fn otherwise(&mut self) -> Parsed {
        let f = self.or()?;
        Ok(if self.sign("//") { Else(boxed(f), boxed(self.otherwise()?)) } else { f })
    }
    fn or(&mut self) -> Parsed {
        let mut f = self.and()?;
        while self.word("or") {
            f = Or(boxed(f), boxed(self.and()?));
        }
        Ok(f)
    }
    fn and(&mut self) -> Parsed {
        let mut f = self.compare()?;
        while self.word("and") {
            f = And(boxed(f), boxed(self.compare()?));
        }
        Ok(f)
    }
    fn compare(&mut self) -> Parsed {
        use Sign::*;
        let f = self.sum()?;
        for (s, sign) in [("==", Equal), ("!=", Different), ("<=", LessOrEqual), (">=", GreaterOrEqual), ("<", Less), (">", Greater)] {
            if self.sign(s) {
                return Ok(Compare(sign, boxed(f), boxed(self.sum()?)));
            }
        }
        Ok(f)
    }
    fn sum(&mut self) -> Parsed {
        let mut f = self.product()?;
        loop {
            let sign = if self.sign("+") { '+' } else if self.sign("-") { '-' } else { return Ok(f) };
            f = Math(sign, boxed(f), boxed(self.product()?));
        }
    }
    fn product(&mut self) -> Parsed {
        let mut f = self.negative()?;
        loop {
            let sign = match self.rest().as_bytes() {
                [b'/', b'/', ..] => return Ok(f),
                [c @ (b'*' | b'/' | b'%'), ..] => *c as char,
                _ => return Ok(f),
            };
            self.at += 1;
            self.space();
            f = Math(sign, boxed(f), boxed(self.negative()?));
        }
    }
    fn negative(&mut self) -> Parsed {
        if self.sign("-") { Ok(Negative(boxed(self.postfix()?))) } else { self.postfix() }
    }

    fn postfix(&mut self) -> Parsed {
        let mut f = self.term()?;
        loop {
            if self.sign("?") {
                f = Try(boxed(f));
            } else if self.rest().starts_with('[') {
                f = self.brackets(f)?;
            } else if self.rest().starts_with('.') && !self.rest().starts_with("..") {
                self.at += 1;
                f = self.field(f)?;
            } else {
                return Ok(f);
            }
        }
    }
    /// Behind a dot: name, "name" or [...]
    fn field(&mut self, of: Filter) -> Parsed {
        if self.rest().starts_with('[') {
            return self.brackets(of);
        }
        if self.rest().starts_with('"') {
            return Ok(Field(boxed(of), boxed(self.string()?)));
        }
        let name = self.peek_name();
        if name.is_empty() {
            return self.wrong("a name is missing");
        }
        self.sign(name);
        Ok(Field(boxed(of), boxed(Literal(Value::text(name)))))
    }
    fn brackets(&mut self, of: Filter) -> Parsed {
        self.need("[")?;
        if self.sign("]") {
            return Ok(Each(boxed(of)));
        }
        let from = if self.rest().starts_with(':') { None } else { Some(boxed(self.pipe()?)) };
        if self.sign(":") {
            let to = if self.rest().starts_with(']') { None } else { Some(boxed(self.pipe()?)) };
            self.need("]")?;
            return Ok(Slice(boxed(of), from, to));
        }
        self.need("]")?;
        match from {
            Some(from) => Ok(Field(boxed(of), from)),
            None => self.wrong("a number is missing"),
        }
    }

    fn term(&mut self) -> Parsed {
        let rest = self.rest();
        match rest.as_bytes().first() {
            None => self.wrong("there must be more"),
            Some(b'.') if self.sign("..") => Ok(Everything),
            Some(b'.') if rest.as_bytes().get(1).is_some_and(u8::is_ascii_digit) => self.number(),
            Some(b'.') => {
                self.at += 1;
                match self.rest().as_bytes().first() {
                    Some(c) if c.is_ascii_alphabetic() || matches!(c, b'_' | b'"' | b'[') => self.field(Same),
                    _ => {
                        self.space();
                        Ok(Same)
                    }
                }
            }
            Some(b'0'..=b'9') => self.number(),
            Some(b'"') => self.string(),
            Some(b'(') => {
                self.sign("(");
                let f = self.pipe()?;
                self.need(")")?;
                Ok(f)
            }
            Some(b'[') => {
                self.sign("[");
                if self.sign("]") {
                    return Ok(List(None));
                }
                let f = self.pipe()?;
                self.need("]")?;
                Ok(List(Some(boxed(f))))
            }
            Some(b'{') => self.object(),
            _ => self.name(),
        }
    }
    fn number(&mut self) -> Parsed {
        let r = self.rest();
        let mut last = ' ';
        let end = r.find(|c: char| {
            let inside = c.is_ascii_digit() || matches!(c, '.' | 'e' | 'E') || matches!((last, c), ('e' | 'E', '+' | '-'));
            last = c;
            !inside
        });
        let text = &r[..end.unwrap_or(r.len())];
        let value = text.parse::<i64>().map(Int).or_else(|_| text.parse::<f64>().map(Float));
        let Ok(value) = value else { return self.wrong("not a number") };
        self.sign(text);
        Ok(Literal(value))
    }
    fn string(&mut self) -> Parsed {
        self.at += 1;
        let mut parts = Vec::new();
        let mut text = String::new();
        loop {
            let Some(c) = self.rest().chars().next() else { return self.wrong("\" is missing") };
            self.at += c.len_utf8();
            match c {
                '"' => break,
                '\\' => {
                    let Some(c) = self.rest().chars().next() else { return self.wrong("\" is missing") };
                    self.at += c.len_utf8();
                    match c {
                        'n' => text.push('\n'),
                        't' => text.push('\t'),
                        'r' => text.push('\r'),
                        'b' => text.push('\u{8}'),
                        'f' => text.push('\u{c}'),
                        '"' | '\\' | '/' => text.push(c),
                        'u' => {
                            let c = self.rest().get(..4).and_then(|h| u32::from_str_radix(h, 16).ok()).and_then(char::from_u32);
                            let Some(c) = c else { return self.wrong("4 digits are missing") };
                            text.push(c);
                            self.at += 4;
                        }
                        '(' => {
                            self.space();
                            parts.push(Literal(Value::text(&text)));
                            text.clear();
                            parts.push(self.pipe()?);
                            if !self.rest().starts_with(')') {
                                return self.wrong(") is missing");
                            }
                            self.at += 1;
                        }
                        _ => return self.wrong("not known after \\"),
                    }
                }
                c => text.push(c),
            }
        }
        self.space();
        let end = Literal(Value::text(&text));
        if parts.is_empty() {
            return Ok(end);
        }
        parts.push(end);
        Ok(Format(parts))
    }
    /// {name, "name": filter, (filter): filter}
    fn object(&mut self) -> Parsed {
        self.sign("{");
        let mut all = Vec::new();
        if self.sign("}") {
            return Ok(Make(all));
        }
        loop {
            let name = self.peek_name();
            let key = if !name.is_empty() {
                self.sign(name);
                Literal(Value::text(name))
            } else if self.rest().starts_with('"') {
                self.string()?
            } else if self.sign("(") {
                let key = self.pipe()?;
                self.need(")")?;
                if !self.rest().starts_with(':') {
                    return self.wrong(": is missing");
                }
                key
            } else {
                return self.wrong("a key is missing");
            };
            let value = if self.sign(":") {
                let mut value = self.otherwise()?;
                while self.sign("|") {
                    value = Pipe(boxed(value), boxed(self.otherwise()?));
                }
                value
            } else {
                match &key {
                    Literal(k) => Field(boxed(Same), boxed(Literal(k.clone()))),
                    _ => return self.wrong(": is missing"),
                }
            };
            all.push((key, value));
            if self.sign("}") {
                return Ok(Make(all));
            }
            if !self.sign(",") {
                return self.wrong(", or } is missing");
            }
        }
    }
    fn name(&mut self) -> Parsed {
        let start = self.at;
        let name = self.peek_name();
        if name.is_empty() {
            return self.wrong("this isn't known");
        }
        self.sign(name);
        match name {
            "null" => return Ok(Literal(Null)),
            "true" => return Ok(Literal(Bool(true))),
            "false" => return Ok(Literal(Bool(false))),
            "if" => return self.condition(),
            "try" => return Ok(Try(boxed(self.postfix()?))),
            _ => {}
        }
        let mut arguments = Vec::new();
        if self.sign("(") {
            loop {
                arguments.push(self.pipe()?);
                if self.sign(")") {
                    break;
                }
                self.need(";")?;
            }
        }
        let n = arguments.len();
        let is = |known: &'static str| plain(known).strip_prefix(name).is_some_and(|end| end.is_empty() || matches!(end.as_bytes(), [b'_', b'0'..=b'9']));
        match FUNCTIONS.iter().find(|f| f.1 == n && is(f.0)) {
            Some(f) => Ok(Call(f.2, arguments)),
            None => {
                self.at = start;
                match FUNCTIONS.iter().find(|f| is(f.0)) {
                    Some(f) if f.1 == 0 => self.wrong(&format!("{name} has no argument")),
                    Some(f) => self.wrong(&format!("{name} needs {} argument{}", f.1, if f.1 == 1 { "" } else { "s" })),
                    None => self.wrong(&format!("{name} isn't known")),
                }
            }
        }
    }
    /// Behind "if" or "elif"
    fn condition(&mut self) -> Parsed {
        let test = boxed(self.pipe()?);
        self.need_word("then")?;
        let then = boxed(self.pipe()?);
        if self.word("elif") {
            return Ok(If(test, then, Some(boxed(self.condition()?))));
        }
        let other = if self.word("else") { Some(boxed(self.pipe()?)) } else { None };
        self.need_word("end")?;
        Ok(If(test, then, other))
    }
}

// --- Running it

pub enum Stop {
    Error(String),
    /// RUN/STOP
    User,
    /// Whoever gets the values has enough of them.
    Enough,
}

type Done = Result<(), Stop>;
type Out<'a> = &'a mut dyn FnMut(Value) -> Done;

fn error<T>(text: String) -> Result<T, Stop> {
    Err(Stop::Error(text))
}

fn check_stop() -> Done {
    if crate::stopped() { Err(Stop::User) } else { Ok(()) }
}

/// For messages: not all of a long value
fn short(v: &Value) -> String {
    let mut s = v.to_json();
    if let Some((end, _)) = s.char_indices().nth(24) {
        s.truncate(end);
        s.push_str("...");
    }
    format!("{} ({s})", v.kind())
}

/// The first value; null if there is none
fn one(f: &Filter, input: &Value) -> Result<Option<Value>, Stop> {
    let mut got = None;
    match run(f, input, &mut |v| {
        got = Some(v);
        Err(Stop::Enough)
    }) {
        Err(e) if got.is_none() => Err(e),
        _ => Ok(got),
    }
}

fn collect(f: &Filter, input: &Value) -> Result<Vec<Value>, Stop> {
    let mut all = Vec::new();
    run(f, input, &mut |v| {
        all.push(v);
        Ok(())
    })?;
    Ok(all)
}

pub fn run(f: &Filter, input: &Value, out: Out) -> Done {
    match f {
        Same => out(input.clone()),
        Everything => everything(input, out),
        Literal(v) => out(v.clone()),
        Format(parts) => format_parts(parts, input, String::new(), out),
        Field(of, key) => run(of, input, &mut |v| run(key, input, &mut |k| out(field(&v, &k)?))),
        Slice(of, from, to) => run(of, input, &mut |v| {
            let number = |f: &Option<Box<Filter>>| match f {
                Some(f) => one(f, input).map(|v| v.unwrap_or(Null)),
                None => Ok(Null),
            };
            out(slice(&v, &number(from)?, &number(to)?)?)
        }),
        Each(of) => run(of, input, &mut |v| each(&v, out)),
        Try(f) => {
            // An error of those who get the values isn't ours.
            let mut theirs = false;
            let done = run(f, input, &mut |v| out(v).inspect_err(|_| theirs = true));
            if theirs || matches!(done, Err(Stop::Enough | Stop::User)) { done } else { Ok(()) }
        }
        Pipe(a, b) => run(a, input, &mut |v| run(b, &v, out)),
        Both(a, b) => {
            run(a, input, out)?;
            run(b, input, out)
        }
        And(a, b) => run(a, input, &mut |v| if v.is_true() { run(b, input, &mut |w| out(Bool(w.is_true()))) } else { out(Bool(false)) }),
        Or(a, b) => run(a, input, &mut |v| if v.is_true() { out(Bool(true)) } else { run(b, input, &mut |w| out(Bool(w.is_true()))) }),
        Else(a, b) => {
            let (mut any, mut theirs) = (false, false);
            let done = run(a, input, &mut |v| {
                if !v.is_true() {
                    return Ok(());
                }
                any = true;
                out(v).inspect_err(|_| theirs = true)
            });
            if theirs || matches!(done, Err(Stop::User)) { done } else if any { Ok(()) } else { run(b, input, out) }
        }
        Negative(f) => run(f, input, &mut |v| match v {
            Int(i) => out(i.checked_neg().map_or(Float(-(i as f64)), Int)),
            Float(x) => out(Float(-x)),
            _ => error(format!("{} cannot be negated", short(&v))),
        }),
        Math(sign, a, b) => run(b, input, &mut |y| run(a, input, &mut |x| out(math(*sign, x, &y)?))),
        Compare(sign, a, b) => run(b, input, &mut |y| {
            run(a, input, &mut |x| {
                let order = x.cmp(&y);
                out(Bool(match sign {
                    Sign::Equal => order == Ordering::Equal,
                    Sign::Different => order != Ordering::Equal,
                    Sign::Less => order == Ordering::Less,
                    Sign::LessOrEqual => order != Ordering::Greater,
                    Sign::Greater => order == Ordering::Greater,
                    Sign::GreaterOrEqual => order != Ordering::Less,
                }))
            })
        }),
        If(test, then, other) => run(test, input, &mut |t| match other {
            _ if t.is_true() => run(then, input, out),
            Some(other) => run(other, input, out),
            None => out(input.clone()),
        }),
        List(None) => out(Value::array(Vec::new())),
        List(Some(f)) => out(Value::array(collect(f, input)?)),
        Make(all) => make(all, input, &mut Vec::new(), out),
        Call(function, arguments) => call(*function, arguments, input, out),
    }
}

fn everything(v: &Value, out: Out) -> Done {
    out(v.clone())?;
    match v {
        Array(a) => a.iter().try_for_each(|v| everything(v, out)),
        Object(o) => o.iter().try_for_each(|(_, v)| everything(v, out)),
        _ => Ok(()),
    }
}

fn each(v: &Value, out: Out) -> Done {
    match v {
        Array(a) => a.iter().enumerate().try_for_each(|(i, v)| {
            if i % 64 == 63 {
                check_stop()?;
            }
            out(v.clone())
        }),
        Object(o) => o.iter().try_for_each(|(_, v)| out(v.clone())),
        Null => error("Cannot iterate over null".into()),
        _ => error(format!("Cannot iterate over {}", short(v))),
    }
}

fn format_parts(parts: &[Filter], input: &Value, before: String, out: Out) -> Done {
    match parts {
        [] => out(Value::text(&before)),
        [part, rest @ ..] => run(part, input, &mut |v| format_parts(rest, input, before.clone() + &to_text(&v), out)),
    }
}

fn make(all: &[(Filter, Filter)], input: &Value, made: &mut value::Object, out: Out) -> Done {
    let [(key, value), rest @ ..] = all else { return out(Value::object(made.clone())) };
    run(key, input, &mut |k| {
        let Text(k) = k else { return error(format!("Object keys must be strings, not {}", short(&k))) };
        run(value, input, &mut |v| {
            let mut made = made.clone();
            set(&mut made, k.clone(), v);
            make(rest, input, &mut made, out)
        })
    })
}

/// A place in an array of LENGTH, where negative numbers count from its end
fn place(n: f64, length: usize) -> f64 {
    let n = n.floor();
    if n < 0.0 { n + length as f64 } else { n }
}

fn field(v: &Value, key: &Value) -> Result<Value, Stop> {
    Ok(match (v, key) {
        (Object(o), Text(k)) => get(o, k).cloned().unwrap_or(Null),
        (Array(a), Int(_) | Float(_)) => {
            let n = place(key.as_float().unwrap_or(0.0), a.len());
            if n >= 0.0 { a.get(n as usize).cloned().unwrap_or(Null) } else { Null }
        }
        (Null, Text(_) | Int(_) | Float(_) | Null) => Null,
        (_, Text(k)) => return error(format!("Cannot index {} with \"{k}\"", v.kind())),
        _ => return error(format!("Cannot index {} with {}", v.kind(), key.kind())),
    })
}

fn slice(v: &Value, from: &Value, to: &Value) -> Result<Value, Stop> {
    let length = match v {
        Null => return Ok(Null),
        Array(a) => a.len(),
        Text(s) => s.chars().count(),
        _ => return error(format!("Cannot index {} with object", v.kind())),
    };
    let limit = |n: &Value, none: usize| match n {
        Null => Ok(none),
        Int(_) | Float(_) => Ok(n.as_float().map_or(0.0, |n| place(n, length)).clamp(0.0, length as f64) as usize),
        _ => error("Start and end indices of an array slice must be numbers".into()),
    };
    let to = match to {
        Float(f) => limit(&Value::number(f.ceil()), length)?,
        _ => limit(to, length)?,
    };
    let count = to.saturating_sub(limit(from, 0)?);
    let from = to - count;
    Ok(match v {
        Array(a) => Value::array(a[from..to].to_vec()),
        Text(s) => Value::text(&s.chars().skip(from).take(count).collect::<String>()),
        _ => Null,
    })
}

fn merge(a: &mut value::Object, b: &value::Object) {
    for (k, v) in b {
        match (a.iter_mut().find(|(known, _)| known == k), v) {
            (Some((_, Object(old))), Object(new)) => merge(Rc::make_mut(old), new),
            (Some((_, old)), v) => *old = v.clone(),
            (None, v) => a.push((k.clone(), v.clone())),
        }
    }
}

fn math(sign: char, x: Value, y: &Value) -> Result<Value, Stop> {
    let wrong = |x: &Value, what: &str| error(format!("{} and {} cannot be {what}", short(x), short(y)));
    // Whole numbers without floating point, where the result fits
    if let (&Int(a), &Int(b)) = (&x, y) {
        let whole = match sign {
            '+' => a.checked_add(b),
            '-' => a.checked_sub(b),
            '*' => a.checked_mul(b),
            '/' if b != 0 && a.checked_rem(b) == Some(0) => Some(a / b),
            _ => None,
        };
        if let Some(n) = whole.filter(|n| n.unsigned_abs() < 1 << 53) {
            return Ok(Int(n));
        }
    }
    let numbers = x.as_float().zip(y.as_float());
    Ok(match (sign, numbers) {
        ('+', Some((a, b))) => Value::number(a + b),
        ('-', Some((a, b))) => Value::number(a - b),
        ('*', Some((a, b))) => Value::number(a * b),
        ('/' | '%', Some((_, 0.0))) => return wrong(&x, "divided because the divisor is zero"),
        ('/', Some((a, b))) => Value::number(a / b),
        ('%', Some((a, b))) => match (a as i64, b as i64) {
            (_, 0) => return wrong(&x, "divided because the divisor is zero"),
            (a, b) => Int(a.wrapping_rem(b)),
        },
        ('+', None) => match (x, y) {
            (Null, _) => y.clone(),
            (x, Null) => x,
            (Text(a), Text(b)) => Text([&*a, b].concat().into()),
            (Array(mut a), Array(b)) => {
                Rc::make_mut(&mut a).extend(b.iter().cloned());
                Array(a)
            }
            (Object(mut a), Object(b)) => {
                let all = Rc::make_mut(&mut a);
                b.iter().for_each(|(k, v)| set(all, k.clone(), v.clone()));
                Object(a)
            }
            (x, _) => return wrong(&x, "added"),
        },
        ('-', None) => match (&x, y) {
            (Array(a), Array(b)) => Value::array(a.iter().filter(|v| !b.contains(v)).cloned().collect()),
            _ => return wrong(&x, "subtracted"),
        },
        ('*', None) => match (x, y) {
            (Object(mut a), Object(b)) => {
                merge(Rc::make_mut(&mut a), b);
                Object(a)
            }
            (Text(s), Int(_) | Float(_)) => match y.as_float() {
                Some(n) if n >= 0.0 && n * (s.len() as f64) < 1e6 => Text(s.repeat(if n > 0.0 && n < 1.0 { 1 } else { n as usize }).into()),
                Some(n) if n >= 0.0 => return error("Repeat string result too long".into()),
                _ => Null,
            },
            (x, _) => return wrong(&x, "multiplied"),
        },
        ('/', None) => match (&x, y) {
            (Text(a), Text(b)) => split(a, b),
            _ => return wrong(&x, "divided"),
        },
        _ => return wrong(&x, "divided"),
    })
}

fn split(s: &str, by: &str) -> Value {
    Value::array(if s.is_empty() {
        Vec::new()
    } else if by.is_empty() {
        s.chars().map(|c| Value::text(c.encode_utf8(&mut [0; 4]))).collect()
    } else {
        s.split(by).map(Value::text).collect()
    })
}

fn to_text(v: &Value) -> Rc<str> {
    match v {
        Text(s) => s.clone(),
        _ => v.to_json().into(),
    }
}

fn contains(a: &Value, b: &Value) -> Result<bool, Stop> {
    Ok(match (a, b) {
        (Object(a), Object(b)) => {
            for (k, v) in b.iter() {
                match get(a, k) {
                    Some(w) if contains(w, v)? => {}
                    _ => return Ok(false),
                }
            }
            true
        }
        (Array(a), Array(b)) => b.iter().all(|v| a.iter().any(|w| w.kind() == v.kind() && contains(w, v).unwrap_or(false))),
        (Text(a), Text(b)) => a.contains(&**b),
        _ if a.kind() == b.kind() => a == b,
        _ => return error(format!("{} and {} cannot have their containment checked", short(a), short(b))),
    })
}

fn flatten(a: &[Value], to: &mut Vec<Value>) {
    for v in a {
        match v {
            Array(a) => flatten(a, to),
            _ => to.push(v.clone()),
        }
    }
}

fn call(function: Function, arguments: &[Filter], input: &Value, out: Out) -> Done {
    use Function as F;
    macro_rules! wrong {
        ($what:expr) => {
            self::error(format!("{} {}", short(input), $what))
        };
    }
    let array = |what: &str| match input {
        Array(a) => Ok(a),
        _ => wrong!(what),
    };
    let object = || match input {
        Object(o) => Ok(o),
        _ => wrong!("has no keys"),
    };
    let text = |what: &str| match input {
        Text(s) => Ok(s),
        _ => wrong!(what),
    };
    let number = || input.as_float().map_or_else(|| wrong!("number required"), Ok);
    // An array's values with what they are compared by
    let keyed = |what: &str| -> Result<Vec<(Vec<Value>, Value)>, Stop> { array(what)?.iter().map(|v| Ok((collect(&arguments[0], v)?, v.clone()))).collect() };
    let sort = |what: &str| -> Result<Vec<(Vec<Value>, Value)>, Stop> {
        let mut all = match arguments {
            [] => array(what)?.iter().map(|v| (vec![v.clone()], v.clone())).collect(),
            _ => keyed(what)?,
        };
        all.sort_by(|a, b| a.0.cmp(&b.0));
        Ok(all)
    };
    let list = |values: Vec<Value>| Value::array(values);
    let test = |v: &Value| -> Result<bool, Stop> { Ok(one(&arguments[0], v)?.is_some_and(|v| v.is_true())) };
    let members = || {
        let mut all = Vec::new();
        each(input, &mut |v| {
            all.push(v);
            Ok(())
        })?;
        Ok(all)
    };
    let only = |yes: bool, out: Out| if yes { out(input.clone()) } else { Ok(()) };
    let with = |out: Out, make: &mut dyn FnMut(Value) -> Result<Value, Stop>| run(&arguments[0], input, &mut |v| out(make(v)?));
    match function {
        F::abs => out(match input {
            Int(i) => i.checked_abs().map_or(Float((*i as f64).abs()), Int),
            Float(f) => Float(f.abs()),
            _ => return wrong!("has no absolute value"),
        }),
        F::add => {
            let mut sum = Null;
            each(input, &mut |v| {
                sum = math('+', std::mem::replace(&mut sum, Null), &v)?;
                Ok(())
            })?;
            out(sum)
        }
        F::add_1 => {
            let mut sum = Null;
            run(&arguments[0], input, &mut |v| {
                sum = math('+', std::mem::replace(&mut sum, Null), &v)?;
                Ok(())
            })?;
            out(sum)
        }
        F::all => out(Bool(members()?.iter().all(Value::is_true))),
        F::any => out(Bool(members()?.iter().any(Value::is_true))),
        F::all_1 | F::any_1 => {
            // Any one that decides it ends the search.
            let decides = function == F::any_1;
            for v in members()? {
                if test(&v)? == decides {
                    return out(Bool(decides));
                }
            }
            out(Bool(!decides))
        }
        F::arrays => only(matches!(input, Array(_)), out),
        F::ascii_downcase => out(Value::text(&text("cannot be put into lower case")?.to_ascii_lowercase())),
        F::ascii_upcase => out(Value::text(&text("cannot be put into upper case")?.to_ascii_uppercase())),
        F::booleans => only(matches!(input, Bool(_)), out),
        F::contains => with(out, &mut |v| Ok(Bool(self::contains(input, &v)?))),
        F::empty => Ok(()),
        F::startswith | F::endswith => with(out, &mut |v| match (input, &v) {
            (Text(a), Text(b)) => Ok(Bool(if function == F::startswith { a.starts_with(&**b) } else { a.ends_with(&**b) })),
            _ => error(format!("{}() requires string inputs", if function == F::startswith { "startswith" } else { "endswith" })),
        }),
        F::error => self::error(to_text(input).to_string()),
        F::error_1 => run(&arguments[0], input, &mut |v| self::error(to_text(&v).to_string())),
        F::first => out(field(input, &Int(0))?),
        F::last => out(field(input, &Int(-1))?),
        F::first_1 => one(&arguments[0], input)?.map_or(Ok(()), out),
        F::last_1 => {
            let mut last_one = None;
            run(&arguments[0], input, &mut |v| {
                last_one = Some(v);
                Ok(())
            })?;
            last_one.map_or(Ok(()), out)
        }
        F::flatten => {
            let mut to = Vec::new();
            self::flatten(array("cannot be flattened")?, &mut to);
            out(list(to))
        }
        F::floor => out(match input {
            Int(_) => input.clone(),
            _ => Value::number(number()?.floor()),
        }),
        F::round => out(Value::number(number()?.round())),
        F::sqrt => out(Value::number(number()?.sqrt())),
        F::to_entries => out(list(match input {
            Array(a) => a.iter().enumerate().map(|(i, v)| pair(Int(i as i64), v)).collect(),
            _ => object()?.iter().map(|(k, v)| pair(Text(k.clone()), v)).collect(),
        })),
        F::from_entries => {
            let mut made = Vec::new();
            for e in members()? {
                self::entry(&e, &mut made)?;
            }
            out(Value::object(made))
        }
        F::with_entries => {
            let mut made = Vec::new();
            for (k, v) in object()?.iter() {
                run(&arguments[0], &pair(Text(k.clone()), v), &mut |e| self::entry(&e, &mut made))?;
            }
            out(Value::object(made))
        }
        F::tojson => out(Value::text(&input.to_json())),
        F::fromjson => match value::read(text("cannot be parsed as JSON")?.as_bytes()) {
            Ok(all) if all.len() == 1 => out(all[0].clone()),
            Ok(_) => wrong!("isn't one JSON value"),
            Err(e) => self::error(e.to_string()),
        },
        F::tostring => out(Text(to_text(input))),
        F::tonumber => match input {
            Int(_) | Float(_) => out(input.clone()),
            Text(s) => match (s.parse::<i64>(), s.parse::<f64>()) {
                (Ok(i), _) if !s.starts_with('+') => out(Int(i)),
                (_, Ok(f)) if s.ends_with(|c: char| c.is_ascii_digit() || c == '.') => out(Float(f)),
                _ => wrong!("cannot be parsed as a number"),
            },
            _ => wrong!("cannot be parsed as a number"),
        },
        F::group_by => {
            let mut groups: Vec<(Vec<Value>, Vec<Value>)> = Vec::new();
            for (key, v) in sort("cannot be grouped, as it is not an array")? {
                match groups.last_mut() {
                    Some((known, group)) if *known == key => group.push(v),
                    _ => groups.push((key, vec![v])),
                }
            }
            out(list(groups.into_iter().map(|(_, group)| list(group)).collect()))
        }
        F::unique | F::unique_by => {
            let mut all = sort("cannot be sorted, as it is not an array")?;
            all.dedup_by(|b, a| a.0 == b.0);
            out(list(all.into_iter().map(|x| x.1).collect()))
        }
        F::sort | F::sort_by => out(list(sort("cannot be sorted, as it is not an array")?.into_iter().map(|x| x.1).collect())),
        F::min | F::min_by => {
            // The first one of equals; of the largest, the last one
            out(match arguments {
                [] => array("cannot be iterated over")?.iter().min().cloned(),
                _ => keyed("cannot be iterated over")?.into_iter().min_by(|a, b| a.0.cmp(&b.0)).map(|x| x.1),
            }
            .unwrap_or(Null))
        }
        F::max | F::max_by => out(match arguments {
            [] => array("cannot be iterated over")?.iter().max().cloned(),
            _ => keyed("cannot be iterated over")?.into_iter().max_by(|a, b| a.0.cmp(&b.0)).map(|x| x.1),
        }
        .unwrap_or(Null)),
        F::has => with(out, &mut |k| match (input, &k) {
            (Object(o), Text(k)) => Ok(Bool(get(o, k).is_some())),
            (Array(a), Int(_) | Float(_)) => Ok(Bool(k.as_float().is_some_and(|n| n >= 0.0 && n < a.len() as f64))),
            _ => self::error(format!("Cannot check whether {} has a {} key", input.kind(), k.kind())),
        }),
        F::join => with(out, &mut |by| {
            let mut s = String::new();
            for (i, v) in array("cannot be joined")?.iter().enumerate() {
                if i > 0 {
                    match &by {
                        Text(by) => s.push_str(by),
                        _ => return self::error(format!("{} cannot be put between strings", short(&by))),
                    }
                }
                match v {
                    Null => {}
                    Array(_) | Object(_) => return self::error(format!("{} cannot be added to a string", short(v))),
                    _ => s.push_str(&to_text(v)),
                }
            }
            Ok(Value::text(&s))
        }),
        F::keys | F::keys_unsorted => out(list(match input {
            Array(a) => (0..a.len() as i64).map(Int).collect(),
            _ if function == F::keys => sorted(object()?).into_iter().map(|(k, _)| Text(k.clone())).collect(),
            _ => object()?.iter().map(|(k, _)| Text(k.clone())).collect(),
        })),
        F::length => out(match input {
            Null => Int(0),
            Text(s) => Int(s.chars().count() as i64),
            Array(a) => Int(a.len() as i64),
            Object(o) => Int(o.len() as i64),
            Int(_) | Float(_) => return call(F::abs, &[], input, out),
            Bool(_) => return wrong!("has no length"),
        }),
        F::limit => run(&arguments[0], input, &mut |n| {
            let mut left = match n.as_float() {
                Some(n) if n >= 0.0 => n.ceil() as usize,
                _ => return self::error("Invalid arguments: limit needs a number that isn't negative".into()),
            };
            if left == 0 {
                return Ok(());
            }
            let mut ended = false;
            let done = run(&arguments[1], input, &mut |v| {
                out(v)?;
                left -= 1;
                ended = left == 0;
                if ended { Err(Stop::Enough) } else { Ok(()) }
            });
            if ended { Ok(()) } else { done }
        }),
        F::ltrimstr | F::rtrimstr => with(out, &mut |v| {
            Ok(match (input, &v) {
                (Text(a), Text(b)) => {
                    let rest = if function == F::ltrimstr { a.strip_prefix(&**b) } else { a.strip_suffix(&**b) };
                    rest.map_or_else(|| input.clone(), Value::text)
                }
                _ => input.clone(),
            })
        }),
        F::map => {
            let mut all = Vec::new();
            each(input, &mut |v| {
                run(&arguments[0], &v, &mut |v| {
                    all.push(v);
                    Ok(())
                })
            })?;
            out(list(all))
        }
        F::map_values => match input {
            Object(o) => {
                let mut made = Vec::new();
                for (k, v) in o.iter() {
                    if let Some(v) = one(&arguments[0], v)? {
                        made.push((k.clone(), v));
                    }
                }
                out(Value::object(made))
            }
            _ => {
                let mut all = Vec::new();
                for v in members()? {
                    all.extend(one(&arguments[0], &v)?);
                }
                out(list(all))
            }
        },
        F::not => out(Bool(!input.is_true())),
        F::nulls => only(matches!(input, Null), out),
        F::numbers => only(matches!(input, Int(_) | Float(_)), out),
        F::objects => only(matches!(input, Object(_)), out),
        F::scalars => only(!matches!(input, Array(_) | Object(_)), out),
        F::strings => only(matches!(input, Text(_)), out),
        F::values => only(!matches!(input, Null), out),
        F::range => run(&arguments[0], input, &mut |to| numbers_to(&Int(0), &to, out)),
        F::range_2 => run(&arguments[0], input, &mut |from| run(&arguments[1], input, &mut |to| numbers_to(&from, &to, out))),
        F::recurse => everything(input, out),
        F::reverse => out(match input {
            Null => list(Vec::new()),
            Text(s) => Value::text(&s.chars().rev().collect::<String>()),
            _ => list(array("cannot be reversed, as it is not an array")?.iter().rev().cloned().collect()),
        }),
        F::select => run(&arguments[0], input, &mut |v| if v.is_true() { out(input.clone()) } else { Ok(()) }),
        F::split => with(out, &mut |by| match (input, &by) {
            (Text(s), Text(by)) => Ok(self::split(s, by)),
            _ => self::error("split input and separator must be strings".into()),
        }),
        F::r#type => out(Value::text(input.kind())),
    }
}

fn pair(key: Value, value: &Value) -> Value {
    Value::object(vec![("key".into(), key), ("value".into(), value.clone())])
}

fn entry(e: &Value, to: &mut value::Object) -> Done {
    let Object(e) = e else { return error(format!("Cannot index {} with \"key\"", e.kind())) };
    let find = |names: &[&str]| names.iter().find_map(|n| get(e, n));
    let key = match ["key", "k", "name", "Name", "Key", "K"].iter().filter_map(|n| get(e, n)).find(|v| v.is_true()) {
        Some(Text(k)) => k.clone(),
        k => return error(format!("Cannot use {} as object key", short(k.unwrap_or(&Null)))),
    };
    set(to, key, find(&["value", "v", "Value", "V"]).cloned().unwrap_or(Null));
    Ok(())
}

fn numbers_to(from: &Value, to: &Value, out: Out) -> Done {
    let (Some(mut n), Some(to)) = (from.as_float(), to.as_float()) else { return error("Range bounds must be numeric".into()) };
    while n < to {
        out(Value::number(n))?;
        n += 1.0;
        if n % 256.0 == 0.0 {
            check_stop()?;
        }
    }
    Ok(())
}

impl std::fmt::Display for Mistake {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(&self.text)?;
        f.write_str(", character ")?;
        write!(f, "{}", self.at + 1)?;
        f.write_char(' ')
    }
}
