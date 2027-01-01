// SPDX-FileCopyrightText: 2026-2027 Paul David Wögerer
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//! A mouse in port 1 or 2 (1351, Amiga)
unsafe extern "C" {
    fn mouse_open();
    fn mouse_close();
    fn mouse_show(show: bool);
    fn mouse_poll() -> bool;
    fn mouse_x() -> i32;
    fn mouse_y() -> i32;
    fn mouse_column() -> i32;
    fn mouse_row() -> i32;
    fn mouse_buttons() -> u32;
    fn mouse_move_to(x: i32, y: i32);
}

/// The mouse with its pointer (sprites 0 and 1); gone when it is dropped.
pub struct Mouse(());

impl Mouse {
    pub fn open() -> Mouse {
        unsafe { mouse_open() };
        Mouse(())
    }
    /// Reads the mouse and moves the pointer; at least 20 times a second. True if something has changed.
    pub fn poll(&mut self) -> bool {
        unsafe { mouse_poll() }
    }
    /// 0 to 319 and 0 to 199 in all screen modes
    pub fn position(&self) -> (i32, i32) {
        unsafe { (mouse_x(), mouse_y()) }
    }
    /// The character there: column and row
    pub fn character(&self) -> (i32, i32) {
        unsafe { (mouse_column(), mouse_row()) }
    }
    pub fn left(&self) -> bool {
        unsafe { mouse_buttons() & 1 != 0 }
    }
    pub fn right(&self) -> bool {
        unsafe { mouse_buttons() & 2 != 0 }
    }
    pub fn show(&mut self, show: bool) {
        unsafe { mouse_show(show) }
    }
    pub fn move_to(&mut self, x: i32, y: i32) {
        unsafe { mouse_move_to(x, y) }
    }
}

impl Drop for Mouse {
    fn drop(&mut self) {
        unsafe { mouse_close() }
    }
}
