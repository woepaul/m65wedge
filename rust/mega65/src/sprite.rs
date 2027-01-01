// SPDX-FileCopyrightText: 2026-2027 Paul David Wögerer
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//! The eight sprites: 24 x 21 pixels, 3 bytes a line. 0 and 1 are the mouse's pointer, too.
unsafe extern "C" {
    static mut sprites: [State; 8];
    fn sprite_image(n: u8) -> *mut u8;
    fn sprite_update(n: u8);
    fn sprite_place(n: u8);
    fn sprite_clear();
    fn sprite_collisions(kind: u8) -> u8;
}

#[repr(C)]
#[derive(Clone, Copy)]
struct State {
    x: i32,
    y: i32,
    color: u8,
    on: bool,
    behind: bool,
    wide: bool,
    tall: bool,
    multicolor: bool,
}

/// One of the sprites; off when it is dropped.
pub struct Sprite(u8);

impl Sprite {
    /// Sprite `n` (0 to 7) with an image, at 0, 0
    pub fn new(n: u8, image: &[u8; 63], color: u8) -> Sprite {
        assert!(n < 8);
        unsafe {
            let to = sprite_image(n);
            for (i, b) in image.iter().enumerate() {
                to.add(i).write_volatile(*b);
            }
            sprites[n as usize] = State { x: 0, y: 0, color, on: true, behind: false, wide: false, tall: false, multicolor: false };
            sprite_update(n);
        }
        Sprite(n)
    }
    /// 0, 0 is the left upper corner of the text; x in 320, y in 200 steps
    pub fn move_to(&mut self, x: i32, y: i32) {
        unsafe {
            sprites[self.0 as usize].x = x;
            sprites[self.0 as usize].y = y;
            sprite_place(self.0);
        }
    }
    pub fn set_size(&mut self, wide: bool, tall: bool) {
        unsafe {
            sprites[self.0 as usize].wide = wide;
            sprites[self.0 as usize].tall = tall;
            sprite_update(self.0);
        }
    }
    pub fn show(&mut self, on: bool) {
        unsafe {
            sprites[self.0 as usize].on = on;
            sprite_update(self.0);
        }
    }
}

impl Drop for Sprite {
    fn drop(&mut self) {
        self.show(false);
    }
}

/// All off
pub fn clear() {
    unsafe { sprite_clear() }
}
/// The sprites that have touched another one since the last call, one bit for each
pub fn collisions() -> u8 {
    unsafe { sprite_collisions(1) }
}
/// The same for text and graphics
pub fn background_collisions() -> u8 {
    unsafe { sprite_collisions(2) }
}
