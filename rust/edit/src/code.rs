// SPDX-FileCopyrightText: 2026-2027 Paul David Wögerer
// SPDX-License-Identifier: GPL-3.0-only
//! The parts of a line of C, C++ and Rust
use crate::asm::{self, Part};
use crate::file::ends_with;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Language {
    None,
    Asm,
    C,
    Cpp,
    Rust,
}

/// By the name; a disk's file can have a type behind it: NAME.ASM,S
pub fn language(name: &str) -> Language {
    let name = name.split(',').next().unwrap_or(name);
    let is = |endings: &str| endings.split(' ').any(|e| ends_with(name, e));
    match () {
        _ if is(".asm .s .a .inc .a65 .s65 .acme") => Language::Asm,
        _ if is(".c") => Language::C,
        _ if is(".h .cpp .hpp .cc .hh .cxx .hxx .ino") => Language::Cpp, // (a .h can be both)
        _ if is(".rs") => Language::Rust,
        _ => Language::None,
    }
}

impl Language {
    pub fn name(self) -> &'static str {
        match self {
            Language::None => "",
            Language::Asm => ", assembler",
            Language::C => ", C",
            Language::Cpp => ", C++",
            Language::Rust => ", Rust",
        }
    }
}

const C: &str = "alignas alignof asm auto break case const constexpr continue default do else enum extern false for goto if inline nullptr register restrict return sizeof static \
static_assert struct switch thread_local true typedef typeof union volatile while _Alignas _Alignof _Atomic _Generic _Noreturn _Static_assert _Thread_local __asm__ __attribute__";
const CPP: &str = "and catch class co_await co_return co_yield concept consteval constinit const_cast decltype delete dynamic_cast explicit export final friend mutable namespace new \
noexcept not operator or override private protected public reinterpret_cast requires static_cast template this throw try typeid typename using virtual xor";
const C_TYPES: &str = "bool char double float int long short signed unsigned void _Bool FILE";
const RUST: &str = "as async await break const continue crate dyn else enum extern false fn for if impl in let loop match mod move mut pub ref return self static struct super trait true \
type union unsafe use where while Self";
const RUST_TYPES: &str = "bool char f32 f64 i8 i16 i32 i64 i128 isize str u8 u16 u32 u64 u128 usize";

fn is_in(words: &str, word: &[u8]) -> bool {
    words.split(' ').any(|w| w.as_bytes() == word)
}
fn in_word(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_' || c >= 0x80
}

/// How a line starts: 0, in a string that ends with ", in one that ends with " and up to 15 #, or in comments, one inside the other
pub type State = u8;
const STRING: State = 1;
const RAW: State = 16; // + number of #
const COMMENT: State = 32; // + depth

/// Calls `found` with each part: from, to. Returns how the next line starts.
pub fn parts(language: Language, line: &[u8], state: State, found: &mut dyn FnMut(usize, usize, Part)) -> State {
    match language {
        Language::None => 0,
        Language::Asm => asm::parts(line, state != 0, found) as State,
        _ => code(language, line, state, found),
    }
}

/// The end of a string, and how the next line starts
fn string_end(language: Language, line: &[u8], mut i: usize, state: State) -> (usize, State) {
    if state >= RAW {
        while i < line.len() {
            i += 1;
            if language != Language::Rust {
                // )", or )NAME"
                if line[i - 1] == b')'
                    && let Some(n) = line[i..].iter().take(17).position(|c| *c == b'"')
                    && line[i..i + n].iter().all(|c| in_word(*c))
                {
                    return (i + n + 1, 0);
                }
            } else if line[i - 1] == b'"' {
                let count = (state - RAW) as usize;
                if line[i..].iter().take_while(|c| **c == b'#').count() >= count {
                    return (i + count, 0);
                }
            }
        }
        return (i, state);
    }
    while i < line.len() {
        match line[i] {
            b'"' => return (i + 1, 0),
            b'\\' if i + 1 == line.len() => return (i + 1, STRING),
            b'\\' => i += 2,
            _ => i += 1,
        }
    }
    (line.len(), if language == Language::Rust { STRING } else { 0 })
}

