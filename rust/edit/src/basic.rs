// SPDX-FileCopyrightText: 2026-2027 Paul David Wögerer
// SPDX-License-Identifier: GPL-3.0-only
//! BASIC programs as text and back: BASIC 65, and the C64's BASIC 2. As `m65.cat -b` and VICE's petcat write them, with {clr} for
//! control codes and {$xx} for what has no name. From m65fs' BasicLister, BasicTokenizer and BasicTables.

// The words by their tokens; '?': none
const COMMON: &str = "END FOR NEXT DATA INPUT# INPUT DIM READ LET GOTO RUN IF RESTORE GOSUB RETURN REM STOP ON WAIT LOAD SAVE VERIFY DEF POKE PRINT# PRINT \
CONT LIST CLR CMD SYS OPEN CLOSE GET NEW TAB( TO FN SPC( THEN NOT STEP + - * / ^ AND OR > = < SGN INT ABS USR FRE POS SQR RND LOG EXP COS SIN TAN ATN PEEK \
LEN STR$ VAL ASC CHR$ LEFT$ RIGHT$ MID$ GO";
/// From $CC
const EXTENDED: &str = "RGRAPHIC RCOLOR ? JOY RPEN DEC HEX$ ERR$ INSTR ELSE RESUME TRAP TRON TROFF SOUND VOL AUTO IMPORT GRAPHIC PAINT CHAR BOX CIRCLE PASTE CUT \
LINE MERGE COLOR SCNCLR XOR HELP DO LOOP EXIT DIR DSAVE DLOAD HEADER SCRATCH COLLECT COPY RENAME BACKUP DELETE RENUMBER KEY MONITOR USING UNTIL WHILE";
/// Behind $CE
const FUNCTIONS: &str = "? ? POT BUMP LPEN RSPPOS RSPRITE RSPCOLOR LOG10 RWINDOW POINTER MOD PIXEL RPALETTE RSPEED RPLAY WPEEK DECBIN STRBIN$ HASBIT RPT$ RDISK \
LOG2 RSPRSYS";
/// Behind $FE
const COMMANDS: &str = "? ? BANK FILTER PLAY TEMPO MOVSPR SPRITE SPRCOLOR RREG ENVELOPE SLEEP CATALOG DOPEN APPEND DCLOSE BSAVE BLOAD RECORD CONCAT DVERIFY \
DCLEAR SPRSAV COLLISION BEGIN BEND WINDOW BOOT FREAD# WPOKE FWRITE# DMA ? EDMA ? MEM OFF FAST SPEED TYPE BVERIFY ECTORY ERASE FIND CHANGE SET SCREEN POLYGON \
ELLIPSE VIEWPORT GCOPY PEN PALETTE DMODE DPAT FORMAT TURBO FOREGROUND ? BACKGROUND BORDER HIGHLIGHT MOUSE RMOUSE DISK CURSOR RCURSOR LOADIFF SAVEIFF EDIT FONT \
FGOTO FGOSUB MOUNT FREEZER CHDIR DOT INFO BIT UNLOCK LOCK MKDIR << >> VSYNC";
/// The control codes $00-$1F and $80-$9F
const CONTROLS: &str = "? ? ? stop ? wht ? ? dish ensh ? ? ? ? swlc ? ? down rvon home del ? ? ? ? ? ? esc red rght grn blu \
? orng ? ? ? f1 f3 f5 f7 f2 f4 f6 f8 sret swuc ? blk up rvof clr inst brn lred gry1 gry2 lgrn lblu gry3 pur left yel cyn";

const REM: u8 = 0x8f;
const DATA: u8 = 0x83;
const PI: u8 = 0xff;
const GO: u8 = 0xcb;
const TO: u8 = 0xa4;
/// GOTO, GOSUB, RUN, RESTORE, THEN, ELSE, RESUME, TRAP: a line's number can follow
const JUMPS: [u8; 8] = [0x89, 0x8d, 0x8a, 0x8c, 0xa7, 0xd5, 0xd6, 0xd7];
const COLLISION: (u8, u8) = (0xfe, 0x17); // its second argument
pub const LAST_LINE: u32 = 63999;
pub const BASIC_65: u16 = 0x2001;
pub const BASIC_2: u16 = 0x0801;

struct Word {
    name: &'static [u8],
    prefix: u8, // or 0
    token: u8,
}

