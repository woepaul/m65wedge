// SPDX-FileCopyrightText: 2026-2027 Paul David Wögerer
// SPDX-License-Identifier: GPL-3.0-only
//! The window, the menu and the keys
use crate::asm::Part;
use crate::code::{self, Language, language};
use crate::basic::{BASIC_65, Class, Words, error_name, number_of};
use crate::file::{self, change_kind, end_of_line, kind_of_name, LISTINGS, Listing};
use crate::petscii::{Kind, look, typed};
use crate::text::{Place, Text};
use crate::session::{Reader, Writer};
use mega65::{basic, keys};
use mega65::screen::color::{BLUE, CYAN, LIGHT_BLUE, LIGHT_GRAY, LIGHT_GREEN, PINK, RED, WHITE};
use mega65::tui::{self, ALT, CTRL, Dialog, Event, Item, Line, MEGA, SELECTED, SHIFT, TEXT, Tui, Window, f, follow_units, internal_units};
use std::{borrow::Cow, cell::{Cell, RefCell}, fs, rc::Rc};

const LEFT: i32 = 0x19d;
const RIGHT: i32 = 0x11d;
const UP: i32 = 0x191;
const DOWN: i32 = 0x111;
const HOME: i32 = 0x113;
const CLEAR: i32 = 0x193;
const INSERT: i32 = 0x194;
const TAB: usize = 4;
const WIDTH: usize = 90;

const CODE: u8 = colors(PINK);
const WORD: u8 = colors(WHITE);
const STRING: u8 = colors(LIGHT_GREEN);
const NUMBER: u8 = colors(LIGHT_BLUE);
const REMARK: u8 = colors(LIGHT_GRAY);
const DIRECTIVE: u8 = colors(CYAN);
const LABEL: u8 = colors(PINK);
const WRONG: u8 = tui::underlined(PINK);

const fn colors(c: u32) -> u8 {
    tui::colors(c, BLUE)
}

#[derive(Clone, Copy, PartialEq)]
#[repr(i32)]
enum Do {
    New = 1,
    Open,
    Save,
    SaveAs,
    Quit,
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    All,
    Find,
    Again,
    Replace,
    GoTo,
    Kind,
    Graphics,
    Keys,
    Renumber,
    Overwrite,
    Small,
    Overscan,
    Close,
    Run,
    Next,
    Tile,
}
const COMMANDS: [Do; 26] = [
    Do::New, Do::Open, Do::Save, Do::SaveAs, Do::Quit, Do::Undo, Do::Redo, Do::Cut, Do::Copy, Do::Paste, Do::All, Do::Find, Do::Again, Do::Replace, Do::GoTo, Do::Kind, Do::Graphics, Do::Keys, Do::Renumber, Do::Overwrite, Do::Small, Do::Overscan, Do::Close, Do::Run, Do::Next, Do::Tile,
];

struct Editor {
    text: Text,
    kind: Kind,
    words: Words,
    crlf: bool,
    listing: Listing,
    graphics: bool, // capitals and graphics
    path: String,   // or empty
    cursor: Place,
    anchor: Place, // the other end of the selection
    wanted: usize, // the column on the screen, for up and down
    left: usize,   // the first column that is shown
    language: Language,
    error: Option<(usize, usize, usize, Vec<u8>)>, // underlined: a line, from and to, while it is this text
    message: String,       // in red below the text, until the next key
    comments: Vec<code::State>, // whether a line starts in a comment or a string, for the first lines
}

impl Editor {
    fn new(kind: Kind, path: String) -> Editor {
        Editor {
            text: Text::new(vec![], end_of_line(kind)),
            kind,
            words: Words::new(BASIC_65),
            crlf: false,
            listing: Listing::No,
            graphics: false,
            path,
            cursor: (0, 0),
            anchor: (0, 0),
            wanted: 0,
            left: 0,
            language: Language::None,
            error: None,
            message: String::new(),
            comments: vec![],
        }
    }
    /// With a message, if there is something to say about it
    fn load(path: &str) -> Result<(Editor, Option<String>), String> {
        let bytes = fs::read(path).map_err(|e| e.to_string())?;
        let l = file::load(&bytes, path)?;
        let mut e = Editor::new(l.kind, path.into());
        (e.text, e.crlf, e.listing) = (Text::new(l.lines, end_of_line(l.kind)), l.crlf, l.listing);
        if let Some(w) = l.words {
            e.words = w;
        }
        if l.rest > 1 {
            // Never over the old file
            e.path.clear();
            e.text.set_unsaved();
            return Ok((e, Some(format!("Behind the program are {} bytes more,\nmaybe machine code. They aren't shown here,\nand saving leaves them out: it asks for a new name.", l.rest))));
        }
        if e.kind != Kind::Basic && bytes.contains(&0) {
            // A disk image or a program: F5 must not write over it
            e.path.clear();
            return Ok((e, Some("This isn't a text: it has zero bytes.\nYou can look at it, but saving asks for a new name.".into())));
        }
        Ok((e, None))
    }

    fn selection(&self) -> (Place, Place) {
        (self.cursor.min(self.anchor), self.cursor.max(self.anchor))
    }
    fn has_selection(&self) -> bool {
        self.cursor != self.anchor
    }

    // A TAB in a file takes more than one column on the screen
    fn width_at(&self, c: u8, x: usize) -> usize {
        if c == b'\t' && self.kind == Kind::Ascii { TAB - x % TAB } else { 1 }
    }
    fn column(&self, p: Place) -> usize {
        self.text.lines[p.0][..p.1].iter().fold(0, |x, &c| x + self.width_at(c, x))
    }
    fn place(&self, line: usize, column: usize) -> Place {
        let mut x = 0;
        let i = self.text.lines[line].iter().position(|&c| {
            x += self.width_at(c, x);
            x > column
        });
        (line, i.unwrap_or(self.text.lines[line].len()))
    }

    fn go(&mut self, to: Place, selects: bool) {
        self.cursor = to;
        if !selects {
            self.anchor = to;
        }
        self.wanted = self.column(to);
    }
    fn go_line(&mut self, by: isize, selects: bool) {
        let wanted = self.wanted;
        let line = self.cursor.0.saturating_add_signed(by).min(self.text.lines.len() - 1);
        self.go(self.place(line, wanted), selects);
        self.wanted = wanted;
    }
    /// Nothing was done with it yet
    fn is_new(&self) -> bool {
        self.path.is_empty() && !self.text.is_changed() && self.text.lines.len() == 1 && self.text.lines[0].is_empty()
    }
    /// In place of the selection
    fn put(&mut self, what: &[u8]) {
        let (from, to) = self.selection();
        let end = self.text.replace(from, to, what, self.cursor);
        self.go(end, false);
    }
    fn remove(&mut self, to: Place) {
        if !self.has_selection() {
            self.anchor = to;
        }
        self.put(b"");
    }
    fn is_word(&self, p: Place) -> bool {
        self.text.lines[p.0].get(p.1).is_some_and(|&c| look(c, self.kind, false).0.is_ascii_alphanumeric())
    }
    fn word_left(&self, mut p: Place) -> Place {
        loop {
            p = self.text.before(p);
            if p == (0, 0) || self.is_word(p) && (p.1 == 0 || !self.is_word((p.0, p.1 - 1))) {
                return p;
            }
        }
    }
    fn word_right(&self, mut p: Place) -> Place {
        loop {
            p = self.text.after(p);
            if p == self.text.last() || self.is_word(p) && (p.1 == 0 || !self.is_word((p.0, p.1 - 1))) {
                return p;
            }
        }
    }

