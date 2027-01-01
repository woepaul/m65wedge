// SPDX-FileCopyrightText: 2026-2027 Paul David Wögerer
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Snake: cursor keys or a joystick in port 1 or 2 (fire: the next game), RUN/STOP ends, "M" switches the music off and on. The best score is in SNAKE.TXT on the card. "D" lets the snake play by itself.
use mega65::{Joystick, Key, Screen, Sound, keys, random, screen::color, joystick::Stick, sound::Wave, wait_frame};
use std::collections::VecDeque;
use std::fmt::Write;
use std::fs;

const WIDTH: i32 = 40;
const HEIGHT: i32 = 24; // and a line for the score
const BEST: &str = "13:SNAKE.TXT";

// Two voices of 4 bars, over and over
const MELODY: &str = "T4 U5 O4 I A O5 C Q E I D C O4 Q B  I A B O5 Q C O4 H A  I F A O5 Q C O4 I B A Q G  I E G Q B H E L";
const BASS: &str = "T5 U6 O2 I A R A A E R E E  A R A A A R A A  F R F F G R G G  E R E E E R E E L";

type Place = (i32, i32);

struct Game {
    snake: VecDeque<Place>, // the head is in front
    direction: Place,       // of the last step
    turns: VecDeque<Place>, // for the next steps, one for each
    food: Place,
}

impl Game {
    fn new() -> Game {
        let mut g = Game { snake: (0..4).map(|i| (12 - i, 12)).collect(), direction: (1, 0), turns: VecDeque::new(), food: (0, 0) };
        g.food = g.free_place();
        g
    }

    fn free_place(&self) -> Place {
        loop {
            let p = (random(WIDTH as u32) as i32, 1 + random(HEIGHT as u32) as i32);
            if !self.snake.contains(&p) {
                return p;
            }
        }
    }

    fn is_free(&self, p: Place) -> bool {
        (0..WIDTH).contains(&p.0) && (1..=HEIGHT).contains(&p.1) && !self.snake.contains(&p)
    }

    fn ahead(&self, d: Place) -> Place {
        (self.snake[0].0 + d.0, self.snake[0].1 + d.1)
    }

    // Two turns can wait, so that a fast one isn't lost. Not back into itself
    fn turn(&mut self, d: Place) {
        let last = *self.turns.back().unwrap_or(&self.direction);
        if d != last && d != (-last.0, -last.1) && self.turns.len() < 2 {
            self.turns.push_back(d);
        }
    }

    // One step; false: the snake has bitten something
    fn step(&mut self, screen: &mut Screen, sound: &mut Sound) -> bool {
        self.direction = self.turns.pop_front().unwrap_or(self.direction);
        let head = self.ahead(self.direction);
        if !self.is_free(head) {
            return false;
        }
        screen.put(self.snake[0].0, self.snake[0].1, '█', color::GREEN);
        self.snake.push_front(head);
        screen.put(head.0, head.1, '█', color::LIGHT_GREEN);
        if head == self.food {
            self.food = self.free_place();
            sound.tone(1, 600 + 20 * self.score().min(100) as u32, 60, Wave::Pulse);
        } else if let Some(tail) = self.snake.pop_back() {
            screen.put(tail.0, tail.1, ' ', color::BLACK);
        }
        screen.put(self.food.0, self.food.1, '█', color::RED);
        true
    }

    // The free neighbour that is nearest to the food
    fn think(&mut self) {
        let best = [(1, 0), (-1, 0), (0, 1), (0, -1)]
            .into_iter()
            .filter(|&d| self.is_free(self.ahead(d)))
            .min_by_key(|&d| (self.ahead(d).0 - self.food.0).abs() + (self.ahead(d).1 - self.food.1).abs());
        self.turns.clear();
        self.direction = best.unwrap_or(self.direction);
    }

    fn score(&self) -> usize {
        self.snake.len() - 4
    }
}

fn play_music(sound: &mut Sound, on: bool) {
    for (voice, text) in [(1, MELODY), (4, BASS)] {
        if on {
            sound.play(voice, text).unwrap();
        } else {
            sound.silence(voice);
        }
    }
}

fn main() {
    let mut best: usize = fs::read_to_string(BEST).ok().and_then(|s| s.trim().parse().ok()).unwrap_or(0);
    let mut last = 0;
    {
        let mut screen = Screen::open();
        let mut sound = Sound::open();
        let mut joystick = Joystick::open();
        let mut music = true;
        screen.set_size(40, 25);
        screen.set_border(color::DARK_GRAY);
        let mut demo = false;
        let mut before = Stick::default();
        'games: loop {
            screen.clear();
            let mut game = Game::new();
            play_music(&mut sound, music);
            loop {
                screen.goto(0, 0);
                screen.set_color(color::YELLOW);
                let _ = write!(screen, "SCORE {:<5} BEST {best:<5} {}", game.score(), if demo { "DEMO" } else { "    " });
                for _ in 0..if demo { 1 } else { 5 } {
                    wait_frame();
                    let stick = joystick.read();
                    // Between two directions the one that came last counts, once
                    let d = match (stick.x, stick.y) {
                        (0, y) => (0, y),
                        (x, 0) => (x, 0),
                        (_, y) if y != before.y => (0, y),
                        (x, _) if x != before.x => (x, 0),
                        _ => (0, 0),
                    };
                    before = stick;
                    if d != (0, 0) {
                        demo = false;
                        game.turn(d);
                    }
                }
                while let Some(key) = keys::get() {
                    let d = match key {
                        Key::Up => (0, -1),
                        Key::Down => (0, 1),
                        Key::Left => (-1, 0),
                        Key::Right => (1, 0),
                        Key::Char('d' | 'D') => {
                            demo = !demo;
                            continue;
                        }
                        Key::Char('m' | 'M') => {
                            music = !music;
                            play_music(&mut sound, music);
                            continue;
                        }
                        Key::Stop => break 'games,
                        _ => continue,
                    };
                    game.turn(d);
                }
                if demo {
                    game.think();
                }
                if !game.step(&mut screen, &mut sound) {
                    break;
                }
            }
            last = game.score();
            sound.stop();
            let _ = sound.play(4, "T8 O3 S E $E D . Q #C");
            sound.tone(1, 200, 300, Wave::Noise);
            if last > best && !demo {
                best = last;
                let _ = fs::write(BEST, best.to_string());
            }
            screen.goto(10, 12);
            screen.set_color(color::WHITE);
            let _ = write!(screen, " GAME OVER: {last} POINTS ");
            let mut held = true; // fire, still from the game
            for _ in 0..100 {
                wait_frame();
                let fire = joystick.read().fire;
                if fire && !held {
                    break;
                }
                held = fire;
            }
        }
    }
    println!("last score {last}, best {best}");
}
