// SPDX-FileCopyrightText: 2026-2027 Paul David Wögerer
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//! Conway's Game of Life: a cell lives on with 2 or 3 neighbours, and is born with 3. Cells glow when they are born, cool down with
//! age, and leave a trail when they die. Keys: see HELP. The mouse draws cells, its right button takes them away.
use mega65::keys::{self, Key};
use mega65::{Graphics, Mouse, Screen, random, wait_frame};
use std::ffi::CStr;
use std::time::Instant;

const W: usize = 160; // cells of 2 x 2 pixels; the world has no edges: what leaves on the right comes back on the left
const H: usize = 96;
const HELP: &str = "1-6 pattern  M mirror  R random  C clear";
const HELP2: &str = "SPACE stop  N step  +- speed  Q quit";

// The trick for smooth colors: a cell isn't drawn again while it cools down. It is drawn with the color number of the generation
// in which it was born (or died), and the palette of these numbers moves on.
const AGES: usize = 48;
const TRAIL: usize = 20;
const BORN: usize = 64;
const DIED: usize = BORN + AGES;
const OLD: u8 = 63;

const PATTERNS: [&[&str]; 6] = [
    &[
        // Gosper's glider gun
        "........................O",
        "......................O.O",
        "............OO......OO............OO",
        "...........O...O....OO............OO",
        "OO........O.....O...OO",
        "OO........O...O.OO....O.O",
        "..........O.....O.......O",
        "...........O...O",
        "............OO",
    ],
    &[".O", "...O", "OO..OOO"],                                    // acorn: lives for 5206 generations if there is room
    &[".OO", "OO", ".O"],                                          // R-pentomino: 1103
    &["......O", "OO", ".O...OOO"],                                // diehard: gone after 130
    &["OOO.O", "O", "...OO", ".OO.O", "O.O.O"],                    // grows for ever, if there is room
    &["..OOO...OOO", "", "O....O.O....O", "O....O.O....O", "O....O.O....O", "..OOO...OOO", "", "..OOO...OOO", "O....O.O....O", "O....O.O....O",
      "O....O.O....O", "", "..OOO...OOO"],                         // pulsar
];

/// Column and row. Dividing 16 bits is faster than 32.
fn place(at: usize) -> (usize, usize) {
    let row = at as u16 / W as u16;
    ((at as u16 - row * W as u16) as usize, row as usize)
}

struct Life<'a> {
    g: Graphics<'a>,
    cells: Vec<u8>,           // bit 0: alive; the rest: 2 * neighbours
    colors: Vec<u8>,          // as they are on the screen
    history: Vec<Vec<u16>>,   // the changes of the last generations, to find the cells that get another color
    generation: usize,
    population: u32,
    shown: Option<(usize, u32, bool)>, // by status
}