    fn new_line(&mut self) {
        let mut new = vec![self.text.end];
        let (from, to) = self.selection();
        let line = &self.text.lines[from.0];
        if self.kind != Kind::Basic {
            new.extend(line[..from.1].iter().take_while(|c| **c == b' ' || **c == b'\t' && self.kind == Kind::Ascii));
        } else if from.1 > 0
            && to.1 == self.text.lines[to.0].len()
            && let Some(n) = number_of(line)
        {
            // The next line's number: 10 more, or less if there is less room
            let next = self.text.lines[to.0 + 1..].iter().find_map(|l| number_of(l)).unwrap_or(64000);
            let step = if next > n + 10 { 10 } else { next.saturating_sub(n) / 2 };
            if step > 0 && n + step < 64000 {
                new.extend(format!("{} ", n + step).bytes());
            }
        }
        self.put(&new);
    }
    /// TAB with lines selected: all of them to the right, or to the left
    fn indent(&mut self, right: bool) {
        let (from, to) = self.selection();
        let last = if to.1 == 0 && to.0 > from.0 { to.0 - 1 } else { to.0 };
        let length = self.text.lines[from.0].len();
        self.text.begin();
        for i in from.0..=last {
            if right && !self.text.lines[i].is_empty() {
                self.text.replace((i, 0), (i, 0), &[b' '; TAB], self.cursor);
            } else if !right {
                let n = self.text.lines[i].iter().take(TAB).take_while(|c| **c == b' ').count();
                self.text.replace((i, 0), (i, n), b"", self.cursor);
            }
        }
        let selected = self.has_selection();
        self.text.finish();
        if selected {
            (self.anchor, self.cursor) = ((from.0, 0), self.text.limit((last + 1, 0)));
        } else {
            // SHIFT+TAB in a line: nothing is selected, or the next letter would replace the line
            self.go((from.0, from.1 - (length - self.text.lines[from.0].len()).min(from.1)), false);
        }
    }

    /// Whether it was one of ours
    fn key(&mut self, key: i32, page: isize, overwrites: bool) -> bool {
        if let 0x20..=0x7e | 0xa0..=0xdf = key {
            if let Some(c) = typed(key as u8, self.kind) {
                if overwrites && !self.has_selection() && self.cursor.1 < self.text.lines[self.cursor.0].len() {
                    self.anchor.1 += 1; // as if the old one was selected
                }
                self.put(&[c]);
            }
            return true;
        }
        let selects = key & SHIFT != 0;
        let at = self.cursor;
        let (first, last) = self.selection();
        let leaves = self.has_selection() && !selects;
        const LINE_START: i32 = LEFT | MEGA;
        const LINE_END: i32 = RIGHT | MEGA;
        const WORD_LEFT: i32 = LEFT | CTRL;
        const WORD_RIGHT: i32 = RIGHT | CTRL;
        const PAGE_UP: i32 = UP | CTRL;
        const PAGE_DOWN: i32 = DOWN | CTRL;
        const START: i32 = UP | MEGA;
        const END: i32 = DOWN | MEGA;
        match key & !SHIFT {
            LEFT => self.go(if leaves { first } else { self.text.before(at) }, selects),
            RIGHT => self.go(if leaves { last } else { self.text.after(at) }, selects),
            WORD_LEFT => self.go(self.word_left(at), selects),
            WORD_RIGHT => self.go(self.word_right(at), selects),
            UP => self.go_line(-1, selects),
            DOWN => self.go_line(1, selects),
            PAGE_UP => self.go_line(-page, selects),
            PAGE_DOWN => self.go_line(page, selects),
            HOME => {
                // First to the first character that isn't a space
                let n = self.text.lines[at.0].iter().take_while(|c| **c == b' ').count();
                self.go((at.0, if at.1 == n { 0 } else { n }), selects)
            }
            LINE_START => self.go((at.0, 0), selects),
            LINE_END | 5 => self.go((at.0, self.text.lines[at.0].len()), selects),
            START | CLEAR => self.go((0, 0), selects),
            END => self.go(self.text.last(), selects),
            10 | 13 => self.new_line(),
            9 if first.0 != last.0 => self.indent(true),
            9 => self.put(&[b' '; TAB][..TAB - self.column(first) % TAB]),
            0x10f => self.indent(false),
            8 => self.remove(self.text.before(at)),
            INSERT | 4 => self.remove(self.text.after(at)),
            _ => return false,
        }
        true
    }

