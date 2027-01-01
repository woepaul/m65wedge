// SPDX-FileCopyrightText: 2026-2027 Paul David Wögerer
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//! Windows, menus and dialogs in the style of Turbo Pascal, for the keyboard and a mouse (`mega65/tui.h`).
//! "~" marks the letter that chooses something: "~F~ile".
//!
//! Windows draw themselves one line at a time, whenever something needs it: also in the middle of a call of this module. So data that
//! a window shows is best in an `Rc<RefCell<...>>` that nobody has borrowed for writing during such a call.
use alloc::{boxed::Box, ffi::CString, rc::Rc, string::String, vec::Vec};
use core::cell::Cell;
use core::ffi::{CStr, c_char, c_void};
use core::ptr::{null, null_mut};
#[cfg(not(feature = "runtime"))]
use core::sync::atomic::{AtomicPtr, Ordering::Relaxed};

/// Colors of a text. With a blue or black background all are possible, with others only black, white, red, blue and dark gray.
pub const fn colors(text: u32, background: u32) -> u8 {
    (text | background << 4) as u8
}
use crate::screen::color::*;
/// An underlined text on blue
pub const fn underlined(text: u32) -> u8 {
    colors(text, BROWN)
}
/// In a window
pub const TEXT: u8 = colors(YELLOW, BLUE);
/// In a dialog
pub const DIALOG_TEXT: u8 = colors(BLACK, LIGHT_GRAY);
/// The chosen line of a list in a window
pub const SELECTED: u8 = colors(BLUE, LIGHT_GRAY);

/// Added to a key's code: with ALT
pub const ALT: i32 = 0x1000;
/// Only with the cursor keys and such: the others have a character of their own
pub const SHIFT: i32 = 0x2000;
pub const CTRL: i32 = 0x4000;
pub const MEGA: i32 = 0x8000;
/// The code of F1 to F14, for menu items
pub const fn f(n: i32) -> i32 {
    0x1f0 + n
}

/// C's `short`: our C puts it at any address, Rust an `i16` only at even ones
#[repr(transparent)]
#[derive(Clone, Copy)]
struct Short([u8; 2]);
impl From<i16> for Short {
    fn from(n: i16) -> Short {
        Short(n.to_le_bytes())
    }
}
impl Short {
    fn get(self) -> i32 {
        i16::from_le_bytes(self.0) as i32
    }
}

#[repr(C)]
struct RawItem {
    text: *const c_char,
    key_text: *const c_char,
    key: i32,
    command: i32,
    is_on: *const bool,
    is_off: *const bool,
}
#[repr(C)]
struct RawMenu {
    text: *const c_char,
    items: *const RawItem,
    count: i32,
}
#[repr(C)]
struct RawWindow {
    x: Short,
    y: Short,
    width: Short,
    height: Short,
    title: *const c_char,
    draw: extern "C" fn(*mut RawWindow, i32),
    data: *mut c_void,
    cursor_x: Short,
    cursor_y: Short,
    note: *const c_char,
    position: i32,
    positions: i32,
    is_fixed: bool,
    is_passive: bool,
    is_popup: bool,
    is_flat: bool,
    is_black: bool,
    is_dialog: bool,
    old_x: Short,
    old_y: Short,
    old_width: Short,
    old_height: Short,
}
#[repr(C)]
struct RawEvent {
    kind: u8, // (an enum of our C has one byte if that is enough)
    key: i32,
    command: i32,
    x: i32,
    y: i32,
    buttons: u32,
    window: *mut RawWindow,
}
#[repr(C)]
struct RawControl {
    kind: u8, // (an enum of our C has one byte if that is enough)
    x: Short,
    y: Short,
    width: Short,
    height: Short,
    text: *const c_char,
    command: i32,
    buffer: *mut c_char,
    size: i32,
    value: *mut i32,
    count: i32,
    get_item: Option<extern "C" fn(i32) -> *const c_char>,
    changed: Option<extern "C" fn(*mut RawControl, i32)>,
    items: *const *const c_char,
    first: i32,
    is_off: bool,
}

// As tui.h's in our C (sizeof)
const _: () = assert!(size_of::<RawWindow>() == 52 && size_of::<RawControl>() == 56 && size_of::<RawEvent>() == 28 && size_of::<RawItem>() == 24);