/// The words of one BASIC, by their first character, the longest first
pub struct Words {
    all: Vec<Word>,
    start: [u8; 65], // of each character from ' ' to '_'
    pub address: u16,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Class {
    Plain,
    Word,
    Text,
    Number,
    Remark,
}

impl Words {
    /// For programs at this address: BASIC_65 or BASIC_2
    pub fn new(address: u16) -> Words {
        let mut all = Vec::new();
        let mut add = |text: &'static str, prefix: u8, first: u8| {
            for (i, name) in text.split(' ').enumerate() {
                if name != "?" {
                    all.push(Word { name: name.as_bytes(), prefix, token: first + i as u8 });
                }
            }
        };
        add(COMMON, 0, 0x80);
        if address == BASIC_65 {
            add(EXTENDED, 0, 0xcc);
            add(FUNCTIONS, 0xce, 0);
            add(COMMANDS, 0xfe, 0);
        }
        all.sort_by_key(|w| (w.name[0], usize::MAX - w.name.len()));
        let mut start = [0; 65];
        for (c, s) in start.iter_mut().enumerate() {
            *s = all.iter().take_while(|w| (w.name[0] as usize) < c + 0x20).count() as u8;
        }
        Words { all, start, address }
    }

    fn find(&self, text: &[u8]) -> Option<&Word> {
        let c = text.first()?.to_ascii_uppercase().wrapping_sub(0x20) as usize;
        if c >= 64 {
            return None;
        }
        self.all[self.start[c] as usize..self.start[c + 1] as usize].iter().find(|w| text.len() >= w.name.len() && text[..w.name.len()].eq_ignore_ascii_case(w.name))
    }
    fn name(&self, prefix: u8, token: u8) -> Option<&'static [u8]> {
        self.all.iter().find(|w| w.prefix == prefix && w.token == token).map(|w| w.name)
    }

    /// The parts of a line, for colors: `part(from, to, class)`
    pub fn parts(&self, line: &[u8], mut part: impl FnMut(usize, usize, Class)) {
        let mut i = line.iter().take_while(|c| c.is_ascii_digit()).count();
        part(0, i, Class::Number);
        let mut data = false;
        while i < line.len() {
            let from = i;
            let c = line[i];
            i += 1;
            let class = if c == b'"' {
                while i < line.len() {
                    i += 1;
                    if line[i - 1] == b'"' {
                        break;
                    }
                }
                Class::Text
            } else if data {
                data = c != b':';
                Class::Plain
            } else if let Some(w) = self.find(&line[from..]) {
                i = from + w.name.len();
                if w.token == REM && w.prefix == 0 {
                    part(from, line.len(), Class::Remark);
                    return;
                }
                data = w.token == DATA && w.prefix == 0;
                if w.name[0].is_ascii_alphabetic() { Class::Word } else { Class::Plain }
            } else if c.is_ascii_digit() || c == b'$' && line.get(i).is_some_and(|c| c.is_ascii_hexdigit()) {
                let hex = c == b'$';
                while i < line.len() && (line[i].is_ascii_digit() || line[i] == b'.' && !hex || hex && line[i].is_ascii_hexdigit()) {
                    i += 1;
                }
                Class::Number
            } else {
                Class::Plain
            };
            part(from, i, class);
        }
    }

    /// Where other lines' numbers are in a line, as RENUMBER of BASIC 65 finds them: `target(from, to)`
    pub fn targets(&self, line: &[u8], mut target: impl FnMut(usize, usize)) {
        let digits = |i: usize| i + line[i..].iter().take_while(|c| c.is_ascii_digit()).count();
        let spaces = |i: usize| i + line[i..].iter().take_while(|c| **c == b' ').count();
        let mut i = digits(spaces(0));
        let mut go = false; // GO, and TO may follow
        let mut depth = None; // of brackets, behind COLLISION
        while i < line.len() {
            let c = line[i];
            let Some(w) = self.find(&line[i..]) else {
                match (c, depth) {
                    (b'"', _) => i += 1 + line[i + 1..].iter().position(|&c| c == b'"').unwrap_or(line.len()),
                    (b'{', _) => i += line[i..].iter().position(|&c| c == b'}').unwrap_or(line.len()),
                    (b'(', Some(d)) => depth = Some(d + 1),
                    (b')', Some(d)) => depth = Some(d - 1),
                    (b':', _) => depth = None,
                    (b',', Some(0)) => {
                        depth = None;
                        let from = spaces(i + 1);
                        if digits(from) > from {
                            target(from, digits(from));
                        }
                    }
                    _ => {}
                }
                go &= c == b' ';
                i += 1;
                continue;
            };
            i += w.name.len();
            let was_go = std::mem::replace(&mut go, (w.prefix, w.token) == (0, GO));
            match (w.prefix, w.token) {
                (0, REM) => return,
                (0, DATA) => {
                    let mut quoted = false;
                    while i < line.len() && (quoted || line[i] != b':') {
                        quoted ^= line[i] == b'"';
                        i += 1;
                    }
                }
                COLLISION => depth = Some(0),
                (0, t) if JUMPS.contains(&t) || was_go && t == TO => loop {
                    let from = spaces(i);
                    let end = digits(from);
                    if end > from {
                        target(from, end);
                    }
                    let next = spaces(end);
                    if line.get(next) != Some(&b',') {
                        i = end;
                        break;
                    }
                    i = next + 1; // ON X GOTO 10,20
                },
                _ => {}
            }
        }
    }

    /// The lines `from..to` get the numbers `first`, `first + step`, and all jumps to them too. Or the index of the line that isn't right, and why
    pub fn renumber(&self, lines: &[Vec<u8>], from: usize, to: usize, first: u32, step: u32) -> Result<Vec<Vec<u8>>, (usize, String)> {
        let mut numbers: Vec<(u32, u32)> = Vec::new(); // old and new
        let mut next = first;
        for (n, line) in lines.iter().enumerate() {
            let line = line.trim_ascii();
            if line.is_empty() {
                continue;
            }
            let old = number_of(line).filter(|n| *n <= LAST_LINE).ok_or_else(|| (n, "A line starts with its number, up to 63999".into()))?;
            let mut new = old;
            if (from..to).contains(&n) {
                new = next;
                next = next.saturating_add(step);
            }
            if new > LAST_LINE {
                return Err((n, format!("It would be {new}, but 63999 is the last one")));
            }
            if let Some(&(before, new_before)) = numbers.last() {
                if old <= before {
                    return Err((n, format!("{old} comes after {before}")));
                }
                if new <= new_before {
                    return Err((n, format!("There is no room: {new} would come after {new_before}")));
                }
            }
            numbers.push((old, new));
        }
        let mut out = Vec::with_capacity(lines.len());
        for (n, line) in lines.iter().enumerate() {
            let line = line.trim_ascii_start();
            let mut new = Vec::with_capacity(line.len() + 4);
            let mut at = 0;
            let mut missing = None;
            let mut put = |from: usize, to: usize| match number_of(&line[from..to]).and_then(|old| numbers.binary_search_by_key(&old, |n| n.0).ok()) {
                Some(i) => {
                    new.extend_from_slice(&line[at..from]);
                    new.extend(numbers[i].1.to_string().bytes());
                    at = to;
                }
                None => missing = Some(String::from_utf8_lossy(&line[from..to]).into_owned()),
            };
            let digits = line.iter().take_while(|c| c.is_ascii_digit()).count();
            if digits > 0 {
                put(0, digits);
            }
            self.targets(line, put);
            if let Some(m) = missing {
                return Err((n, format!("There is no line {m}")));
            }
            new.extend_from_slice(&line[at..]);
            out.push(new);
        }
        Ok(out)
    }

    // ---------------------------------------------------------------- a program as text

    /// A character that isn't a token
    fn show(b: u8, to: &mut Vec<u8>) {
        match b {
            b'A'..=b'Z' => to.push(b + 0x20),
            0xc1..=0xda => to.push(b - 0x80),
            0x20..=0x5f | 0xa0..=0xfe => to.push(b),
            PI => to.push(b'~'),
            _ => {
                let i = if b < 0x20 { b as usize } else if b & 0xe0 == 0x80 { b as usize - 0x60 } else { usize::MAX };
                to.push(b'{');
                match CONTROLS.split(' ').nth(i).filter(|n| *n != "?") {
                    Some(name) => to.extend_from_slice(name.as_bytes()),
                    None => hex(b, to),
                }
                to.push(b'}');
            }
        }
    }

    fn line(&self, code: &[u8], to: &mut Vec<u8>) {
        let (mut quoted, mut remark) = (false, false);
        let mut i = 0;
        while i < code.len() {
            let b = code[i];
            i += 1;
            quoted ^= b == b'"';
            if quoted || remark || b < 0x80 || b == PI {
                Self::show(b, to);
                continue;
            }
            let is_prefix = self.address == BASIC_65 && (b == 0xce || b == 0xfe) && i < code.len();
            let name = if is_prefix {
                i += 1;
                self.name(b, code[i - 1])
            } else {
                self.name(0, b)
            };
            match name {
                Some(name) => to.extend(name.iter().map(|c| c.to_ascii_lowercase())),
                None => {
                    for &b in &code[i - 1 - is_prefix as usize..i] {
                        to.push(b'{');
                        hex(b, to);
                        to.push(b'}');
                    }
                }
            }
            remark = b == REM;
        }
    }

    // ---------------------------------------------------------------- and back

    /// The program file, or the index of the line that isn't right, and why
    pub fn tokenize(&self, lines: &[Vec<u8>]) -> Result<Vec<u8>, (usize, String)> {
        let mut out = Vec::from(self.address.to_le_bytes());
        let mut previous = -1;
        for (n, line) in lines.iter().enumerate() {
            let line = line.trim_ascii();
            if line.is_empty() {
                continue;
            }
            let digits = line.iter().take_while(|c| c.is_ascii_digit()).count();
            let number = match number_of(line) {
                Some(number) if number <= LAST_LINE => number as i32,
                _ if digits > 0 => return Err((n, "Line numbers go up to 63999".into())),
                _ => return Err((n, "A line starts with its number".into())),
            };
            if number <= previous {
                return Err((n, format!("{number} comes after {previous}")));
            }
            previous = number;
            let link = out.len();
            out.extend_from_slice(&[0, 0, number as u8, (number >> 8) as u8]);
            self.crunch(line[digits..].trim_ascii_start(), &mut out).map_err(|e| (n, e))?;
            out.push(0);
            let next = self.address as usize + out.len() - 2;
            if next > 0xf700 {
                return Err((n, "The program is too long".into()));
            }
            out[link] = next as u8;
            out[link + 1] = (next >> 8) as u8;
        }
        out.extend_from_slice(&[0, 0]);
        Ok(out)
    }

    fn crunch(&self, text: &[u8], out: &mut Vec<u8>) -> Result<(), String> {
        let (mut quoted, mut remark, mut data) = (false, false, false);
        let mut i = 0;
        while i < text.len() {
            let c = text[i];
            if c == b'{' {
                let end = text[i..].iter().position(|&c| c == b'}').ok_or("{ without }")?;
                let name = &text[i + 1..i + end];
                out.push(control(name).ok_or_else(|| format!("{{{}}} isn't a control code", String::from_utf8_lossy(name)))?);
                i += end + 1;
                continue;
            }
            quoted ^= c == b'"';
            if !(quoted || remark || data)
                && let Some(w) = self.find(&text[i..])
            {
                if w.prefix != 0 {
                    out.push(w.prefix);
                }
                out.push(w.token);
                remark = w.prefix == 0 && w.token == REM;
                data = w.prefix == 0 && w.token == DATA;
                i += w.name.len();
                continue;
            }
            let plain = !(quoted || remark || data);
            data &= quoted || c != b':';
            out.push(match c {
                b'?' if plain => 0x99, // PRINT, as BASIC's editor takes it
                b'a'..=b'z' => c - 0x20,
                b'A'..=b'Z' if quoted || remark => c | 0x80,
                b'~' => PI,
                0x20..=0x5f | 0xa0..=0xfe => c,
                _ => return Err(format!("PETSCII has no '{}'", if c.is_ascii_graphic() { c as char } else { '?' })),
            });
            i += 1;
        }
        Ok(())
    }
}

