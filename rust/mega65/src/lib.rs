// SPDX-FileCopyrightText: 2026-2027 Paul David Wögerer
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//! The MEGA65 for Rust programs: safe functions over the SDK's (`mega65/screen.h`, `keyboard.h`, `joystick.h`, `mouse.h`, `sprite.h`,
//! `graphics.h`, `sound.h`, `tui.h`). With `std`, or without it and the feature "runtime".
#![no_std]
pub extern crate alloc;
#[cfg(not(feature = "runtime"))]
extern crate std;

#[cfg(feature = "runtime")]
pub mod runtime;
pub mod basic;
pub mod cpu;
pub mod graphics;
pub mod heap;
pub mod joystick;
pub mod keys;
pub mod mouse;
pub mod pager;
pub mod screen;
pub mod sound;
pub mod sprite;
pub mod tui;

/// What the program's file says about the program, for others to read without starting it (`mega65/info.h`): `info!("KEY", "text")`.
/// All of it must fit into the first 512 bytes of the file.
#[macro_export]
macro_rules! info {
    ($key:literal, $text:literal) => {
        #[cfg(not(mos32_sim))]
        const _: () = {
            const TEXT: &str = concat!("\x01M65:", $key, "=", $text, "\0");
            #[used]
            #[unsafe(link_section = ".program_info")]
            static INFO: [u8; TEXT.len()] = *TEXT.as_bytes().first_chunk().unwrap();
        };
    };
}
/// The words a program knows as arguments, for TAB in BASIC's lines with m65wedge. Single spaces between them, at most 200
/// characters; `*` stands for the names of files: `mega65::usage!("--all --help *");`
#[macro_export]
macro_rules! usage {
    ($words:literal) => {
        $crate::info!("USAGE", $words);
    };
}

pub use graphics::Graphics;
pub use joystick::Joystick;
pub use keys::Key;
pub use mouse::Mouse;
pub use screen::Screen;
pub use sound::Sound;
pub use sprite::Sprite;

#[cfg(feature = "runtime")]
pub mod prelude {
    pub use crate::alloc::{borrow::ToOwned, boxed::Box, format, rc::Rc, string::{String, ToString}, vec, vec::Vec};
    pub use crate::{print, println};
}

/// A byte of the memory or of a chip's registers, at its 28-bit address (the VIC: 0xffd3000).
///
/// # Safety
/// Some registers do something when they are read.
pub unsafe fn peek(address: u32) -> u8 {
    unsafe { (address as *const u8).read_volatile() }
}

/// # Safety
/// The program itself is in this memory, too.
pub unsafe fn poke(address: u32, value: u8) {
    unsafe { (address as *mut u8).write_volatile(value) }
}

/// The color (0 to 15) of what `print!` writes from now on; returns the one before. BASIC goes on with it, so put it back.
pub fn set_text_color(color: u8) -> u8 {
    const COLOR: u32 = 0xf1; // the KERNAL's
    #[cfg(not(feature = "runtime"))]
    let _ = std::io::Write::flush(&mut std::io::stdout()); // print! waits for the end of the line
    unsafe {
        let before = peek(COLOR);
        poke(COLOR, color);
        before
    }
}

/// A random number below `n` (1 for 0), from the machine's generator
pub fn random(n: u32) -> u32 {
    unsafe extern "C" {
        fn getentropy(to: *mut u8, n: usize) -> i32;
    }
    let mut b = [0u8; 4];
    unsafe { getentropy(b.as_mut_ptr(), 4) };
    u32::from_ne_bytes(b) % n.max(1)
}

/// Waits for the end of the picture (50 or 60 a second): what is drawn then doesn't flicker. Sounds go on meanwhile.
pub fn wait_frame() {
    unsafe extern "C" {
        fn screen_wait_frame();
    }
    unsafe { screen_wait_frame() }
}