unsafe extern "C" {
    fn tui_open(lines: i32);
    fn tui_width() -> i32;
    fn tui_height() -> i32;
    fn tui_set_width(columns: i32);
    fn tui_close();
    fn tui_set_menu(menus: *const RawMenu, count: i32);
    fn tui_set_status(items: *const RawItem, count: i32);
    fn tui_draw_status();
    fn tui_show(window: *mut RawWindow);
    fn tui_hide(window: *mut RawWindow);
    fn tui_draw();
    fn tui_draw_window(window: *mut RawWindow);
    fn tui_draw_lines(window: *mut RawWindow, first: i32, count: i32);
    fn tui_wait(event: *mut RawEvent);
    fn tui_poll(event: *mut RawEvent) -> bool;
    fn tui_fill(x: i32, count: i32, c: u8, colors: u8);
    fn tui_write(x: i32, text: *const u8, length: i32, colors: u8) -> i32;
    fn tui_dialog(title: *const c_char, width: i32, height: i32, controls: *mut RawControl, count: i32) -> i32;
    fn tui_message(title: *const c_char, text: *const c_char, buttons: *const c_char) -> i32;
    #[cfg(not(feature = "runtime"))]
    fn dos_internal_unit(drive: u8) -> u8;
    #[cfg(not(feature = "runtime"))]
    fn dos_default_unit() -> u8;
    fn dos_mount(unit: u8, image: *const c_char) -> i32;
    fn dos_unmount(unit: u8) -> i32;
    fn dos_set_internal_units(first: u8, second: u8);
    fn tui_front() -> *mut RawWindow;
    fn dos_drive_in_folder(unit: u8) -> bool;
    fn dos_drive_chdir(unit: u8, name: *const c_char) -> i32;
    fn dos_drive_kind(unit: u8, image: *mut c_char) -> *const c_char;
}

// A text with a 0 inside ends there
fn c(s: &str) -> CString {
    CString::new(s.split('\0').next().unwrap_or("")).unwrap_or_default()
}

/// An item of a menu, or of the line at the bottom
pub struct Item {
    text: Option<CString>,
    key_text: CString,
    key: i32,
    command: i32,
    is_on: Option<Rc<Cell<bool>>>,
    is_off: Option<Rc<Cell<bool>>>,
}

impl Item {
    /// `command` (more than 0) comes back as [`Event::Command`]
    pub fn new(text: &str, command: i32) -> Item {
        Item { text: Some(c(text)), key_text: CString::default(), key: 0, command, is_on: None, is_off: None }
    }
    /// A key that chooses it without the menu, and its name there: `.key(f(2), "F2")`
    pub fn key(mut self, key: i32, name: &str) -> Item {
        self.key = key;
        self.key_text = c(name);
        self
    }
    /// Has a check mark while `is_on` is true
    pub fn check(mut self, is_on: &Rc<Cell<bool>>) -> Item {
        self.is_on = Some(is_on.clone());
        self
    }
    /// Is gray while `is_off` is true: nothing chooses it, also not its key. If the line at the bottom shows such an item,
    /// call [`Tui::draw_status`] after a change.
    pub fn off(mut self, is_off: &Rc<Cell<bool>>) -> Item {
        self.is_off = Some(is_off.clone());
        self
    }
    /// A line between items
    pub fn line() -> Item {
        Item { text: None, key_text: CString::default(), key: 0, command: 0, is_on: None, is_off: None }
    }
    fn raw(&self) -> RawItem {
        let pointer = |b: &Option<Rc<Cell<bool>>>| b.as_ref().map_or(null(), |b| b.as_ptr() as *const bool);
        let key_text = if self.key_text.is_empty() { null() } else { self.key_text.as_ptr() };
        RawItem { text: self.text.as_ref().map_or(null(), |t| t.as_ptr()), key_text, key: self.key, command: self.command, is_on: pointer(&self.is_on), is_off: pointer(&self.is_off) }
    }
}

// What C points to while it is shown
#[derive(Default)]
struct Kept {
    texts: Vec<CString>,
    items: Vec<Vec<Item>>,
    raw_items: Vec<Vec<RawItem>>,
    menus: Vec<RawMenu>,
}