impl Life<'_> {
    fn new(g: Graphics) -> Life {
        Life {
            g,
            cells: vec![0; W * H],
            colors: vec![0; W * H],
            history: vec![Vec::new(); AGES],
            generation: 0,
            population: 0,
            shown: None,
        }
    }

    fn paint(&mut self, x: usize, y: usize, color: u8) {
        self.colors[y * W + x] = color;
        self.g.fill_rect((x * 2) as i32, (y * 2) as i32, 2, 2, color);
    }

    /// A birth or a death
    fn flip(&mut self, at: usize) {
        let (x, y) = place(at);
        let is_alive = self.cells[at] & 1 == 0;
        let more = if is_alive { 2 } else { 2u8.wrapping_neg() };
        self.cells[at] ^= 1;
        if x > 0 && x < W - 1 && y > 0 && y < H - 1 {
            // The part of the world from the first neighbour to the last: one check of the bounds instead of eight
            if let Some(part) = self.cells[at - W - 1..].first_chunk_mut::<{ 2 * W + 3 }>() {
                // Written out, as a loop of eight isn't unrolled with opt-level "s"
                let mut add = |n: usize| part[n] = part[n].wrapping_add(more);
                (add(0), add(1), add(2));
                (add(W), add(W + 2));
                (add(2 * W), add(2 * W + 1), add(2 * W + 2));
            }
        } else {
            let (left, right) = ((x + W - 1) % W, (x + 1) % W);
            let (above, below) = ((y + H - 1) % H * W, (y + 1) % H * W);
            for n in [above + left, above + x, above + right, y * W + left, y * W + right, below + left, below + x, below + right] {
                self.cells[n] = self.cells[n].wrapping_add(more);
            }
        }
        if is_alive {
            self.population += 1;
            self.paint(x, y, (BORN + self.generation % AGES) as u8);
        } else {
            self.population -= 1;
            self.paint(x, y, (DIED + self.generation % TRAIL) as u8);
        }
    }

    fn fade(&mut self, at: usize, from: usize, to: u8) {
        if self.colors[at] == from as u8 {
            let (x, y) = place(at);
            self.paint(x, y, to);
        }
    }

    fn set(&mut self, x: usize, y: usize, alive: bool) {
        let at = y % H * W + x % W;
        if (self.cells[at] & 1 != 0) != alive {
            self.flip(at);
            self.history[self.generation % AGES].push(at as u16);
        }
    }

    fn step(&mut self) {
        self.generation += 1;
        // The color numbers of this generation were in use before: those cells are old by now, and those trails are over.
        let now = self.generation % AGES;
        let trail = (self.generation + AGES - TRAIL) % AGES;
        let ended = std::mem::take(&mut self.history[trail]);
        for &at in &ended {
            self.fade(at as usize, DIED + self.generation % TRAIL, 0);
        }
        self.history[trail] = ended;
        let mut changes = std::mem::take(&mut self.history[now]);
        for at in changes.drain(..) {
            self.fade(at as usize, BORN + now, OLD);
        }
        self.set_colors();
        // First look at all, then change: so nobody sees the new generation too early.
        for (i, four) in self.cells.as_chunks::<4>().0.iter().enumerate() {
            if u32::from_ne_bytes(*four) == 0 {
                continue; // most of the world is empty
            }
            for (j, &c) in four.iter().enumerate() {
                let is_alive = c & 1 != 0;
                if c == 2 * 3 || (is_alive && c != 2 * 2 + 1 && c != 2 * 3 + 1) {
                    changes.push((i * 4 + j) as u16);
                }
            }
        }
        for &at in &changes {
            self.flip(at as usize);
        }
        self.history[now] = changes;
    }

    /// The palette for this generation: white, yellow, orange, red, violet, blue with age; a dark glow for the dead
    fn set_colors(&mut self) {
        const AGE: [(u8, u8, u8); 7] = [(255, 255, 255), (255, 240, 90), (255, 160, 20), (235, 60, 40), (170, 30, 130), (90, 40, 190), (40, 80, 200)];
        for age in 0..AGES {
            let slot = (self.generation + AGES - age) % AGES;
            let (i, part) = (age * 6 / AGES, (age * 6 % AGES) as i32);
            let mix = |a: u8, b: u8| (a as i32 + (b as i32 - a as i32) * part / AGES as i32) as u8;
            let (a, b) = (AGE[i], AGE[i + 1]);
            self.g.set_palette((BORN + slot) as u8, mix(a.0, b.0), mix(a.1, b.1), mix(a.2, b.2));
        }
        for age in 0..TRAIL {
            let slot = (self.generation + TRAIL - age) % TRAIL;
            let left = (TRAIL - 1 - age) as u32;
            self.g.set_palette((DIED + slot) as u8, (left * 4) as u8, (left * 2) as u8, (left * 6) as u8);
        }
        self.g.set_palette(OLD, 40, 80, 200);
    }

    fn clear(&mut self) {
        self.cells.fill(0);
        self.colors.fill(0);
        self.history.iter_mut().for_each(Vec::clear);
        (self.generation, self.population) = (0, 0);
        self.g.fill_rect(0, 0, 320, 192, 0); // not the line of text
        self.set_colors();
    }

    fn pattern(&mut self, rows: &[&str]) {
        self.clear();
        let width = rows.iter().map(|r| r.len()).max().unwrap_or(0);
        let (left, top) = ((W - width) / 2, (H - rows.len()) / 2);
        for (y, row) in rows.iter().enumerate() {
            for (x, _) in row.bytes().enumerate().filter(|c| c.1 == b'O') {
                self.set(left + x, top + y, true);
            }
        }
    }

    /// The same in all four quarters, which stays so: a kaleidoscope
    fn mirrored(&mut self) {
        self.clear();
        let mut bits = 0;
        for i in 0..24 * 40 {
            if i % 16 == 0 {
                bits = random(1 << 16) & random(1 << 16) | random(1 << 16) & 0x1111;
            }
            if bits >> (i % 16) & 1 != 0 {
                let (x, y) = (i % 40, i / 40);
                for (x, y) in [(80 + x, 48 + y), (79 - x, 48 + y), (80 + x, 47 - y), (79 - x, 47 - y)] {
                    self.set(x, y, true);
                }
            }
        }
    }

    fn sow(&mut self, left: usize, top: usize, width: usize, height: usize) {
        for y in top..top + height {
            let mut bits = 0;
            for x in 0..width {
                if x % 16 == 0 {
                    bits = random(1 << 16) & random(1 << 16) | random(1 << 16) & 0x1111;
                }
                if bits >> (x % 16) & 1 != 0 {
                    self.set(left + x, y, true);
                }
            }
        }
    }

    fn write(&mut self, text: String) {
        self.g.fill_rect(0, 192, 320, 8, 0);
        if let Ok(text) = CStr::from_bytes_until_nul((text + "\0").as_bytes()) {
            self.g.text(0, 192, text, 15);
        }
    }
}