    /// Source texts: the comments and strings over several lines, up to line `end`. True if lines behind the changed one look different now
    fn find_comments(&mut self, end: usize) -> bool {
        if !self.path.is_empty() {
            self.language = if self.kind == Kind::Basic { Language::None } else { language(&self.path) };
        }
        let changed = std::mem::replace(&mut self.text.changed, usize::MAX);
        if self.language == Language::None {
            self.comments.clear();
            return false;
        }
        let old = self.comments.split_off(self.comments.len().min(changed.saturating_add(1)));
        let from = self.comments.len();
        if from == 0 {
            self.comments.push(0);
        }
        for i in self.comments.len()..end.min(self.text.lines.len()) {
            let next = code::parts(self.language, &self.ascii(i - 1), self.comments[i - 1], &mut |_, _, _| {});
            self.comments.push(next);
        }
        old.iter().zip(&self.comments[from..]).any(|(a, b)| a != b)
    }
    /// A line's letters, if it's PETSCII, too
    fn ascii(&self, line: usize) -> Cow<'_, [u8]> {
        let line = &self.text.lines[line];
        if self.kind == Kind::Ascii { line.into() } else { line.iter().map(|&c| look(c, self.kind, false).0).collect::<Vec<_>>().into() }
    }

    fn draw(&self, line: &mut Line) {
        if !self.message.is_empty() && line.number == line.height - 1 {
            const MESSAGE: u8 = tui::colors(WHITE, RED);
            line.fill(0, line.width, ' ', MESSAGE);
            line.bytes(1, self.message.as_bytes(), MESSAGE);
            return;
        }
        let i = (line.position + line.number) as usize;
        let width = (line.width as usize).min(WIDTH);
        let Some(text) = self.text.lines.get(i) else {
            return line.fill(0, line.width, ' ', TEXT);
        };
        let (mut chars, mut looks) = ([b' '; WIDTH], [TEXT; WIDTH]);
        // Of the bytes that can be seen; BASIC's lines have one column for each
        if self.kind == Kind::Basic {
            self.words.parts(text, |from, to, class| {
                let c = match class {
                    Class::Plain => return,
                    Class::Word => WORD,
                    Class::Text => STRING,
                    Class::Number => NUMBER,
                    Class::Remark => REMARK,
                };
                let (from, to) = (from.max(self.left), to.min(self.left + width));
                if from < to {
                    looks[from - self.left..to - self.left].fill(c);
                }
            });
        }
        let mut source = Vec::new();
        if self.language != Language::None {
            source.resize(text.len(), TEXT);
            code::parts(self.language, &self.ascii(i), self.comments.get(i).copied().unwrap_or(0), &mut |from, to, part| {
                source[from..to].fill(match part {
                    Part::Instruction => WORD,
                    Part::Directive => DIRECTIVE,
                    Part::Label => LABEL,
                    Part::Number => NUMBER,
                    Part::Text => STRING,
                    Part::Remark => REMARK,
                })
            });
        }
        let (first, last) = self.selection();
        let wrong = match &self.error {
            Some((line, from, to, was)) if *line == i && was == text => *from..*to,
            _ => 0..0,
        };
        let mut x = 0;
        for (n, &c) in text.iter().enumerate() {
            let next = x + self.width_at(c, x);
            if x >= self.left + width {
                break;
            }
            let selected = first <= (i, n) && (i, n) < last;
            for x in x.max(self.left)..next.min(self.left + width) {
                let at = x - self.left;
                if self.language != Language::None {
                    looks[at] = source[n];
                }
                if c != b'\t' || self.kind != Kind::Ascii {
                    let (b, is_code) = look(c, self.kind, self.graphics);
                    chars[at] = b;
                    if is_code {
                        looks[at] = CODE;
                    }
                }
                if wrong.contains(&n) {
                    looks[at] = WRONG;
                }
                if selected {
                    looks[at] = SELECTED;
                }
            }
            x = next;
        }
        if first <= (i, text.len()) && (i, text.len()) < last && (self.left..self.left + width).contains(&x) {
            looks[x - self.left] = SELECTED; // the end of the line, too
        }
        let mut from = 0;
        while from < width {
            let n = looks[from..width].iter().take_while(|c| **c == looks[from]).count();
            line.bytes(from as i32, &chars[from..from + n], looks[from]);
            from += n;
        }
    }

    fn title(&self) -> &str {
        if self.path.is_empty() { "Untitled" } else { &self.path }
    }
    fn note(&self, overwrites: bool) -> String {
        let kind = match self.kind {
            Kind::Ascii if self.crlf => "ASCII, CR LF",
            Kind::Ascii => "ASCII",
            Kind::Petscii => "PETSCII",
            Kind::Basic if self.listing != Listing::No => "BASIC 65 as text",
            Kind::Basic if self.words.address == BASIC_65 => "BASIC 65",
            Kind::Basic => "BASIC 2",
        };
        let letters = match self.kind {
            Kind::Ascii => "",
            _ if self.graphics => ", upper/graphics",
            _ => ", lower/upper",
        };
        format!("{}{}:{}  {kind}{letters}{}{}", if self.text.is_changed() { "* " } else { "" }, self.cursor.0 + 1, self.column(self.cursor) + 1, self.language.name(), if overwrites { "  Overwrite" } else { "" })
    }
}

fn typed_text(text: &str, kind: Kind) -> Vec<u8> {
    text.bytes().filter_map(|c| typed(c, kind)).collect()
}

/// What decides how much has to be drawn again
#[derive(Clone, Copy, PartialEq)]
struct Shown {
    top: i32,
    left: usize,
    count: i32,
    cursor: Place,
    anchor: Place,
}

/// A text and its window
struct Document {
    shown: Option<Shown>, // None: all is drawn
    window: Window,
    editor: Rc<RefCell<Editor>>,
}
impl Document {
    fn new(editor: Editor, [x, y, width, height]: [i16; 4]) -> Document {
        let editor = Rc::new(RefCell::new(editor));
        let shown = editor.clone();
        let mut window = Window::new(x, y, width, height, "", move |line| shown.borrow().draw(line));
        window.set_flat(true); // a shadow would lie on the text of the window beside it
        window.set_positions(0, 1);
        Document { shown: None, window, editor }
    }
}
const MOST: usize = 10;
/// What the file for the way back from BASIC begins with (behind F9's old text); another one: it's from another version of us
const SESSION: usize = 0x3357_4445;

impl Document {
    fn write(&self, w: &mut Writer) {
        let e = self.editor.borrow();
        w.bytes(e.path.as_bytes());
        w.number(KINDS_IN_FILE.iter().position(|k| *k == e.kind).unwrap_or(0));
        w.number(e.words.address as usize);
        w.place(e.cursor);
        w.place(e.anchor);
        [e.wanted, e.left, self.window.position() as usize, e.graphics as usize, e.crlf as usize, LISTINGS.iter().position(|l| *l == e.listing).unwrap_or(0)].into_iter().for_each(|n| w.number(n));
        self.window.place().into_iter().for_each(|n| w.number(n as u16 as usize));
        e.text.write(w);
    }
    fn read(r: &mut Reader) -> Option<Document> {
        let path = r.string()?;
        let kind = *KINDS_IN_FILE.get(r.number()?)?;
        let mut e = Editor::new(kind, path);
        let address = r.number()? as u16;
        if address != e.words.address {
            e.words = Words::new(address);
        }
        (e.cursor, e.anchor) = (r.place()?, r.place()?);
        (e.wanted, e.left) = (r.number()?, r.number()?);
        let top = r.number()?;
        e.graphics = r.number()? != 0;
        e.crlf = r.number()? != 0;
        e.listing = *LISTINGS.get(r.number()?)?;
        let mut place = [0; 4];
        for n in &mut place {
            *n = r.number()? as i16;
        }
        e.text = Text::read(r, end_of_line(kind))?;
        if !e.path.is_empty() && !e.text.is_changed() {
            e.look_at_file();
        }
        let count = e.text.lines.len() as i32;
        let mut d = Document::new(e, place);
        d.window.set_positions(top as i32, count);
        Some(d)
    }
}
impl Editor {
    /// Someone else can have changed it, maybe with DSAVE
    fn look_at_file(&mut self) {
        if file::save(&self.text.lines, self.kind, self.crlf, &self.words, self.listing).ok() == fs::read(&self.path).ok() {
            return;
        }
        if let Ok((new, None)) = Editor::load(&self.path) {
            let old = std::mem::replace(self, new);
            self.cursor = self.text.limit(old.cursor);
            self.anchor = self.cursor;
            self.graphics = old.graphics;
            self.message = "The file has changed since F9: this is the new one.".into();
        } else {
            self.text.set_unsaved();
            self.message = "The file isn't there any more, or can't be read: this is the text before F9.".into();
        }
    }
}

/// With the drive and the folder; empty stays empty
fn full_path(path: &str) -> String {
    if path.is_empty() {
        return String::new();
    }
    let (unit, name) = path.split_once(':').map_or((basic::default_unit() as u32, path), |(u, n)| (u.parse().unwrap_or(0), n));
    match unit {
        12 | 13 if name.starts_with('/') => format!("13:{name}"),
        12 | 13 => std::env::current_dir().map_or_else(|_| path.into(), |d| d.join(name).to_string_lossy().into_owned()),
        _ => format!("{unit}:{name}"),
    }
}