/// The open user interface; BASIC's screen comes back when it is dropped.
pub struct Tui {
    menu: Kept,
    status: Kept,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Event {
    /// The character or the code of `keyboard.h`, + [`ALT`] and so on
    Key(i32),
    Command(i32),
    /// The close button of the window in front
    Close(WindowId),
    Scroll(WindowId, i32),
    Resize(WindowId),
    /// In the content of the window; column and line
    Press(WindowId, i32, i32),
    DoublePress(WindowId, i32, i32),
    Drag(WindowId, i32, i32),
    Release(WindowId, i32, i32),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct WindowId(*const c_void);

impl Event {
    fn new(e: &RawEvent) -> Event {
        let w = WindowId(e.window as *const c_void);
        match e.kind {
            0 => Event::Key(e.key),
            1 => Event::Command(e.command),
            2 => Event::Close(w),
            3 => Event::Scroll(w, if e.window.is_null() { 0 } else { unsafe { (*e.window).position } }),
            4 => Event::Resize(w),
            5 => Event::Press(w, e.x, e.y),
            6 => Event::DoublePress(w, e.x, e.y),
            7 => Event::Drag(w, e.x, e.y),
            _ => Event::Release(w, e.x, e.y),
        }
    }
}

impl Tui {
    /// 25, 35, 50 or 70 lines of 90 characters
    pub fn open(lines: i32) -> Tui {
        unsafe { tui_open(lines) };
        Tui { menu: Kept::default(), status: Kept::default() }
    }
    pub fn width(&self) -> i32 {
        unsafe { tui_width() }
    }
    /// The screen's lines: with NTSC 25 or 50 at most
    pub fn height(&self) -> i32 {
        unsafe { tui_height() }
    }
    /// Another size: lines as for [`Tui::open`], and 90 columns, or 80 with borders at the sides. All windows are hidden then:
    /// give them their new places and show them again.
    pub fn set_size(&mut self, columns: i32, lines: i32) {
        unsafe {
            tui_close();
            tui_set_width(columns);
            tui_open(lines);
            tui_set_menu(self.menu.menus.as_ptr(), self.menu.menus.len() as i32);
            if let Some(items) = self.status.raw_items.first() {
                tui_set_status(items.as_ptr(), items.len() as i32);
            }
        }
    }
    pub fn set_menu(&mut self, menus: Vec<(&str, Vec<Item>)>) {
        let mut k = Kept::default();
        for (text, items) in menus {
            k.texts.push(c(text));
            k.raw_items.push(items.iter().map(Item::raw).collect());
            k.items.push(items);
        }
        k.menus = k.texts.iter().zip(&k.raw_items).map(|(t, i)| RawMenu { text: t.as_ptr(), items: i.as_ptr(), count: i.len() as i32 }).collect();
        unsafe { tui_set_menu(k.menus.as_ptr(), k.menus.len() as i32) };
        self.menu = k; // (now the old one can go)
    }
    /// The line at the bottom
    pub fn set_status(&mut self, items: Vec<Item>) {
        let raw: Vec<_> = items.iter().map(Item::raw).collect();
        unsafe { tui_set_status(raw.as_ptr(), raw.len() as i32) };
        self.status = Kept { items: alloc::vec![items], raw_items: alloc::vec![raw], ..Kept::default() };
    }
    pub fn draw(&mut self) {
        unsafe { tui_draw() }
    }
    /// The window that gets the keys; a click can change it
    pub fn front(&self) -> Option<WindowId> {
        let w = unsafe { tui_front() };
        (!w.is_null()).then_some(WindowId(w as *const c_void))
    }
    pub fn draw_status(&mut self) {
        unsafe { tui_draw_status() }
    }
    pub fn wait(&mut self) -> Event {
        let mut e = core::mem::MaybeUninit::<RawEvent>::zeroed();
        unsafe {
            tui_wait(e.as_mut_ptr());
            Event::new(e.assume_init_ref())
        }
    }
    pub fn poll(&mut self) -> Option<Event> {
        let mut e = core::mem::MaybeUninit::<RawEvent>::zeroed();
        unsafe { if tui_poll(e.as_mut_ptr()) { Some(Event::new(e.assume_init_ref())) } else { None } }
    }
    /// A text of some lines, with buttons such as "~Y~es|~N~o". The number of the button from 1, or 0 for ESC
    pub fn message(&mut self, title: &str, text: &str, buttons: &str) -> i32 {
        unsafe { tui_message(c(title).as_ptr(), c(text).as_ptr(), c(buttons).as_ptr()) }
    }
}

/// The SD card's unit
#[cfg(not(feature = "runtime"))]
const CARD: u8 = 13;
// The button in choose_file's dialog
const MOUNT_AT: usize = 10;

#[cfg(not(feature = "runtime"))]
/// The numbers of the MEGA65's own two drives: 8 and 9, if nobody changed them. The user can do it in `choose_file`: then "8:NAME" is
/// a file of another drive, see `follow_units`.
pub fn internal_units() -> [u8; 2] {
    unsafe { [dos_internal_unit(0), dos_internal_unit(1)] }
}
#[cfg(not(feature = "runtime"))]
/// The name of a file, after the numbers of the internal drives have changed: `before` is `internal_units` from then
pub fn follow_units(path: &mut String, before: [u8; 2]) {
    let (unit, name) = match path.split_once(':') {
        Some((unit, name)) => (unit.parse().unwrap_or(0), name),
        None => (unsafe { dos_default_unit() }, path.as_str()),
    };
    if let Some(i) = before.iter().position(|&b| b == unit)
        && before != internal_units()
        && !name.is_empty()
    {
        *path = alloc::format!("{}:{name}", internal_units()[i]);
    }
}

#[cfg(not(feature = "runtime"))]
impl Tui {
    /// Lets the user choose a file on the SD card or a drive, to open or to save (`button`), and walk through the folders. `path` is where it starts: a folder
    /// that ends with ":" or "/" ("13:" is the one the program was started in), or a file whose name is proposed. With `endings`
    /// such as `&[".txt"]` only those files are listed; every name can be typed. False: cancelled, `path` stays.
    pub fn choose_file(&mut self, title: &str, button: &str, path: &mut String, endings: &[&str]) -> bool {
        let start = path.rfind([':', '/']).map_or(0, |i| i + 1);
        let (folder, mut name) = (String::from(&path[..start]), String::from(&path[start..]));
        // The drives to choose from: 8 to 11, the card, and that of the path if it is another
        let mut units: Vec<u8> = (8..=11).chain([CARD]).collect();
        let unit = match folder.split_once(':').and_then(|(n, _)| n.parse().ok()).unwrap_or_else(|| unsafe { dos_default_unit() }) {
            12 => CARD, // the same
            u => u,
        };
        if !units.contains(&unit) {
            units.push(unit);
        }
        let mut drive = units.iter().position(|&u| u == unit).unwrap_or(0);
        let mut list = Listing { folder, endings, units, is_saving: !name.is_empty(), ..Default::default() };
        list.read();
        list.name_drives();
        // The MEGA65's own drives as 10 and 11, so that external ones can be 8 and 9
        let mut away = internal_units() == [10, 11];
        loop {
            let (mut chosen, at) = (0, drive as i32);
            let mut d = Dialog::new(title, 50, 17).label(2, 1, "Name").input(2, 2, 30, &mut name).label(2, 4, "").list(2, 5, 30, 11, &[""; 0], &mut chosen);
            // An item that is chosen goes into the name.
            (d.controls[3].buffer, d.controls[3].size) = (d.controls[1].buffer, d.controls[1].size);
            let mut d = d.label(35, 1, "Drive").choice(35, 2, 13, &[""; 0], &mut drive);
            d.controls[5].changed = Some(drive_changed);
            let mut d = d.button(35, 8, button, 1).button(35, 10, "Cancel", 2).label(35, 13, "MEGA65 drives").checkbox(35, 14, "10 and 11", &mut away).button(35, 5, "~M~ount...", 3);
            d.controls[9].changed = Some(units_changed);
            list.show_mount(&mut d.controls[MOUNT_AT]);
            list.show_drives(&mut d.controls[5]);
            unsafe { *d.controls[5].value = at };
            list.show(&mut d.controls[2..4]);
            LISTING.store((&raw mut list).cast(), Relaxed);
            let result = d.run(self);
            LISTING.store(null_mut(), Relaxed);
            if result == 3 {
                if !list.is_saving && list.files.contains(&name) {
                    name.clear(); // of the disk before
                }
                self.mount(list.units[drive]);
                list.folder = alloc::format!("{}:", list.units[drive]);
                list.name_drives();
                list.read();
                continue;
            }
            if result != 1 {
                return false;
            }
            if let Some(chosen) = list.enter(&mut name) {
                *path = chosen;
                return true;
            }
        }
    }

    /// Another image for one of the MEGA65's own drives, or none
    fn mount(&mut self, unit: u8) {
        let mut list = Listing { folder: alloc::format!("{CARD}:"), endings: &[".d81", ".d71", ".d64"], ..Default::default() };
        list.read();
        let mut name = String::new();
        loop {
            let mut chosen = 0;
            let mut d = Dialog::new(&alloc::format!("Mount in drive {unit}"), 50, 17).label(2, 1, "Disk image on the SD card").input(2, 2, 30, &mut name).label(2, 4, "").list(2, 5, 30, 11, &[""; 0], &mut chosen);
            (d.controls[3].buffer, d.controls[3].size) = (d.controls[1].buffer, d.controls[1].size);
            let mut d = d.button(35, 5, "~M~ount", 1).button(35, 8, "Cancel", 2);
            if !drive_info(unit).1.is_empty() {
                d = d.button(35, 11, "~E~ject", 3);
            }
            list.show(&mut d.controls[2..4]);
            let result = match d.run(self) {
                1 => match list.enter(&mut name) {
                    None => continue,
                    Some(image) => {
                        let image = c(&image);
                        unsafe { dos_mount(unit, image.as_ptr()) }
                    }
                },
                3 => unsafe { dos_unmount(unit) },
                _ => return,
            };
            if result == 0 {
                return;
            }
            let problem = alloc::format!("{name}: {}", std::io::Error::last_os_error());
            self.message("Mount", &problem, "~O~K");
        }
    }
}

/// What `choose_file` shows. The dialog's drive list changes it while the dialog is open.
#[cfg(not(feature = "runtime"))]
#[derive(Default)]
struct Listing<'a> {
    folder: String,
    endings: &'a [&'a str],
    is_saving: bool, // a name was proposed: it stays
    units: Vec<u8>,
    files: Vec<String>,
    texts: Vec<CString>,
    pointers: Vec<*const c_char>,
    heading: CString,
    drive_texts: Vec<CString>, // of all, and what the dialog needs
    drives: Vec<*const c_char>,
}
#[cfg(not(feature = "runtime"))]
static LISTING: AtomicPtr<c_void> = AtomicPtr::new(null_mut());

