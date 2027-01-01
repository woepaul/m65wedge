// SPDX-FileCopyrightText: 2026-2027 Paul David Wögerer
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//! A picture of 320 x 200 pixels with 256 colors, and 5 lines of text
use crate::Screen;
use core::ffi::{CStr, c_char};

unsafe extern "C" {
    fn graphics_open();
    fn graphics_clear(color: u8);
    fn graphics_plot(x: i32, y: i32, color: u8);
    fn graphics_point(x: i32, y: i32) -> i32;
    fn graphics_line(x1: i32, y1: i32, x2: i32, y2: i32, color: u8);
    fn graphics_rect(x: i32, y: i32, width: i32, height: i32, color: u8);
    fn graphics_fill_rect(x: i32, y: i32, width: i32, height: i32, color: u8);
    fn graphics_circle(x: i32, y: i32, radius: i32, color: u8);
    fn graphics_fill_circle(x: i32, y: i32, radius: i32, color: u8);
    fn graphics_text(x: i32, y: i32, text: *const c_char, color: u8);
    fn graphics_set_palette(color: u8, red: u8, green: u8, blue: u8);
    fn graphics_show(text: bool);
    fn screen_set_size(width: i32, height: i32) -> bool;
}

/// The picture; text comes back (80 x 25) when it is dropped. Coordinates can be -16000 to 16000: what is outside isn't drawn.
///
/// Colors: 0 to 15 as for text, 16 to 231 from [`rgb`], 232 to 255 grays.
pub struct Graphics<'a>(#[allow(dead_code)] &'a mut Screen);

/// The color with 0 to 5 for each part
pub const fn rgb(red: u8, green: u8, blue: u8) -> u8 {
    16 + 36 * red + 6 * green + blue
}

impl<'a> Graphics<'a> {
    pub const WIDTH: i32 = 320;
    pub const HEIGHT: i32 = 200;

    pub fn open(screen: &'a mut Screen) -> Graphics<'a> {
        unsafe { graphics_open() };
        Graphics(screen)
    }
    pub fn clear(&mut self, color: u8) {
        unsafe { graphics_clear(color) }
    }
    pub fn plot(&mut self, x: i32, y: i32, color: u8) {
        unsafe { graphics_plot(x, y, color) }
    }
    pub fn point(&self, x: i32, y: i32) -> Option<u8> {
        u8::try_from(unsafe { graphics_point(x, y) }).ok()
    }
    pub fn line(&mut self, from: (i32, i32), to: (i32, i32), color: u8) {
        unsafe { graphics_line(from.0, from.1, to.0, to.1, color) }
    }
    pub fn rect(&mut self, x: i32, y: i32, width: i32, height: i32, color: u8) {
        unsafe { graphics_rect(x, y, width, height, color) }
    }
    pub fn fill_rect(&mut self, x: i32, y: i32, width: i32, height: i32, color: u8) {
        unsafe { graphics_fill_rect(x, y, width, height, color) }
    }
    pub fn circle(&mut self, x: i32, y: i32, radius: i32, color: u8) {
        unsafe { graphics_circle(x, y, radius, color) }
    }
    pub fn fill_circle(&mut self, x: i32, y: i32, radius: i32, color: u8) {
        unsafe { graphics_fill_circle(x, y, radius, color) }
    }
    /// Text in the picture, for example `c"Score"`
    pub fn text(&mut self, x: i32, y: i32, text: &CStr, color: u8) {
        unsafe { graphics_text(x, y, text.as_ptr(), color) }
    }
    pub fn set_palette(&mut self, color: u8, red: u8, green: u8, blue: u8) {
        unsafe { graphics_set_palette(color, red, green, blue) }
    }
    /// The whole picture, or the 5 lines of text below it
    pub fn show_text(&mut self, text: bool) {
        unsafe { graphics_show(text) }
    }
}

impl Drop for Graphics<'_> {
    fn drop(&mut self) {
        unsafe { screen_set_size(80, 25) };
    }
}