struct App {
    tui: Tui,
    front: Document,
    others: Vec<Document>, // behind it, the last one is the next
    clipboard: (Kind, Vec<Vec<u8>>, bool), // bool: from a text shown with graphics
    find: String,
    with: String,
    exact: bool,
    switches: Switches,
    is_closed: bool, // no text: only the menu
    old_key: Vec<u8>, // F9 in BASIC, if it is ours now
}

/// F9 in BASIC, after it has run a program for us. The space is for a program that waits for a key with GET at its end: it gets only that
const BACK: &[u8] = b" !EDIT --BACK\r";
const KINDS_IN_FILE: [Kind; 3] = [Kind::Ascii, Kind::Petscii, Kind::Basic];

/// Beside the other programs' files: in CFG, next to the folder of the program, or in that
fn session_path() -> std::io::Result<String> {
    let program = std::env::current_exe()?;
    let folder = program.parent().unwrap_or("13:/".as_ref());
    let cfg = folder.with_file_name("CFG");
    Ok(if cfg.is_dir() { cfg } else { folder.into() }.join("EDIT.F9").to_string_lossy().into_owned())
}

/// With a check mark in the menu
#[derive(Clone)]
struct Switches {
    overwrites: Rc<Cell<bool>>,
    graphics: Rc<Cell<bool>>, // the editor's
    small: Rc<Cell<bool>>,
    overscan: Rc<Cell<bool>>, // no borders
    // For gray items: what isn't there
    no_text: Rc<Cell<bool>>,
    no_next: Rc<Cell<bool>>, // only one window
    no_find: Rc<Cell<bool>>, // nothing was searched for
    no_graphics: Rc<Cell<bool>>, // ASCII
    no_basic: Rc<Cell<bool>>,
    no_basic_65: Rc<Cell<bool>>,
}
impl Switches {
    fn lines(&self) -> i32 {
        (if self.overscan.get() { 35 } else { 25 }) << self.small.get() as i32
    }
}

pub fn run(path: Option<String>) {
    let mut path = path.unwrap_or_default();
    let comes_back = path.eq_ignore_ascii_case("--back");
    let mut session = Vec::new();
    // F9 in BASIC is the user's again, also if they started us without it
    if comes_back || basic::key(9) == BACK {
        session = session_path().and_then(fs::read).unwrap_or_default();
        if let Some(old) = Reader(&session).bytes() {
            basic::set_key(9, &old);
        }
    }
    if comes_back {
        path.clear();
    }
    let (editor, problem) = open(path);
    // As Turbo Lua starts
    let switches = Switches { overwrites: Rc::default(), graphics: Rc::default(), small: Rc::default(), overscan: Rc::new(Cell::new(true)), no_text: Rc::default(), no_next: Rc::default(), no_find: Rc::default(), no_graphics: Rc::default(), no_basic: Rc::default(), no_basic_65: Rc::default() };
    let mut tui = Tui::open(switches.lines());
    set_menu(&mut tui, &switches);
    let front = Document::new(editor, [0, 1, WIDTH as i16, tui.height() as i16 - 2]);
    let mut app = App { tui, front, others: vec![], clipboard: (Kind::Ascii, vec![vec![]], false), find: String::new(), with: String::new(), exact: false, switches, is_closed: false, old_key: basic::key(9) };
    if comes_back && app.come_back(&session).is_none() {
        app.front.editor.borrow_mut().message = "There is nothing to go back to.".into();
    }
    app.show(true);
    app.front.window.show(&mut app.tui);
    if let Some(p) = problem {
        app.tui.message("Open", &p, "~O~K");
    }
    while app.step() {}
}

/// A file, or a new one with that name
fn open(path: String) -> (Editor, Option<String>) {
    let new = Editor::new(kind_of_name(&path), path);
    if new.path.is_empty() || fs::metadata(&new.path).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound) {
        return (new, None);
    }
    match Editor::load(&new.path) {
        Ok(e) => e,
        Err(e) => (Editor::new(Kind::Ascii, String::new()), Some(format!("Not opened: {}\n{e}", new.path))),
    }
}

fn set_menu(tui: &mut Tui, switches: &Switches) {
    let item = |text, what: Do, key, name| Item::new(text, what as i32).key(key, name);
    let ctrl = |c: u8| (c - 64) as i32;
    let text = |i: Item| i.off(&switches.no_text);
    tui.set_menu(vec![
        ("~F~ile", vec![
            Item::new("~N~ew...", Do::New as i32),
            item("~O~pen...", Do::Open, f(3), "F3"),
            text(item("~S~ave", Do::Save, f(5), "F5")),
            text(Item::new("Save ~a~s...", Do::SaveAs as i32)),
            text(Item::new("~C~lose", Do::Close as i32)),
            Item::line(),
            item("E~x~it", Do::Quit, ALT + 'x' as i32, "ALT+X"),
        ]),
        ("~E~dit", vec![
            text(item("~U~ndo", Do::Undo, ctrl(b'Z'), "CTRL+Z")),
            text(item("~R~edo", Do::Redo, ctrl(b'Y'), "CTRL+Y")),
            Item::line(),
            text(item("Cu~t~", Do::Cut, ctrl(b'X'), "CTRL+X")),
            text(item("~C~opy", Do::Copy, ctrl(b'C'), "CTRL+C")),
            text(item("~P~aste", Do::Paste, ctrl(b'V'), "CTRL+V")),
            Item::line(),
            text(item("Select ~a~ll", Do::All, ctrl(b'A'), "CTRL+A")),
            Item::line(),
            item("~O~verwrite", Do::Overwrite, ctrl(b'O'), "CTRL+O").check(&switches.overwrites),
        ]),
        ("~S~earch", vec![
            text(item("~F~ind...", Do::Find, ctrl(b'F'), "CTRL+F")),
            item("Find ~n~ext", Do::Again, f(7), "F7").off(&switches.no_find),
            text(item("~R~eplace...", Do::Replace, ctrl(b'R'), "CTRL+R")),
            text(item("~G~o to line...", Do::GoTo, ctrl(b'G'), "CTRL+G")),
        ]),
        ("~T~ext", vec![
            text(Item::new("~K~ind...", Do::Kind as i32)),
            Item::new("~R~enumber BASIC...", Do::Renumber as i32).off(&switches.no_basic),
            item("Capitals and ~g~raphics", Do::Graphics, ctrl(b'U'), "CTRL+U").check(&switches.graphics).off(&switches.no_graphics),
        ]),
        ("~R~un", vec![item("~R~un in BASIC", Do::Run, f(9), "F9").off(&switches.no_basic_65)]),
        ("~W~indow", vec![
            item("~N~ext", Do::Next, f(6), "F6").off(&switches.no_next),
            Item::new("Side ~b~y side", Do::Tile as i32).off(&switches.no_text),
            Item::line(),
            Item::new("Small l~i~nes", Do::Small as i32).check(&switches.small),
            Item::new("~O~verscan", Do::Overscan as i32).check(&switches.overscan),
        ]),
        ("~H~elp", vec![item("~K~eys", Do::Keys, f(1), "F1")]),
    ]);
    tui.set_status(vec![
        Item::new("~F1~ Keys", Do::Keys as i32),
        Item::new("~F3~ Open", Do::Open as i32),
        text(Item::new("~F5~ Save", Do::Save as i32)),
        Item::new("~F6~ Next", Do::Next as i32).off(&switches.no_next),
        Item::new("~F7~ Find next", Do::Again as i32).off(&switches.no_find),
        Item::new("~F9~ Run", Do::Run as i32).off(&switches.no_basic_65),
        Item::new("~F10~ Menu", 0),
        Item::new("~ALT+X~ Exit", Do::Quit as i32),
    ]);
}