#[cfg(not(feature = "runtime"))]
impl Listing<'_> {
    fn read(&mut self) {
        let unit = self.unit();
        if unit == CARD {
            self.folder = whole(&self.folder); // so that there is a way up
        } else if self.folder.is_empty() {
            self.folder = alloc::format!("{unit}:"); // SET DEF 8
        }
        let folder = &self.folder;
        let heading = match list_folder(folder, self.endings) {
            Ok(files) => {
                self.files = files;
                // What it is, behind the drive's number: "10: D81 image GAMES.D81", "8: 1571 drive"
                let (kind, image) = drive_info(unit);
                if unit == CARD { folder.clone() } else { alloc::format!("{folder} {kind} {image}") }
            }
            Err(e) => {
                self.files.clear();
                match e.raw_os_error() {
                    // ENODEV: no drive, or no disk in it
                    Some(19) => match drive_info(unit).0 {
                        kind if kind.starts_with("No") => alloc::format!("{folder} {kind}"),
                        kind => alloc::format!("{folder} {kind}, no disk"),
                    },
                    _ => alloc::format!("{folder} {e}"),
                }
            }
        };
        if if unit == CARD { parent(folder).is_some() } else { unsafe { dos_drive_in_folder(unit) } } {
            self.files.insert(0, String::from("../"));
        }
        let cut = heading.char_indices().rev().nth(43).map_or(0, |(i, _)| i); // its end is the interesting part
        self.heading = c(&heading[cut..]);
        self.texts = self.files.iter().map(|t| c(t)).collect();
        self.pointers = self.texts.iter().map(|t| t.as_ptr()).collect();
    }
    fn name_drives(&mut self) {
        self.drive_texts = self.units.iter().map(|&u| {
            // (an external drive isn't asked before it is chosen: that can take a second)
            c(&alloc::format!("{u} {}", if u == CARD || internal_units().contains(&u) { drive_info(u).0.replace("image", "IMG").replace(" drive", "") } else { "IEC".into() }))
        }).collect();
        self.drives = self.drive_texts.iter().map(|t| t.as_ptr()).collect();
    }
    fn show_drives(&self, choice: &mut RawControl) {
        (choice.items, choice.count) = (self.drives.as_ptr(), self.drives.len() as i32);
    }
    /// Only the MEGA65's own drives can have an image
    fn show_mount(&self, button: &mut RawControl) {
        let unit = self.unit();
        button.is_off = unit == CARD || !internal_units().contains(&unit);
    }
    fn unit(&self) -> u8 {
        match self.folder.split_once(':').and_then(|(n, _)| n.parse().ok()).unwrap_or_else(|| unsafe { dos_default_unit() }) {
            12 => CARD, // the same
            u => u,
        }
    }
    /// The button "Open": into a folder (None), or the path that was chosen
    fn enter(&mut self, name: &mut String) -> Option<String> {
        let unit = self.unit();
        let Listing { folder, files, .. } = self;
        let is_folder = files.iter().any(|f| f.strip_suffix('/').is_some_and(|n| n.eq_ignore_ascii_case(name.trim_end_matches('/'))));
        if unit != CARD && (is_folder || name.starts_with("..")) {
            // A part of a D81: the drive goes there, and its files are "8:NAME" then
            unsafe { dos_drive_chdir(unit, c(name.trim_end_matches('/')).as_ptr()) };
        } else if *name == "../" || *name == ".." {
            if let Some(p) = parent(folder) {
                folder.truncate(p);
            }
        } else if let Some(f) = files.iter().find(|f| f.strip_suffix('/').is_some_and(|n| n.eq_ignore_ascii_case(name.trim_end_matches('/')))) {
            folder.push_str(f);
        } else if name.starts_with('/') && name.ends_with('/') {
            *folder = alloc::format!("{CARD}:{name}");
        } else if name.ends_with('/') && !name.contains(':') {
            folder.push_str(name); // several, or none that exists: the error is shown then
        } else if !name.is_empty() {
            // In the current folder: only the name, as it would be typed
            let folder = if unit == CARD && *folder == whole("") { "13:" } else { folder.as_str() };
            return Some(if name.contains(':') { name.clone() } else { alloc::format!("{folder}{name}") });
        }
        name.clear();
        self.read();
        None
    }
    /// Into the dialog's heading and list
    fn show(&self, controls: &mut [RawControl]) {
        controls[0].text = self.heading.as_ptr();
        (controls[1].items, controls[1].count, controls[1].first) = (self.pointers.as_ptr(), self.pointers.len() as i32, 0);
        unsafe { *controls[1].value = 0 };
    }
}

