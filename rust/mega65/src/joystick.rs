// SPDX-FileCopyrightText: 2026-2027 Paul David Wögerer
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//! Joysticks in port 1 or 2. An Amiga mouse in one of them doesn't count as one, only its button.
unsafe extern "C" {
    fn joystick_read(port: u8) -> u8;
    fn joystick_close();
}

/// Both ports together, or one of them. When it is dropped, the ports are for mice again.
pub struct Joystick(u8);

/// What is pressed
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Stick {
    /// -1 left, 1 right
    pub x: i32,
    /// -1 up, 1 down
    pub y: i32,
    pub fire: bool,
}

impl Joystick {
    pub fn open() -> Joystick {
        Joystick(3)
    }
    /// Port 1 or 2
    pub fn port(port: u8) -> Joystick {
        assert!(port == 1 || port == 2);
        Joystick(port)
    }
    pub fn read(&mut self) -> Stick {
        let lines = unsafe { joystick_read(self.0) };
        let on = |bit: u8| (lines >> bit & 1) as i32;
        Stick { x: on(3) - on(2), y: on(1) - on(0), fire: on(4) != 0 }
    }
}

impl Drop for Joystick {
    fn drop(&mut self) {
        unsafe { joystick_close() }
    }
}