impl App {
    /// What the menu can't do with this text
    fn gray_items(&mut self) {
        let s = &self.switches;
        let e = self.front.editor.borrow();
        let closed = self.is_closed;
        s.no_graphics.set(closed || e.kind == Kind::Ascii);
        s.no_basic.set(closed || e.kind != Kind::Basic);
        let old = (s.no_next.replace(self.others.is_empty()), s.no_text.replace(closed), s.no_find.replace(closed || self.find.is_empty()), s.no_basic_65.replace(s.no_basic.get() || e.words.address != BASIC_65));
        if old != (s.no_next.get(), s.no_text.get(), s.no_find.get(), s.no_basic_65.get()) {
            self.tui.draw_status();
        }
    }

    /// Draws the window; `follows`: so that the cursor can be seen
    fn show(&mut self, follows: bool) {
        self.gray_items();
        if self.is_closed {
            return;
        }
        let mut e = self.front.editor.borrow_mut();
        self.switches.graphics.set(e.graphics);
        let (width, height) = self.front.window.size();
        let count = e.text.lines.len() as i32;
        let (line, x) = (e.cursor.0 as i32, e.column(e.cursor));
        let mut top = self.front.window.position();
        if follows {
            let seen = height - !e.message.is_empty() as i32; // the cursor isn't below the message
            top = top.clamp((line - seen + 1).max(0), line);
            let width = width as usize;
            if x < e.left || x >= e.left + width {
                e.left = if x < width { 0 } else { x - width * 3 / 4 };
            }
        }
        if e.find_comments((top + height) as usize) {
            self.front.shown = None;
        }
        self.front.window.set_positions(top, (count - height + 1).max(top + 1).max(1));
        self.front.window.set_title(e.title());
        self.front.window.set_note(&e.note(self.switches.overwrites.get()));
        self.front.window.set_cursor(x as i32 - e.left as i32, line - top);
        let new = Shown { top, left: e.left, count, cursor: e.cursor, anchor: e.anchor };
        drop(e);
        match self.front.shown.replace(new) {
            // Only the lines where the cursor and the selection were or are
            Some(old) if (old.top, old.left, old.count) == (top, new.left, count) => {
                let (from, to) = (old.cursor.0 as i32 - top, new.cursor.0 as i32 - top);
                if old.cursor != old.anchor || new.cursor != new.anchor {
                    let all = [from, to, old.anchor.0 as i32 - top, new.anchor.0 as i32 - top];
                    let first = all.into_iter().fold(from, i32::min).max(0);
                    let last = all.into_iter().fold(from, i32::max).min(height - 1);
                    self.front.window.draw_lines(first, last - first + 1);
                } else {
                    self.front.window.draw_lines(from, 1);
                    if from != to {
                        self.front.window.draw_lines(to, 1);
                    }
                }
                self.front.window.draw_lines(height, 1); // the note
            }
            _ => self.front.window.draw(),
        }
    }

    fn step(&mut self) -> bool {
        let event = self.tui.wait();
        // A click brings another window to the front
        if let Some(i) = self.tui.front().and_then(|w| self.others.iter().position(|d| d.window.id() == w)) {
            self.swap(i);
        }
        if !matches!(event, Event::Scroll(..) | Event::Release(..)) && !std::mem::take(&mut self.front.editor.borrow_mut().message).is_empty() {
            self.front.shown = None;
        }
        let mut follows = true;
        match event {
            Event::Command(c) => {
                self.front.shown = None;
                if let Some(c) = COMMANDS.iter().find(|d| **d as i32 == c)
                    && !self.command(*c)
                {
                    return false;
                }
            }
            Event::Resize(_) => self.front.shown = None,
            Event::Close(_) => _ = self.command(Do::Close),
            _ if self.is_closed => {}
            Event::Key(key) => {
                let page = self.front.window.size().1 as isize - 1;
                self.front.editor.borrow_mut().key(key, page, self.switches.overwrites.get());
            }
            Event::Press(_, x, y) | Event::Drag(_, x, y) => {
                let mut e = self.front.editor.borrow_mut();
                let line = (self.front.window.position() + y).clamp(0, e.text.lines.len() as i32 - 1) as usize;
                let to = e.place(line, (x + e.left as i32).max(0) as usize);
                let selects = matches!(event, Event::Drag(..)) || keys::modifiers() & 3 != 0;
                e.go(to, selects);
            }
            Event::DoublePress(..) => {
                let mut e = self.front.editor.borrow_mut();
                let (mut from, mut to) = (e.cursor, e.cursor);
                while from.1 > 0 && e.is_word((from.0, from.1 - 1)) {
                    from.1 -= 1;
                }
                while e.is_word(to) {
                    to.1 += 1;
                }
                e.go(from, false);
                e.go(to, true);
            }
            Event::Scroll(..) | Event::Release(..) => follows = false,
        }
        self.show(follows);
        true
    }