#[cfg(not(feature = "runtime"))]
/// The checkbox: the drives get their other numbers at once
extern "C" fn units_changed(controls: *mut RawControl, away: i32) {
    let before = internal_units();
    unsafe { if away != 0 { dos_set_internal_units(10, 11) } else { dos_set_internal_units(8, 9) } };
    // SAFETY: as drive_changed
    let (list, choice) = unsafe { (&mut *LISTING.load(Relaxed).cast::<Listing>(), &mut *controls.add(5)) };
    list.name_drives();
    list.show_drives(choice);
    let mut chosen = unsafe { *choice.value };
    let mut unit = list.units[chosen as usize];
    if (8..=11).contains(&unit) {
        // One of ours keeps being chosen; an external one can have a number that is ours now
        if let Some(i) = before.iter().position(|&b| b == unit) {
            unit = internal_units()[i];
            chosen = list.units.iter().position(|&u| u == unit).map_or(chosen, |i| i as i32);
            unsafe { *choice.value = chosen };
        }
        drive_changed(controls, chosen);
    }
}
#[cfg(not(feature = "runtime"))]
/// "D81 image" and the image's name; "1571 drive"
fn drive_info(unit: u8) -> (String, String) {
    let mut image = [0; 33];
    // SAFETY: at most 32 characters and a 0
    unsafe {
        let kind = CStr::from_ptr(dos_drive_kind(unit, image.as_mut_ptr())).to_string_lossy().into_owned();
        (kind, CStr::from_ptr(image.as_ptr()).to_string_lossy().into_owned())
    }
}
#[cfg(not(feature = "runtime"))]
extern "C" fn drive_changed(controls: *mut RawControl, chosen: i32) {
    // SAFETY: choose_file has both while its dialog is open
    let all = controls;
    let (list, controls) = unsafe { (&mut *LISTING.load(Relaxed).cast::<Listing>(), core::slice::from_raw_parts_mut(all.add(1), 3)) };
    let button = unsafe { all.add(MOUNT_AT) };
    // A name from the list is one of the drive before; one that was typed, to save, stays
    let name = unsafe { CStr::from_ptr(controls[0].buffer) };
    if !list.is_saving && list.texts.iter().any(|t| t.as_c_str() == name) {
        unsafe { *controls[0].buffer = 0 };
    }
    list.folder = alloc::format!("{}:", list.units[chosen as usize]);
    list.files.clear();
    (controls[2].count, list.heading) = (0, c(&alloc::format!("Reading {}...", list.folder)));
    controls[1].text = list.heading.as_ptr();
    unsafe { tui_draw() }; // a real drive needs its time
    list.read();
    list.show(&mut controls[1..]);
    list.show_mount(unsafe { &mut *button });
}

