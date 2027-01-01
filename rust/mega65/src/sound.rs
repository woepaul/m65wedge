// SPDX-FileCopyrightText: 2026-2027 Paul David Wögerer
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//! Tones, music and samples, all in the background (`mega65/sound.h`).
//!
//! Six voices for music and six for tones: 1 to 3 on the right, 4 to 6 on the left; and four channels for samples. Notes go on while the
//! program waits: in `wait_frame`, `keys::wait`, `tui`'s events and `thread::sleep`. Only a program that computes for a long time calls
//! [`tick`] itself, about 50 times a second.
use alloc::{borrow::Cow, rc::Rc};
use core::fmt;

unsafe extern "C" {
    fn sound_tick();
    fn sound_stop();
    fn sound_volume(right: u8, left: u8);
    fn sound_tone(voice: u8, hertz: u32, milliseconds: u32, wave: Wave);
    fn sound_tone_end(voice: u8);
    fn sound_tone_is_playing(voice: u8) -> bool;
    fn sound_play(voice: u8, music: *const u8, length: usize) -> bool;
    fn sound_is_playing(voice: u8) -> bool;
    fn sound_silence(voice: u8);
    fn sound_check(music: *const u8, length: usize) -> usize;
    fn sound_tempo(tempo: u8);
    fn sound_set_envelope(number: u8, envelope: *const Envelope);
    fn sound_filter(side: u8, cutoff: u16, passes: u8, resonance: u8);
    fn sound_sample(channel: u8, samples: *const i8, count: usize, rate: u32, right: u8, left: u8, repeat: bool) -> bool;
    fn sound_sample_is_playing(channel: u8) -> bool;
    fn sound_sample_stop(channel: u8);
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Wave {
    Triangle,
    Saw,
    Pulse,
    Noise,
    Ring,
}

/// How a note swells and fades: 0 to 15 each; the width of the pulse wave is 0 to 4095.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(C)]
pub struct Envelope {
    pub attack: u8,
    pub decay: u8,
    pub sustain: u8,
    pub release: u8,
    pub wave: Wave,
    unused: u8,
    pub width: u16,
}

impl Envelope {
    pub const fn new(attack: u8, decay: u8, sustain: u8, release: u8, wave: Wave, width: u16) -> Envelope {
        Envelope { attack, decay, sustain, release, wave, unused: 0, width }
    }
}

/// A mistake in the music, with its place in the text, from 0
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Mistake(pub usize);

impl fmt::Display for Mistake {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "no music at {}", self.0)
    }
}
impl core::error::Error for Mistake {}

/// Signed 8-bit samples in the chip RAM, where the channels can read them; a clone shares them.
#[derive(Clone)]
pub struct Sample {
    data: Rc<[i8]>,
    rate: u32,
}

impl Sample {
    /// Copies the samples, at most 65535; `rate` of them are played per second. None: too many, or the fast part of the heap is full.
    pub fn new(samples: &[i8], rate: u32) -> Option<Sample> {
        let data: Rc<[i8]> = samples.into();
        let end = data.as_ptr() as usize + data.len();
        (!data.is_empty() && data.len() <= 0xFFFF && end <= 0x60000).then_some(Sample { data, rate })
    }
}

/// All voices; silent when it is dropped.
pub struct Sound {
    // What plays must stay.
    music: [Cow<'static, str>; 6],
    samples: [Option<Sample>; 4],
}

impl Sound {
    pub fn open() -> Sound {
        Sound { music: [const { Cow::Borrowed("") }; 6], samples: [const { None }; 4] }
    }

    /// A tone on voice 1 to 6, at once, also if the voice still has one: 0 to 3847 Hz. 0 milliseconds: until `end_tone`.
    pub fn tone(&mut self, voice: u8, hertz: u32, milliseconds: u32, wave: Wave) {
        unsafe { sound_tone(voice, hertz, milliseconds, wave) }
    }
    pub fn end_tone(&mut self, voice: u8) {
        unsafe { sound_tone_end(voice) }
    }
    pub fn has_tone(&self, voice: u8) -> bool {
        unsafe { sound_tone_is_playing(voice) }
    }

