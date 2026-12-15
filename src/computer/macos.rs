//! macOS backend: enigo (CoreGraphics events) for input, `screencapture` for
//! screenshots. The terminal running this needs Accessibility and Screen
//! Recording permission (System Settings › Privacy & Security).

use super::{Button, Computer};
use crate::keys::KeyTok;
use anyhow::{anyhow, bail, Context, Result};
use enigo::{Axis, Coordinate, Direction, Enigo, Key, Keyboard, Mouse, Settings};
use image::RgbImage;
use std::process::Command;
use std::time::Duration;

pub struct MacComputer {
    enigo: Enigo,
    shot_path: std::path::PathBuf,
}

impl MacComputer {
    pub fn new() -> Result<Self> {
        let enigo = Enigo::new(&Settings::default()).map_err(|e| {
            anyhow!("cannot create input events ({e}). Grant this terminal Accessibility permission in System Settings › Privacy & Security › Accessibility, then restart it.")
        })?;
        let shot_path = std::env::temp_dir().join(format!("cua-shot-{}.png", std::process::id()));
        Ok(Self { enigo, shot_path })
    }
}

/// Whether macOS lets this process record the screen. Without it
/// `screencapture` still succeeds but shows only the wallpaper and menu bar.
pub fn screen_recording_allowed() -> bool {
    core_graphics::access::ScreenCaptureAccess.preflight()
}

/// Asks macOS for Screen Recording permission; shows the system prompt the
/// first time. Returns whether it is granted now.
pub fn request_screen_recording() -> bool {
    core_graphics::access::ScreenCaptureAccess.request()
}

impl Drop for MacComputer {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.shot_path);
    }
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

fn input_err(e: enigo::InputError) -> anyhow::Error {
    anyhow!("input event failed: {e}")
}

impl Computer for MacComputer {
    fn platform(&self) -> &'static str {
        "macos"
    }

    fn size(&mut self) -> Result<(u32, u32)> {
        let (w, h) = self.enigo.main_display().map_err(input_err)?;
        Ok((w as u32, h as u32))
    }

    fn screenshot(&mut self) -> Result<RgbImage> {
        // -x: no sound, -m: main display only, -C: include the cursor.
        let status = Command::new("screencapture")
            .args(["-x", "-m", "-C", "-t", "png"])
            .arg(&self.shot_path)
            .status()
            .context("running screencapture")?;
        if !status.success() || !self.shot_path.exists() {
            bail!("screencapture failed. Grant this terminal Screen Recording permission in System Settings › Privacy & Security › Screen & System Audio Recording, then restart it.");
        }
        Ok(image::open(&self.shot_path)?.to_rgb8())
    }

    fn mouse_move(&mut self, x: i32, y: i32) -> Result<()> {
        self.enigo.move_mouse(x, y, Coordinate::Abs).map_err(input_err)
    }

    fn click(&mut self, x: i32, y: i32, button: Button, count: u32) -> Result<()> {
        self.mouse_move(x, y)?;
        std::thread::sleep(Duration::from_millis(60));
        for i in 0..count.max(1) {
            if i > 0 {
                std::thread::sleep(Duration::from_millis(70));
            }
            self.enigo.button(to_enigo_button(button), Direction::Click).map_err(input_err)?;
        }
        Ok(())
    }

    fn drag(&mut self, from: (i32, i32), to: (i32, i32)) -> Result<()> {
        self.mouse_move(from.0, from.1)?;
        std::thread::sleep(Duration::from_millis(60));
        self.enigo.button(enigo::Button::Left, Direction::Press).map_err(input_err)?;
        let steps = 16;
        for i in 1..=steps {
            let x = from.0 + (to.0 - from.0) * i / steps;
            let y = from.1 + (to.1 - from.1) * i / steps;
            self.mouse_move(x, y)?;
            std::thread::sleep(Duration::from_millis(15));
        }
        std::thread::sleep(Duration::from_millis(100));
        self.enigo.button(enigo::Button::Left, Direction::Release).map_err(input_err)
    }

    fn scroll(&mut self, x: i32, y: i32, dx: i32, dy: i32) -> Result<()> {
        self.mouse_move(x, y)?;
        // enigo: positive scrolls down/right, the opposite of this trait's dy.
        if dy != 0 {
            self.enigo.scroll(-dy, Axis::Vertical).map_err(input_err)?;
        }
        if dx != 0 {
            self.enigo.scroll(dx, Axis::Horizontal).map_err(input_err)?;
        }
        Ok(())
    }

    fn type_text(&mut self, text: &str) -> Result<()> {
        for (i, line) in text.split('\n').enumerate() {
            if i > 0 {
                self.enigo.key(Key::Return, Direction::Click).map_err(input_err)?;
            }
            if !line.is_empty() {
                self.enigo.text(line).map_err(input_err)?;
            }
        }
        Ok(())
    }

    fn key(&mut self, combo: &[KeyTok]) -> Result<()> {
        let (modifiers, keys): (Vec<KeyTok>, Vec<KeyTok>) = combo.iter().partition(|k| k.is_modifier());
        for m in &modifiers {
            self.enigo.key(to_enigo_key(*m), Direction::Press).map_err(input_err)?;
        }
        std::thread::sleep(Duration::from_millis(30));
        let mut result = Ok(());
        for k in &keys {
            result = self.enigo.key(to_enigo_key(*k), Direction::Click).map_err(input_err);
            if result.is_err() {
                break;
            }
        }
        // Always release, or a failed combo leaves Command held down.
        for m in modifiers.iter().rev() {
            let _ = self.enigo.key(to_enigo_key(*m), Direction::Release);
        }
        result
    }

    fn hold(&mut self, keys: &[KeyTok], down: bool) -> Result<()> {
        let direction = if down { Direction::Press } else { Direction::Release };
        for key in keys {
            self.enigo.key(to_enigo_key(*key), direction).map_err(input_err)?;
        }
        Ok(())
    }

    fn open(&mut self, target: &str) -> Result<()> {
        let looks_like_path = target.contains('/') || target.contains("://");
        let mut command = Command::new("open");
        if looks_like_path {
            command.arg(target);
        } else {
            command.args(["-a", target]);
        }
        let out = command.output().context("running open")?;
        if !out.status.success() {
            bail!("could not open {target:?}: {}", String::from_utf8_lossy(&out.stderr).trim());
        }
        Ok(())
    }

    fn cursor(&mut self) -> Option<(i32, i32)> {
        self.enigo.location().ok()
    }
}