    /// False: the program ends
    fn command(&mut self, what: Do) -> bool {
        if self.is_closed && !matches!(what, Do::New | Do::Open | Do::Quit | Do::Keys | Do::Overwrite | Do::Small | Do::Overscan) {
            return true;
        }
        match what {
            Do::Close => {
                if !self.may_go() {
                } else if let Some(next) = self.others.pop() {
                    self.front = next; // (the old one's window goes with it)
                    self.front.shown = None;
                } else {
                    self.set(Editor::new(Kind::Ascii, String::new()));
                    self.front.window.hide();
                    self.is_closed = true;
                }
            }
            Do::New => {
                let mut kind = 0;
                let d = Dialog::new("New", 34, 8).label(2, 1, "Kind of text").choice(2, 2, 28, &KINDS, &mut kind);
                if d.button(2, 5, "~O~K", 1).button(12, 5, "~C~ancel", 2).run(&mut self.tui) == 1 && self.has_room() {
                    self.add(Editor::new(kind_at(kind), String::new()));
                }
            }
            Do::Open => {
                let mut path = self.folder();
                if self.has_room() && self.choose_file("Open", "~O~pen", &mut path) {
                    // Is it open already?
                    let full = full_path(&path);
                    let same = |d: &Document| full_path(&d.editor.borrow().path).eq_ignore_ascii_case(&full);
                    if !self.is_closed && same(&self.front) {
                        return true;
                    }
                    if let Some(i) = self.others.iter().position(same) {
                        self.bring(i);
                        return true;
                    }
                    let (e, problem) = open(path);
                    self.add(e);
                    if let Some(p) = problem {
                        self.show(true);
                        self.tui.message("Open", &p, "~O~K");
                    }
                }
            }
            Do::Save => _ = self.save(false),
            Do::SaveAs => _ = self.save(true),
            Do::Quit => return !self.may_quit(),
            Do::Next => {
                if !self.others.is_empty() {
                    self.bring(0);
                }
            }
            Do::Tile => self.tile(),
            Do::Run => return !self.run(),
            Do::Find => self.find_dialog(),
            Do::Again => self.find_next(),
            Do::Replace => self.replace_dialog(),
            Do::GoTo => self.go_to_line(),
            Do::Kind => self.choose_kind(),
            Do::Renumber => self.renumber(),
            Do::Keys => _ = self.tui.message("Keys", KEYS, "~O~K"),
            Do::Overwrite => self.switches.overwrites.set(!self.switches.overwrites.get()),
            Do::Small | Do::Overscan => {
                let switch = if what == Do::Small { &self.switches.small } else { &self.switches.overscan };
                switch.set(!switch.get());
                self.resize();
            }
            Do::Graphics if self.front.editor.borrow().kind == Kind::Ascii => {
                _ = self.tui.message("Graphics", "An ASCII text has no graphics characters.\nThis is for PETSCII and BASIC: Text, Kind.", "~O~K")
            }
            Do::Copy | Do::Cut => self.copy(what == Do::Cut),
            _ => {
                let mut e = self.front.editor.borrow_mut();
                match what {
                    Do::Undo | Do::Redo => {
                        if let Some(to) = if what == Do::Undo { e.text.undo() } else { e.text.redo() } {
                            e.go(to, false);
                        }
                    }
                    Do::Paste => {
                        // An empty text shows it as it was where it comes from
                        if self.clipboard.0 == Kind::Petscii && e.text.lines.len() == 1 && e.text.lines[0].is_empty() {
                            if e.kind == Kind::Ascii && e.path.is_empty() {
                                *e = Editor::new(Kind::Petscii, String::new());
                            }
                            if e.kind == Kind::Petscii {
                                e.graphics = self.clipboard.2;
                            }
                        }
                        let lines = change_kind(&self.clipboard.1, self.clipboard.0, e.kind);
                        if self.switches.overwrites.get() && !e.has_selection() {
                            let (at, old) = (e.selection().0, e.cursor);
                            let to = e.text.put_over(at, &lines, old);
                            e.go(to, false);
                        } else {
                            let end = [e.text.end];
                            e.put(&lines.join(&end[..]));
                        }
                    }
                    Do::All => {
                        e.go((0, 0), false);
                        let last = e.text.last();
                        e.go(last, true);
                    }
                    _ => e.graphics = !e.graphics,
                }
            }
        }
        true
    }

    /// The one in others[i] becomes the front one here; on the screen it is that already
    fn swap(&mut self, i: usize) {
        let next = self.others.remove(i);
        self.others.push(std::mem::replace(&mut self.front, next));
        self.front.shown = None;
    }
    fn bring(&mut self, i: usize) {
        self.swap(i);
        self.show(true);
        self.front.window.show(&mut self.tui);
    }
    fn has_room(&mut self) -> bool {
        let has = self.others.len() + 1 < MOST;
        if !has {
            self.tui.message("Open", "There are too many windows.", "~O~K");
        }
        has
    }
    /// In a window of its own, unless the one in front is still new
    fn add(&mut self, e: Editor) {
        if self.is_closed || self.front.editor.borrow().is_new() {
            return self.set(e);
        }
        // A bit to the right and below, so that the others can be seen
        let n = self.others.len() as i16 + 1;
        let (x, y) = (n * 2, 1 + n % 5);
        let new = Document::new(e, [x, y, self.tui.width() as i16 - x, self.tui.height() as i16 - 1 - y]);
        self.others.push(std::mem::replace(&mut self.front, new));
        self.show(true);
        self.front.window.show(&mut self.tui);
    }
    /// All windows after a change of their places
    fn show_all(&mut self) {
        // Each one is the front one once, and then all are in their old order
        for _ in 0..=self.others.len() {
            if !self.others.is_empty() {
                self.swap(0);
            }
            self.front.shown = None;
            self.show(true);
            if !self.is_closed {
                self.front.window.show(&mut self.tui);
            }
        }
    }
    /// Beside and below each other: two columns, and the last one gets both if it is alone there
    fn tile(&mut self) {
        let (width, height, count) = (self.tui.width() as i16, self.tui.height() as i16 - 2, self.others.len() + 1);
        let rows = count.div_ceil(2) as i16;
        for (i, d) in std::iter::once(&mut self.front).chain(self.others.iter_mut().rev()).enumerate() {
            let (column, row) = (i as i16 % 2, i as i16 / 2);
            let (top, bottom) = (height * row / rows, height * (row + 1) / rows);
            let is_wide = i + 1 == count && column == 0;
            d.window.set_place(column * width / 2, 1 + top, if is_wide { width } else { width / 2 }, bottom - top);
        }
        self.show_all();
    }
    fn resize(&mut self) {
        let size = |t: &Tui| (t.width(), t.height() - 2);
        let old = size(&self.tui);
        self.tui.set_size(if self.switches.overscan.get() { WIDTH as i32 } else { 80 }, self.switches.lines());
        let new = size(&self.tui);
        for d in self.others.iter_mut().chain([&mut self.front]) {
            let [x, y, width, height] = d.window.place().map(i32::from);
            let (fit_x, fit_y) = (|x: i32| (x * new.0 / old.0) as i16, |y: i32| (y * new.1 / old.1) as i16);
            let (x, right, y, bottom) = (fit_x(x), fit_x(x + width), fit_y(y - 1), fit_y(y - 1 + height));
            d.window.set_place(x, y + 1, (right - x).max(16), (bottom - y).max(4));
        }
        self.show_all();
    }
    fn set(&mut self, e: Editor) {
        *self.front.editor.borrow_mut() = e;
        self.front.shown = None;
        self.front.window.set_positions(0, 1);
        if std::mem::take(&mut self.is_closed) {
            self.show(true); // its title, before it is drawn
            self.front.window.show(&mut self.tui);
        }
    }
    /// Where to begin with a file dialog
    fn folder(&self) -> String {
        let e = self.front.editor.borrow();
        let n = e.path.rfind([':', '/']).map_or(0, |i| i + 1);
        e.path[..n].into()
    }
    fn may_quit(&mut self) -> bool {
        let changed: Vec<_> = self.others.iter().chain([&self.front]).rev().filter(|d| d.editor.borrow().text.is_changed()).map(|d| d.window.id()).collect();
        for w in changed {
            if let Some(i) = self.others.iter().position(|d| d.window.id() == w) {
                self.bring(i);
            }
            if !self.may_go() {
                return false;
            }
        }
        true
    }
    /// Saves changes, if the user wants that. False: they want to stay
    fn may_go(&mut self) -> bool {
        let question = {
            let e = self.front.editor.borrow();
            if !e.text.is_changed() {
                return true;
            }
            format!("Save the changes in {}?", e.title())
        };
        match self.tui.message("Not saved", &question, "~Y~es|~N~o|~C~ancel") {
            1 => self.save(false),
            2 => true,
            _ => false,
        }
    }
    fn choose_file(&mut self, title: &str, button: &str, path: &mut String) -> bool {
        let before = internal_units();
        let chosen = self.tui.choose_file(title, button, path, &[]);
        // Our texts stay in the drive where they were
        for d in self.others.iter().chain([&self.front]) {
            follow_units(&mut d.editor.borrow_mut().path, before);
        }
        self.show(false);
        chosen
    }