    /// Music on voice 1 to 6, as BASIC 65's PLAY has it. Voices that are started one after the other begin together.
    ///
    /// `A` to `G` a note, `R` a rest; before it `#` sharp, `$` flat, `.` half as long again. From here on: `W` whole, `H` half, `Q` quarter,
    /// `I` eighth, `S` sixteenth notes; `O0` to `O6` octave, `T0` to `T9` envelope, `U0` to `U9` volume, `M0` to `M9` vibrato, `P0` to `P9`
    /// slide to the next note, `X1` through the filter. `L`: again from the start, forever.
    ///
    /// ```
    /// # use mega65::sound::*;
    /// # let mut sound = Sound::open();
    /// sound.play(1, "T7 O4 Q C D E F H G G").unwrap();
    /// assert_eq!(sound.play(1, "C D Z"), Err(Mistake(4)));
    /// assert!(sound.is_playing(1));
    /// ```
    pub fn play(&mut self, voice: u8, music: impl Into<Cow<'static, str>>) -> Result<(), Mistake> {
        let music = music.into();
        match unsafe { sound_check(music.as_ptr(), music.len()) } {
            0 => {}
            at => return Err(Mistake(at - 1)),
        }
        if let Some(place) = self.music.get_mut((voice as usize).wrapping_sub(1)) {
            unsafe { sound_play(voice, music.as_ptr(), music.len()) }; // the voice doesn't read its old text any more
            *place = music;
        }
        Ok(())
    }
    pub fn is_playing(&self, voice: u8) -> bool {
        unsafe { sound_is_playing(voice) }
    }
    pub fn silence(&mut self, voice: u8) {
        unsafe { sound_silence(voice) }
    }
    /// 1 to 255: a whole note takes 24 / tempo seconds. 12 at the start.
    pub fn set_tempo(&mut self, tempo: u8) {
        unsafe { sound_tempo(tempo) }
    }
    /// Envelope 0 to 9: piano, accordion, calliope, drum, flute, guitar, harpsichord, organ, trumpet, xylophone
    pub fn set_envelope(&mut self, number: u8, envelope: Envelope) {
        unsafe { sound_set_envelope(number, &envelope) }
    }
    /// 0 to 15, for tones and music
    pub fn set_volume(&mut self, right: u8, left: u8) {
        unsafe { sound_volume(right, left) }
    }
    /// The filter for voices with `X1`, right (0) or left (1): cutoff 0 to 2047, which frequencies pass, resonance 0 to 15.
    /// Without one (nothing passes, as at the start) all voices go through a low pass at about 4 kHz, as pulse and saw ring otherwise;
    /// with one, the voices without `X1` have no filter. Tones always have the low pass.
    pub fn set_filter(&mut self, side: u8, cutoff: u16, low: bool, band: bool, high: bool, resonance: u8) {
        unsafe { sound_filter(side, cutoff, (low as u8) << 4 | (band as u8) << 5 | (high as u8) << 6, resonance) }
    }

    /// Plays a sample on channel 0 to 3, volume 0 to 255 for the right and the left; endless with `repeat`.
    pub fn sample(&mut self, channel: u8, sample: &Sample, right: u8, left: u8, repeat: bool) {
        if let Some(place) = self.samples.get_mut(channel as usize) {
            unsafe { sound_sample(channel, sample.data.as_ptr(), sample.data.len(), sample.rate, right, left, repeat) };
            *place = Some(sample.clone());
        }
    }
    pub fn has_sample(&self, channel: u8) -> bool {
        unsafe { sound_sample_is_playing(channel) }
    }
    pub fn stop_sample(&mut self, channel: u8) {
        unsafe { sound_sample_stop(channel) }
    }

    /// Everything is silent, and the tempo is 12 again.
    pub fn stop(&mut self) {
        unsafe { sound_stop() }
    }
}

impl Drop for Sound {
    fn drop(&mut self) {
        self.stop()
    }
}

/// Goes on with notes and tones. Needed only in a program that computes for a long time without waiting for anything.
pub fn tick() {
    unsafe { sound_tick() }
}