#[inline(never)]
fn code(language: Language, line: &[u8], mut state: State, found: &mut dyn FnMut(usize, usize, Part)) -> State {
    let is_rust = language == Language::Rust;
    let run = |from: usize, is: &dyn Fn(u8) -> bool| from + line[from..].iter().take_while(|c| is(**c)).count();
    let at = |i: usize| line.get(i).copied().unwrap_or(0);
    let mut i = 0;
    let mut first = true; // nothing but spaces before
    if state != 0 && state < COMMENT {
        (i, state) = string_end(language, line, 0, state);
        found(0, i, Part::Text);
        first = false;
    }
    while i < line.len() {
        let from = i;
        if state >= COMMENT || line[i..].starts_with(b"/*") {
            while i < line.len() {
                if line[i..].starts_with(b"/*") && (is_rust || state < COMMENT) {
                    state = if state < COMMENT { COMMENT } else { state.saturating_add(1) };
                    i += 2;
                } else if line[i..].starts_with(b"*/") {
                    i += 2;
                    if state == COMMENT {
                        state = 0;
                        break;
                    }
                    state -= 1;
                } else {
                    i += 1;
                }
            }
            found(from, i, Part::Remark);
            continue;
        }
        match line[i] {
            b' ' | b'\t' => {
                i += 1;
                continue;
            }
            b'/' if at(i + 1) == b'/' => {
                found(i, line.len(), Part::Remark);
                return 0;
            }
            b'"' => {
                (i, state) = string_end(language, line, i + 1, 0);
                found(from, i, Part::Text);
            }
            b'\'' => {
                // 'a', '\n', '\u{e4}'; without the second ', it's a lifetime in Rust
                let end = if at(i + 1) == b'\\' { i + 3 } else { run(i + 1, &|c| c >= 0x80).max(i + 2) };
                let end = run(end.min(line.len()), &|c| at(i + 1) == b'\\' && c != b'\'');
                if at(end) == b'\'' {
                    i = end + 1;
                    found(from, i, Part::Text);
                } else {
                    i = run(i + 1, &in_word);
                    if is_rust {
                        found(from, i, Part::Label);
                    }
                }
            }
            b'0'..=b'9' => {
                let is_hex = matches!(at(i + 1), b'x' | b'X');
                while i < line.len() {
                    let (c, next) = (line[i], at(i + 1));
                    let is_part = in_word(c)
                        || c == b'.' && (next.is_ascii_digit() || !is_rust && next != b'.')
                        || c == b'\'' && language == Language::Cpp && next.is_ascii_alphanumeric()
                        || matches!(c, b'+' | b'-') && !is_hex && matches!(line[i - 1], b'e' | b'E') && next.is_ascii_digit();
                    if !is_part {
                        break;
                    }
                    i += 1;
                }
                found(from, i, Part::Number);
            }
            b'#' if is_rust && (at(i + 1) == b'[' || line[i..].starts_with(b"#![")) => {
                let mut depth = 0;
                while i < line.len() {
                    depth += (line[i] == b'[') as i32 - (line[i] == b']') as i32;
                    i += 1;
                    if line[i - 1] == b']' && depth == 0 {
                        break;
                    }
                }
                found(from, i, Part::Directive);
            }
            b'#' if !is_rust && first => {
                let name = run(i + 1, &|c| c == b' ' || c == b'\t');
                i = run(name, &in_word);
                found(from, i, Part::Directive);
                let file = run(i, &|c| c == b' ' || c == b'\t');
                if line[name..i].starts_with(b"include")
                    && at(file) == b'<'
                    && let Some(n) = line[file..].iter().position(|c| *c == b'>')
                {
                    i = file + n + 1;
                    found(file, i, Part::Text);
                }
            }
            c if in_word(c) => {
                i = run(i, &in_word);
                let word = &line[from..i];
                // r"", br#""#, b"", c"", b''; R"()", L"", u8""
                let raw = if is_rust { matches!(word, b"r" | b"br" | b"cr") } else { language == Language::Cpp && matches!(word, b"R" | b"LR" | b"uR" | b"UR" | b"u8R") };
                let marks = if raw && is_rust { run(i, &|c| c == b'#') - i } else { 0 };
                if raw && at(i + marks) == b'"' {
                    (i, state) = string_end(language, line, i + marks + 1, RAW + marks.min(15) as u8);
                    found(from, i, Part::Text);
                } else if at(i) == b'"' && matches!(word, b"b" | b"c" | b"L" | b"u" | b"U" | b"u8") {
                    (i, state) = string_end(language, line, i + 1, 0);
                    found(from, i, Part::Text);
                } else if is_rust {
                    if at(i) == b'!' && at(i + 1) != b'=' {
                        i += 1;
                        found(from, i, Part::Directive);
                    } else if is_in(RUST, word) {
                        found(from, i, Part::Instruction);
                    } else if is_in(RUST_TYPES, word) || word[0].is_ascii_uppercase() && (word.len() == 1 || word.iter().any(u8::is_ascii_lowercase)) {
                        found(from, i, Part::Label);
                    }
                } else if is_in(C, word) || language == Language::Cpp && is_in(CPP, word) {
                    found(from, i, Part::Instruction);
                } else if is_in(C_TYPES, word) || word.ends_with(b"_t") || language == Language::Cpp && matches!(word, b"wchar_t" | b"string") {
                    found(from, i, Part::Label);
                }
            }
            _ => i += 1,
        }
        first = false;
    }
    state
}