/// A folder of the card with its whole path: "13:" is "13:/LABS/" for a program that was started there
#[cfg(not(feature = "runtime"))]
fn whole(folder: &str) -> String {
    let inner = folder.split_once(':').map_or(folder, |(_, f)| f);
    if inner.starts_with('/') {
        return alloc::format!("{CARD}:{inner}");
    }
    let mut all = std::env::current_dir().map_or_else(|_| alloc::format!("{CARD}:/"), |d| d.to_string_lossy().into_owned());
    if !all.ends_with('/') {
        all.push('/');
    }
    all + inner
}

/// Where the folder above ends: 7 for "13:one/two/"
#[cfg(not(feature = "runtime"))]
fn parent(folder: &str) -> Option<usize> {
    let inner = folder.strip_suffix('/').filter(|f| !f.is_empty() && !f.ends_with(':'))?;
    Some(inner.rfind([':', '/']).map_or(0, |i| i + 1))
}

/// Folders first, with "/" at the end
#[cfg(not(feature = "runtime"))]
fn list_folder(folder: &str, endings: &[&str]) -> std::io::Result<Vec<String>> {
    let path = folder.strip_suffix('/').filter(|f| !f.is_empty() && !f.ends_with(':')).unwrap_or(folder);
    let mut files = Vec::new();
    for entry in std::fs::read_dir(if path.is_empty() { "." } else { path })? {
        let entry = entry?;
        let mut name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        if entry.file_type()?.is_dir() {
            name.push('/');
        } else if !endings.is_empty() && !endings.iter().any(|e| name.len() >= e.len() && name.as_bytes()[name.len() - e.len()..].eq_ignore_ascii_case(e.as_bytes())) {
            continue;
        }
        files.push(name);
    }
    let lower = |s: &str| s.bytes().map(|b| b.to_ascii_lowercase()).collect::<Vec<_>>();
    files.sort_by_cached_key(|f| (!f.ends_with('/'), lower(f)));
    Ok(files)
}

impl Drop for Tui {
    fn drop(&mut self) {
        unsafe { tui_close() }
    }
}

/// The line that a window draws
pub struct Line {
    pub number: i32,
    pub width: i32,
    pub height: i32,
    /// The scroll bar's
    pub position: i32,
}

impl Line {
    /// From column `x`; returns where it ends. Characters that aren't ASCII are '?'.
    pub fn text(&mut self, x: i32, text: &str, colors: u8) -> i32 {
        if text.is_ascii() {
            return unsafe { tui_write(x, text.as_ptr(), text.len() as i32, colors) };
        }
        let t: Vec<u8> = text.chars().map(|c| if c.is_ascii() { c as u8 } else { b'?' }).collect();
        unsafe { tui_write(x, t.as_ptr(), t.len() as i32, colors) }
    }
    /// Characters by their numbers: ASCII, and from $A0 to $DF the C64's graphics as in PETSCII
    pub fn bytes(&mut self, x: i32, text: &[u8], colors: u8) -> i32 {
        unsafe { tui_write(x, text.as_ptr(), text.len() as i32, colors) }
    }
    pub fn fill(&mut self, x: i32, count: i32, c: char, colors: u8) {
        unsafe { tui_fill(x, count, if c.is_ascii() { c as u8 } else { b'?' }, colors) }
    }
}