    fn save(&mut self, asks: bool) -> bool {
        let mut path = self.front.editor.borrow().path.clone();
        if (asks || path.is_empty()) && !self.choose_file("Save as", "~S~ave", &mut path) {
            return false;
        }
        let mut e = self.front.editor.borrow_mut();
        if file::ends_with(&path, ".prg") {
            e.listing = Listing::No;
        }
        let problem = match file::save(&e.text.lines, e.kind, e.crlf, &e.words, e.listing) {
            // ",p": on a disk, BASIC loads only files of the type PRG. On the card it means nothing
            Ok(bytes) => fs::write(if e.kind == Kind::Basic && e.listing == Listing::No && !path.contains(',') { format!("{path},p") } else { path.clone() }, bytes).err().map(|p| format!("{path}: {p}")),
            Err((line, problem)) => {
                let end = (line, e.text.lines[line].len());
                e.go(end, false);
                // (the text's line, if BASIC's number is what's wrong)
                Some(match number_of(&e.text.lines[line]) {
                    Some(n) => format!("{n}: {problem}"),
                    None => format!("Line {} of the text: {problem}", line + 1),
                })
            }
        };
        if problem.is_none() {
            e.path = path;
            e.text.set_saved();
        }
        drop(e);
        self.front.shown = None; // the title; the dialog's end has drawn the window with the old one
        if let Some(p) = problem {
            self.show(true);
            self.tui.message("Not saved", &p, "~O~K");
            return false;
        }
        true
    }

    /// Saves the program and all about the text, then BASIC starts it, and F9 there comes back. False: we stay
    fn run(&mut self) -> bool {
        let problem = {
            let e = self.front.editor.borrow();
            if e.kind != Kind::Basic || e.words.address != BASIC_65 {
                "F9 runs programs for BASIC 65 only."
            } else if !basic::has_wedge() {
                "This needs m65wedge, for the way back:\npress F14 in BASIC, then start the editor again."
            } else {
                ""
            }
        };
        if !problem.is_empty() {
            self.tui.message("Run", problem, "~O~K");
            return false;
        }
        if (self.front.editor.borrow().path.is_empty() || self.front.editor.borrow().text.is_changed()) && !self.save(false) {
            return false;
        }
        match self.prepare() {
            Ok(()) => true,
            Err(p) => {
                self.show(true);
                self.tui.message("Not started", &p, "~O~K");
                false
            }
        }
    }
    fn prepare(&mut self) -> Result<(), String> {
        // The program can change the folder
        for d in self.others.iter().chain([&self.front]) {
            let e = &mut *d.editor.borrow_mut();
            e.path = full_path(&e.path);
        }
        let e = self.front.editor.borrow();
        let line = if e.listing == Listing::No {
            file::run_line(&e.path)?
        } else {
            // BASIC gets a program, the file stays a text
            let program = e.words.tokenize(&e.text.lines).map_err(|(line, p)| format!("Line {} of the text: {p}", line + 1))?;
            let path = session_path().map_err(|p| p.to_string())?.replace("EDIT.F9", "EDIT.RUN");
            fs::write(&path, program).map_err(|p| format!("{path}: {p}"))?;
            file::run_line(&path)?
        };
        let mut w = Writer(Vec::new());
        let old_key = basic::key(9);
        w.bytes(if old_key == BACK { &self.old_key } else { &old_key });
        w.number(SESSION);
        let s = &self.switches;
        [self.exact, s.overwrites.get(), s.small.get(), s.overscan.get()].into_iter().for_each(|b| w.number(b as usize));
        [&self.find, &self.with].into_iter().for_each(|t| w.bytes(t.as_bytes()));
        w.number(KINDS_IN_FILE.iter().position(|k| *k == self.clipboard.0).unwrap_or(0));
        w.all(&self.clipboard.1);
        w.number(self.clipboard.2 as usize);
        w.number(self.others.len() + 1);
        self.others.iter().chain([&self.front]).for_each(|d| d.write(&mut w));
        let path = session_path().map_err(|p| p.to_string())?;
        fs::write(&path, w.0).map_err(|p| format!("{path}: {p}"))?;
        if !basic::set_key(9, BACK) || !basic::type_after(&line) {
            basic::set_key(9, &old_key);
            return Err("The name is too long for BASIC's function keys.".into());
        }
        Ok(())
    }
    /// After F9 in BASIC: all as it was, or the cursor at the error that stopped the program
    fn come_back(&mut self, file: &[u8]) -> Option<()> {
        let mut r = Reader(file);
        r.bytes()?;
        if r.number()? != SESSION {
            return None;
        }
        self.exact = r.number()? != 0;
        let s = &self.switches;
        for switch in [&s.overwrites, &s.small, &s.overscan] {
            switch.set(r.number()? != 0);
        }
        (self.find, self.with) = (r.string()?, r.string()?);
        self.clipboard = (*KINDS_IN_FILE.get(r.number()?)?, r.all()?, r.number()? != 0);
        self.resize();
        let mut all = (0..r.number()?).map(|_| Document::read(&mut r)).collect::<Option<Vec<_>>>()?;
        self.front = all.pop()?;
        for d in all {
            let front = std::mem::replace(&mut self.front, d);
            self.show(true);
            self.front.window.show(&mut self.tui);
            self.others.push(std::mem::replace(&mut self.front, front));
        }
        self.stopped_at();
        Some(())
    }
    /// The error that stopped the program
    fn stopped_at(&mut self) {
        let mut e = self.front.editor.borrow_mut();
        let ran = if e.listing == Listing::No { fs::read(&e.path).unwrap_or_default() } else { e.words.tokenize(&e.text.lines).unwrap_or_default() };
        // 30: the stop key
        if let Some(p) = basic::last_error().filter(|p| p.number != 30) {
            if let Some((line, from, to)) = crate::basic::statement_at(&ran, p.statement, &e.text.lines) {
                let number = number_of(&e.text.lines[line]).unwrap_or(0);
                e.message = format!("{number}: {} ERROR", error_name(p.number));
                e.error = Some((line, from, to, e.text.lines[line].clone()));
                e.go((line, to), false);
            }
        }
    }

    fn copy(&mut self, cuts: bool) {
        let mut e = self.front.editor.borrow_mut();
        let (from, mut to) = e.selection();
        if !e.has_selection() {
            // The character at the cursor
            if to.1 == e.text.lines[to.0].len() {
                return;
            }
            to.1 += 1;
        }
        let end = e.text.end;
        self.clipboard = (e.kind, e.text.copy(from, to).split(|&c| c == end).map(<[u8]>::to_vec).collect(), e.graphics);
        if cuts {
            e.remove(to);
        }
    }