fn hex(b: u8, to: &mut Vec<u8>) {
    to.push(b'$');
    to.extend([b >> 4, b & 15].map(|d| b"0123456789abcdef"[d as usize]));
}

fn control(name: &[u8]) -> Option<u8> {
    if let [b'$', a, b] = name {
        let digit = |c: &u8| (*c as char).to_digit(16);
        return Some((digit(a)? << 4 | digit(b)?) as u8);
    }
    let i = CONTROLS.split(' ').position(|n| n != "?" && n.as_bytes().eq_ignore_ascii_case(name))? as u8;
    Some(if i < 0x20 { i } else { i + 0x60 })
}

/// The number a line begins with
pub fn number_of(line: &[u8]) -> Option<u32> {
    let digits = line.iter().take_while(|c| c.is_ascii_digit()).count();
    if digits == 0 || digits > 5 {
        return None;
    }
    Some(line[..digits].iter().fold(0, |n, c| n * 10 + (c - b'0') as u32))
}

/// The lines of a program file, its words, and how many bytes are behind the program: machine code, or rests of the memory. Or why
/// it isn't one
pub fn list(file: &[u8]) -> Result<(Vec<Vec<u8>>, Words, usize), &'static str> {
    let word = |at: usize| Some(*file.get(at)? as u16 | (*file.get(at + 1)? as u16) << 8);
    let words = match word(0) {
        Some(a @ (BASIC_65 | BASIC_2)) => Words::new(a),
        _ => return Err("It isn't a program for BASIC 65 or the C64's BASIC."),
    };
    let mut lines = Vec::new();
    let mut at = 2;
    loop {
        match word(at) {
            None => return Err("The program has no end."),
            Some(0) => break,
            _ => {}
        }
        let number = word(at + 2).ok_or("The program has no end.")?;
        let length = file[at + 4..].iter().position(|&b| b == 0).ok_or("The program has no end.")?;
        let mut line = format!("{number} ").into_bytes();
        words.line(&file[at + 4..at + 4 + length], &mut line);
        lines.push(line);
        at += length + 5;
    }
    Ok((lines, words, file.len() - at - 2))
}