fn main() {
    let mut screen = Screen::open();
    let mut life = Life::new(Graphics::open(&mut screen));
    let mut mouse = Mouse::open();
    mouse.show(false);
    life.mirrored();
    let mut is_free = true; // something new comes when nothing happens any more
    let (mut last, mut quiet) = ([0u32; 12], 0);
    let (mut is_stopped, mut frames, mut waited) = (false, 2, 0);
    let (mut help, mut help_line) = (Instant::now(), 0); // two lines of help, 4 seconds each
    loop {
        wait_frame();
        waited += 1;
        let mut one_step = false;
        if let Some(key) = keys::get() {
            match key {
                Key::Char('q' | 'Q' | '\u{1b}') | Key::Stop => break,
                Key::Char(' ') => is_stopped = !is_stopped,
                Key::Char('n' | 'N') => (is_stopped, one_step) = (true, true),
                Key::Char('+') => frames = (frames / 2).max(1),
                Key::Char('-') => frames = (frames * 2).min(32),
                Key::Char(c @ '1'..='6') => {
                    is_free = false;
                    life.pattern(PATTERNS[c as usize - '1' as usize]);
                }
                Key::Char('m' | 'M') => {
                    is_free = true;
                    life.mirrored();
                }
                Key::Char('r' | 'R') => {
                    is_free = true;
                    life.clear();
                    life.sow(0, 0, W, H);
                }
                Key::Char('c' | 'C') => {
                    is_free = false;
                    life.clear();
                }
                Key::Char('h' | 'H') | Key::Help => (help, help_line) = (Instant::now(), 0),
                _ => {}
            }
        }
        if mouse.poll() {
            mouse.show(true);
        }
        if mouse.left() || mouse.right() {
            let (x, y) = (mouse.position().0 as usize / 2, mouse.position().1 as usize / 2);
            if y < H {
                life.set(x, y, mouse.left());
            }
        }
        if help_line < 3 {
            let line = (help.elapsed().as_secs() / 4 + 1).min(3) as usize;
            if line != help_line {
                help_line = line;
                life.shown = None;
                life.write([HELP, HELP2, ""][line - 1].to_string());
            }
        } else if life.generation % 10 == 0 || is_stopped {
            life.status(is_stopped);
        }
        if (is_stopped || waited < frames) && !one_step {
            continue;
        }
        waited = 0;
        life.step();
        // The same number of cells as 12 generations ago, for a while: only things that blink or stand still
        let now = life.generation % last.len();
        quiet = if last[now] == life.population { quiet + 1 } else { 0 };
        last[now] = life.population;
        if is_free && quiet > 150 {
            quiet = 0;
            life.sow(random(W as u32) as usize, random(H as u32) as usize, 24, 24);
        }
    }
}

impl Life<'_> {
    /// Only if it says something new: writing it takes time
    fn status(&mut self, is_stopped: bool) {
        let now = (self.generation, self.population, is_stopped);
        if self.shown != Some(now) {
            self.shown = Some(now);
            let what = if is_stopped { "stopped" } else { "H help" };
            self.write(format!("Generation {}  Cells {}  {what}", now.0, now.1));
        }
    }
}