    fn find_dialog(&mut self) {
        let d = Dialog::new("Find", 44, 9).label(2, 1, "Text").input(2, 2, 38, &mut self.find).checkbox(2, 4, "~S~mall and capital letters matter", &mut self.exact);
        if d.button(2, 6, "~F~ind", 1).button(14, 6, "~C~ancel", 2).run(&mut self.tui) == 1 {
            self.find_next();
        }
    }
    fn find_next(&mut self) {
        let mut e = self.front.editor.borrow_mut();
        let what = typed_text(&self.find, e.kind);
        // From the end of the last one
        match e.text.find(&what, e.selection().1, !self.exact, e.kind) {
            Some(p) => {
                e.go(p, false);
                e.go((p.0, p.1 + what.len()), true);
            }
            None => {
                drop(e);
                if !self.find.is_empty() {
                    self.tui.message("Find", &format!("\"{}\" isn't in the text.", self.find), "~O~K");
                }
            }
        }
    }
    fn replace_dialog(&mut self) {
        let d = Dialog::new("Replace", 44, 12).label(2, 1, "Text").input(2, 2, 38, &mut self.find).label(2, 4, "New text").input(2, 5, 38, &mut self.with);
        let d = d.checkbox(2, 7, "~S~mall and capital letters matter", &mut self.exact);
        if d.button(2, 9, "~A~ll of them", 1).button(20, 9, "~C~ancel", 2).run(&mut self.tui) != 1 {
            return;
        }
        let mut count = 0;
        {
            let mut e = self.front.editor.borrow_mut();
            let (what, new) = (typed_text(&self.find, e.kind), typed_text(&self.with, e.kind));
            let cursor = e.cursor;
            let mut at = (0, 0);
            e.text.begin();
            while let Some(p) = e.text.find(&what, at, !self.exact, e.kind).filter(|p| *p >= at) {
                at = e.text.replace(p, (p.0, p.1 + what.len()), &new, cursor);
                count += 1;
            }
            e.text.finish();
            let to = e.text.limit(cursor);
            e.go(to, false);
        }
        self.show(true);
        self.tui.message("Replace", &format!("{count} replaced"), "~O~K");
    }
    fn go_to_line(&mut self) {
        let is_basic = self.front.editor.borrow().kind == Kind::Basic;
        let mut number = String::new();
        let d = Dialog::new("Go to line", 34, 7).label(2, 1, if is_basic { "BASIC's number" } else { "Number" }).input(2, 2, 10, &mut number);
        if d.button(2, 4, "~O~K", 1).button(12, 4, "~C~ancel", 2).run(&mut self.tui) != 1 {
            return;
        }
        if let Some(n) = number_of(number.trim().as_bytes()) {
            let mut e = self.front.editor.borrow_mut();
            let line = if is_basic { e.text.lines.iter().position(|l| number_of(l) >= Some(n)).unwrap_or(usize::MAX) } else { (n as usize).saturating_sub(1) };
            let line = line.min(e.text.lines.len() - 1);
            e.go((line, 0), false);
        }
    }
    /// The whole program, or the selected lines
    fn renumber(&mut self) {
        let (from, to, all) = {
            let e = self.front.editor.borrow();
            if e.kind != Kind::Basic {
                drop(e);
                self.tui.message("Renumber", "This isn't a BASIC program. Text, Kind makes one of it.", "~O~K");
                return;
            }
            let (from, to) = e.selection();
            let count = e.text.lines.len();
            // The last line only if something of it is selected; one line alone isn't meant
            let to = if to.1 > 0 { to.0 + 1 } else { to.0 };
            if to > from.0 + 1 { (from.0, to, to - from.0 >= count) } else { (0, count, true) }
        };
        let old = self.front.editor.borrow().text.lines[from..to].iter().find_map(|l| number_of(l.trim_ascii()));
        let mut first = if all { "10".into() } else { old.unwrap_or(10).to_string() };
        let mut step = String::from("10");
        let d = Dialog::new(if all { "Renumber" } else { "Renumber the selected lines" }, 38, 9).label(2, 1, "First number").input(18, 1, 8, &mut first);
        let d = d.label(2, 3, "Step").input(18, 3, 8, &mut step);
        if d.button(2, 6, "~O~K", 1).button(12, 6, "~C~ancel", 2).run(&mut self.tui) != 1 {
            return;
        }
        let number = |s: &str| s.trim().parse::<u32>().ok();
        let problem = match (number(&first), number(&step)) {
            (Some(first), Some(step)) if step > 0 => {
                let mut e = self.front.editor.borrow_mut();
                let e = &mut *e;
                match e.words.renumber(&e.text.lines, from, to, first, step) {
                    Ok(new) => {
                        let (line, last) = (e.cursor.0, e.text.last());
                        let new = new.join(&[e.text.end][..]);
                        e.text.replace((0, 0), last, &new, e.cursor);
                        e.go((line, 0), false);
                        return;
                    }
                    Err((n, problem)) => {
                        let line = &e.text.lines[n];
                        let where_ = number_of(line.trim_ascii()).map_or(format!("Line {} of the text", n + 1), |old| old.to_string());
                        let end = (n, line.len());
                        e.go(end, false);
                        format!("{where_}: {problem}")
                    }
                }
            }
            _ => "Two numbers, please, and a step of 1 or more".into(),
        };
        self.show(true);
        self.tui.message("Not renumbered", &problem, "~O~K");
    }
    fn choose_kind(&mut self) {
        let old = self.front.editor.borrow().kind;
        let mut kind = KINDS.len().min((0..3).position(|i| kind_at(i) == old).unwrap_or(0));
        let d = Dialog::new("Kind of text", 44, 9).label(2, 1, "The characters are converted.").choice(2, 3, 28, &KINDS, &mut kind);
        if d.button(2, 6, "~O~K", 1).button(12, 6, "~C~ancel", 2).run(&mut self.tui) != 1 || kind_at(kind) == old {
            return;
        }
        let mut e = self.front.editor.borrow_mut();
        let kind = kind_at(kind);
        // As a change that undo doesn't know: its bytes are of the old kind
        let lines = change_kind(&e.text.lines, old, kind);
        let mut new = Editor::new(kind, String::new());
        new.text = Text::new(lines, end_of_line(kind));
        new.text.set_unsaved();
        new.go(e.cursor, false);
        new.language = if kind == Kind::Basic { Language::None } else { e.language };
        *e = new;
    }
}

const KINDS: [&str; 3] = ["ASCII", "PETSCII", "BASIC program"];
fn kind_at(i: usize) -> Kind {
    [Kind::Ascii, Kind::Petscii, Kind::Basic][i]
}

const KEYS: &str = "Cursor keys   with SHIFT: select
 with CTRL    a word, a page
 with MEGA    start and end of the line, of the text
HOME          start of the line
DEL           SHIFT+DEL: the character at the cursor
TAB           moves selected lines, SHIFT+TAB: back
MEGA+letter   graphics, in PETSCII and BASIC
CTRL+U        capitals and graphics, or small letters
CTRL+C        copies the selection or the character at the cursor
CTRL+O        overwrite: letters and what is pasted replace
              those at the cursor
F6            the next window; one clipboard for all

BASIC: RETURN gives the next line number. {clr}, {rvon},
{$93}: control codes in strings, as m65.cat shows them.
F9 saves and runs the program. F9 in BASIC comes back here,\nto the place of the error if there was one.";