type Draw = Box<dyn FnMut(&mut Line)>;

/// A window; it goes away when it is dropped.
pub struct Window {
    raw: Box<RawWindow>,
    title: CString,
    note: CString,
    draw: *mut Draw,
}

extern "C" fn draw_line(w: *mut RawWindow, number: i32) {
    unsafe {
        let mut line = Line { number, width: (*w).width.get() - 2, height: (*w).height.get() - 2, position: (*w).position };
        (*((*w).data as *mut Draw))(&mut line);
    }
}

impl Window {
    /// The size is with the frame; line 0 is the menu. `draw` is called for each line of the content.
    pub fn new(x: i16, y: i16, width: i16, height: i16, title: &str, draw: impl FnMut(&mut Line) + 'static) -> Window {
        let title = c(title);
        let draw = Box::into_raw(Box::new(Box::new(draw) as Draw));
        let raw = Box::new(RawWindow {
            x: x.into(), y: y.into(), width: width.into(), height: height.into(), title: title.as_ptr(), draw: draw_line, data: draw as *mut c_void,
            cursor_x: (-1).into(), cursor_y: 0.into(), note: null(),
            position: 0, positions: 0, is_fixed: false, is_passive: false, is_popup: false, is_flat: false, is_black: false, is_dialog: false,
            old_x: 0.into(), old_y: 0.into(), old_width: 0.into(), old_height: 0.into(),
        });
        Window { raw, title, note: CString::default(), draw }
    }
    pub fn id(&self) -> WindowId {
        WindowId(&raw const *self.raw as *const c_void)
    }
    /// In front of the others
    pub fn show(&mut self, _: &mut Tui) {
        unsafe { tui_show(&raw mut *self.raw) }
    }
    pub fn hide(&mut self) {
        unsafe { tui_hide(&raw mut *self.raw) }
    }
    /// Draws it again
    pub fn draw(&mut self) {
        unsafe { tui_draw_window(&raw mut *self.raw) }
    }
    /// Only some lines of the content; the line below the last one is the frame, with the note
    pub fn draw_lines(&mut self, first: i32, count: i32) {
        unsafe { tui_draw_lines(&raw mut *self.raw, first, count) }
    }
    /// The scroll bar: positions 0 to `count` - 1; 0: none
    pub fn set_positions(&mut self, position: i32, count: i32) {
        self.raw.position = position;
        self.raw.positions = count;
    }
    pub fn position(&self) -> i32 {
        self.raw.position
    }
    pub fn set_title(&mut self, title: &str) {
        self.title = c(title);
        self.raw.title = self.title.as_ptr();
    }
    /// A text at the lower left of the frame
    pub fn set_note(&mut self, note: &str) {
        self.note = c(note);
        self.raw.note = self.note.as_ptr();
    }
    /// Shows the cursor there in the content, or none if it is outside. Only on blue or black.
    pub fn set_cursor(&mut self, x: i32, y: i32) {
        let (width, height) = self.size();
        let inside = (0..width).contains(&x) && (0..height).contains(&y);
        self.raw.cursor_x = (if inside { x as i16 } else { -1 }).into();
        self.raw.cursor_y = (y as i16).into();
    }
    /// Black like a console, not blue. Its text needs colors with `Color::Black` behind them
    pub fn set_black(&mut self, black: bool) {
        self.raw.is_black = black;
    }
    /// Without a shadow, which would lie on the window beside it
    pub fn set_flat(&mut self, flat: bool) {
        self.raw.is_flat = flat;
    }
    /// Its place and size, with the frame. It has to be drawn or shown again
    pub fn set_place(&mut self, x: i16, y: i16, width: i16, height: i16) {
        (self.raw.x, self.raw.y) = (x.into(), y.into());
        (self.raw.width, self.raw.height) = (width.into(), height.into());
        self.raw.old_width = 0.into();
    }
    /// x, y, width and height, with the frame
    pub fn place(&self) -> [i16; 4] {
        let r = &self.raw;
        [r.x.get() as i16, r.y.get() as i16, r.width.get() as i16, r.height.get() as i16]
    }
    /// Columns and lines of the content
    pub fn size(&self) -> (i32, i32) {
        (self.raw.width.get() - 2, self.raw.height.get() - 2)
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        self.hide();
        drop(unsafe { Box::from_raw(self.draw) });
    }
}