/// BASIC's errors by their numbers, from 1
const ERRORS: &str = "TOO MANY FILES|FILE OPEN|FILE NOT OPEN|FILE NOT FOUND|DEVICE NOT PRESENT|NOT INPUT FILE|NOT OUTPUT FILE|MISSING FILE NAME|\
ILLEGAL DEVICE NUMBER|NEXT WITHOUT FOR|SYNTAX|RETURN WITHOUT GOSUB|OUT OF DATA|ILLEGAL QUANTITY|OVERFLOW|OUT OF MEMORY|UNDEFINED STATEMENT|BAD SUBSCRIPT|\
REDIMENSIONED ARRAY|DIVISION BY ZERO|ILLEGAL DIRECT|TYPE MISMATCH|STRING TOO LONG|FILE DATA|FORMULA TOO COMPLEX|CAN'T CONTINUE|UNDEFINED FUNCTION|VERIFY|LOAD|\
BREAK|CAN'T RESUME|LOOP NOT FOUND|LOOP WITHOUT DO|DIRECT MODE ONLY|SCREEN NOT OPEN|BAD DISK|BEND NOT FOUND|LINE NUMBER TOO LARGE|UNRESOLVED REFERENCE|\
UNIMPLEMENTED COMMAND|FILE READ|EDIT MODE|RESERVED NAME|CBDOS DRIVES ONLY";
pub fn error_name(number: u8) -> &'static str {
    ERRORS.split('|').nth(number.wrapping_sub(1) as usize).unwrap_or("UNKNOWN")
}

