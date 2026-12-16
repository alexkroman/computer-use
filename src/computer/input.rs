//! Mouse and keyboard through enigo: the same code on the Mac (CoreGraphics
//! events) and on Linux (X11), so what the Linux benchmark exercises is what
//! the Mac runs.

use super::Button;
use crate::keys::KeyTok;
use anyhow::{anyhow, Result};
use enigo::{Axis, Coordinate, Direction, Enigo, Key, Keyboard, Mouse, Settings};
use std::time::Duration;

pub struct Input(Enigo);

fn pause(ms: u64) {
    std::thread::sleep(Duration::from_millis(ms));
}

fn input_err(e: enigo::InputError) -> anyhow::Error {
    anyhow!("input event failed: {e}")
}

fn to_enigo_button(button: Button) -> enigo::Button {
    match button {
        Button::Left => enigo::Button::Left,
        Button::Right => enigo::Button::Right,
        Button::Middle => enigo::Button::Middle,
    }
}

fn to_enigo_key(key: KeyTok) -> Key {
    match key {
        KeyTok::Ctrl => Key::Control,
        KeyTok::Alt => Key::Alt,
        KeyTok::Shift => Key::Shift,
        KeyTok::Meta => Key::Meta,
        KeyTok::Enter => Key::Return,
        KeyTok::Tab => Key::Tab,
        KeyTok::Esc => Key::Escape,
        KeyTok::Backspace => Key::Backspace,
        KeyTok::Delete => Key::Delete,
        KeyTok::Space => Key::Space,
        KeyTok::Up => Key::UpArrow,
        KeyTok::Down => Key::DownArrow,
        KeyTok::Left => Key::LeftArrow,
        KeyTok::Right => Key::RightArrow,
        KeyTok::Home => Key::Home,
        KeyTok::End => Key::End,
        KeyTok::PageUp => Key::PageUp,
        KeyTok::PageDown => Key::PageDown,
        KeyTok::F(n) => match n {
            1 => Key::F1,
            2 => Key::F2,
            3 => Key::F3,
            4 => Key::F4,
            5 => Key::F5,
            6 => Key::F6,
            7 => Key::F7,
            8 => Key::F8,
            9 => Key::F9,
            10 => Key::F10,
            11 => Key::F11,
            _ => Key::F12,
        },
        KeyTok::Char(c) => Key::Unicode(c),
    }
}

impl Input {
    pub fn new(settings: &Settings) -> Result<Self> {
        Enigo::new(settings).map(Input).map_err(|e| anyhow!("cannot create input events ({e})"))
    }

    /// The main display's size in the points the mouse uses.
    #[cfg(target_os = "macos")]
    pub fn display_size(&mut self) -> Result<(u32, u32)> {
        let (w, h) = self.0.main_display().map_err(input_err)?;
        Ok((w as u32, h as u32))
    }

    pub fn cursor(&mut self) -> Option<(i32, i32)> {
        self.0.location().ok()
    }

    pub fn mouse_move(&mut self, x: i32, y: i32) -> Result<()> {
        self.0.move_mouse(x, y, Coordinate::Abs).map_err(input_err)
    }

    pub fn click(&mut self, x: i32, y: i32, button: Button, count: u32) -> Result<()> {
        self.mouse_move(x, y)?;
        pause(60);
        for i in 0..count.max(1) {
            if i > 0 {
                pause(70);
            }
            self.0.button(to_enigo_button(button), Direction::Click).map_err(input_err)?;
        }
        Ok(())
    }

    pub fn drag(&mut self, from: (i32, i32), to: (i32, i32)) -> Result<()> {
        self.mouse_move(from.0, from.1)?;
        pause(60);
        self.0.button(enigo::Button::Left, Direction::Press).map_err(input_err)?;
        // Many Mac apps (Finder, sliders, text selection) only begin a drag if
        // the press is held a moment before the pointer moves, and toolkits
        // everywhere ignore a drag that teleports.
        pause(80);
        let steps = 16;
        for i in 1..=steps {
            let x = from.0 + (to.0 - from.0) * i / steps;
            let y = from.1 + (to.1 - from.1) * i / steps;
            self.mouse_move(x, y)?;
            pause(15);
        }
        pause(100);
        self.0.button(enigo::Button::Left, Direction::Release).map_err(input_err)
    }

    /// Positive `dy` scrolls the content up.
    pub fn scroll(&mut self, x: i32, y: i32, dx: i32, dy: i32) -> Result<()> {
        self.mouse_move(x, y)?;
        // enigo: positive scrolls down/right, the opposite of this dy.
        if dy != 0 {
            self.0.scroll(-dy, Axis::Vertical).map_err(input_err)?;
        }
        if dx != 0 {
            self.0.scroll(dx, Axis::Horizontal).map_err(input_err)?;
        }
        Ok(())
    }

    pub fn type_text(&mut self, text: &str) -> Result<()> {
        for (i, line) in text.split('\n').enumerate() {
            if i > 0 {
                self.0.key(Key::Return, Direction::Click).map_err(input_err)?;
            }
            if !line.is_empty() {
                self.0.text(line).map_err(input_err)?;
            }
        }
        Ok(())
    }

    pub fn key(&mut self, combo: &[KeyTok]) -> Result<()> {
        let (modifiers, keys): (Vec<KeyTok>, Vec<KeyTok>) = combo.iter().partition(|k| k.is_modifier());
        for m in &modifiers {
            self.0.key(to_enigo_key(*m), Direction::Press).map_err(input_err)?;
        }
        pause(30);
        let mut result = Ok(());
        for k in &keys {
            result = self.0.key(to_enigo_key(*k), Direction::Click).map_err(input_err);
            if result.is_err() {
                break;
            }
        }
        // Always release, or a failed combo leaves a modifier held down.
        for m in modifiers.iter().rev() {
            let _ = self.0.key(to_enigo_key(*m), Direction::Release);
        }
        result
    }

    pub fn hold(&mut self, keys: &[KeyTok], down: bool) -> Result<()> {
        let direction = if down { Direction::Press } else { Direction::Release };
        for key in keys {
            self.0.key(to_enigo_key(*key), direction).map_err(input_err)?;
        }
        Ok(())
    }
}