enum Target<'a> {
    None,
    Text(&'a mut String),
    Bool(&'a mut bool),
    Index(&'a mut usize),
}

/// A dialog: `Dialog::new("Find", 40, 8).label(2, 1, "Text").input(2, 2, 30, &mut text).button(2, 4, "~O~K", 1).run(&mut tui)`
pub struct Dialog<'a> {
    title: CString,
    size: (i32, i32),
    controls: Vec<RawControl>,
    texts: Vec<CString>,
    buffers: Vec<Box<[u8]>>,
    values: Vec<Box<i32>>,
    lists: Vec<(Vec<CString>, Vec<*const c_char>)>,
    targets: Vec<Target<'a>>,
}

impl<'a> Dialog<'a> {
    pub fn new(title: &str, width: i32, height: i32) -> Dialog<'a> {
        Dialog { title: c(title), size: (width, height), controls: Vec::new(), texts: Vec::new(), buffers: Vec::new(), values: Vec::new(), lists: Vec::new(), targets: Vec::new() }
    }
    fn add(&mut self, kind: u8, x: i16, y: i16, width: i16, text: &str, target: Target<'a>) -> &mut RawControl {
        let text = c(text);
        let raw = RawControl {
            kind, x: x.into(), y: y.into(), width: width.into(), height: 1.into(), text: text.as_ptr(), command: 0, buffer: null_mut(), size: 0, value: null_mut(), count: 0,
            get_item: None, changed: None, items: null(), first: 0, is_off: false,
        };
        self.texts.push(text);
        self.targets.push(target);
        self.controls.push(raw);
        self.controls.last_mut().unwrap()
    }
    pub fn label(mut self, x: i16, y: i16, text: &str) -> Self {
        self.add(0, x, y, text.len() as i16, text, Target::None);
        self
    }
    /// `result` is what [`Dialog::run`] returns. The first button is RETURN.
    pub fn button(mut self, x: i16, y: i16, text: &str, result: i32) -> Self {
        let width = text.chars().filter(|&c| c != '~').count() as i16 + 4;
        self.add(1, x, y, width, text, Target::None).command = result;
        self
    }
    /// A line to type in, up to 200 characters
    pub fn input(mut self, x: i16, y: i16, width: i16, text: &'a mut String) -> Self {
        let mut buffer = alloc::vec![0u8; 201].into_boxed_slice();
        for (to, ch) in buffer[..200].iter_mut().zip(text.chars()) {
            *to = if ch.is_ascii() { ch as u8 } else { b'?' };
        }
        let at = buffer.as_mut_ptr();
        self.buffers.push(buffer);
        let raw = self.add(2, x, y, width, "", Target::Text(text));
        raw.buffer = at as *mut c_char;
        raw.size = 201;
        self
    }
    pub fn checkbox(mut self, x: i16, y: i16, text: &str, value: &'a mut bool) -> Self {
        let mut v = Box::new(*value as i32);
        let at = &raw mut *v;
        self.values.push(v);
        self.add(3, x, y, text.len() as i16 + 4, text, Target::Bool(value)).value = at;
        self
    }
    fn add_items(&mut self, kind: u8, x: i16, y: i16, width: i16, items: &[impl AsRef<str>], chosen: &'a mut usize) -> &mut RawControl {
        let texts: Vec<CString> = items.iter().map(|t| c(t.as_ref())).collect();
        let pointers: Vec<_> = texts.iter().map(|t| t.as_ptr()).collect();
        let mut v = Box::new((*chosen).min(items.len().saturating_sub(1)) as i32);
        let (at, first) = (&raw mut *v, pointers.as_ptr());
        self.values.push(v);
        self.lists.push((texts, pointers));
        let raw = self.add(kind, x, y, width, "", Target::Index(chosen));
        raw.value = at;
        raw.items = first;
        raw.count = items.len() as i32;
        raw
    }
    /// A list with a scroll bar. A letter goes to the next item that begins with it, a double click is RETURN. `chosen` is 0 if
    /// there are no items.
    pub fn list(mut self, x: i16, y: i16, width: i16, height: i16, items: &[impl AsRef<str>], chosen: &'a mut usize) -> Self {
        self.add_items(4, x, y, width, items, chosen).height = height.into();
        self
    }
    /// A field that shows the chosen item, and opens a list of all
    pub fn choice(mut self, x: i16, y: i16, width: i16, items: &[impl AsRef<str>], chosen: &'a mut usize) -> Self {
        self.add_items(5, x, y, width, items, chosen);
        self
    }
    /// Shows it. The chosen button's result, or 0 for ESC, RUN/STOP and the close button: then nothing changes.
    pub fn run(mut self, _: &mut Tui) -> i32 {
        let result = unsafe { tui_dialog(self.title.as_ptr(), self.size.0, self.size.1, self.controls.as_mut_ptr(), self.controls.len() as i32) };
        if result != 0 {
            for (raw, target) in self.controls.iter().zip(self.targets) {
                match target {
                    Target::Text(t) => *t = unsafe { CStr::from_ptr(raw.buffer) }.to_string_lossy().into_owned(),
                    Target::Bool(b) => *b = unsafe { *raw.value } != 0,
                    Target::Index(i) => *i = unsafe { *raw.value } as usize,
                    Target::None => {}
                }
            }
        }
        result
    }
}