/// The text's line, and from where to where in it, of the statement behind an address of the running program: a ':', or the 0 before a line
pub fn statement_at(file: &[u8], address: u16, lines: &[Vec<u8>]) -> Option<(usize, usize, usize)> {
    let at = (address as usize + 2).checked_sub(BASIC_65 as usize)?;
    let mut start = 2;
    let mut line = 0;
    let end = loop {
        if file.get(start..start + 2)? == [0, 0] {
            return None;
        }
        let end = start + 4 + file.get(start + 4..)?.iter().position(|&b| b == 0)?;
        if at < end {
            break end;
        }
        start = end + 1;
        line += 1;
    };
    let mut count = colons(&file[start + 4..(at + 1).clamp(start + 4, end)]).count();
    let n = lines.iter().enumerate().filter(|(_, l)| !l.trim_ascii().is_empty()).nth(line)?.0;
    let text = &lines[n];
    let mut from = text.iter().position(|c| !c.is_ascii_digit() && *c != b' ')?;
    let mut to = text.trim_ascii_end().len();
    for colon in colons(text) {
        if count == 0 {
            to = colon;
            break;
        }
        count -= 1;
        from = colon + 1;
    }
    from += text[from..].iter().take_while(|c| **c == b' ').count();
    Some((n, from.min(to), to))
}
/// Those between statements
fn colons(code: &[u8]) -> impl Iterator<Item = usize> {
    let mut quoted = false;
    code.iter().enumerate().filter_map(move |(i, &c)| {
        quoted ^= c == b'"';
        (c == b':' && !quoted).then_some(i)
    })
}
