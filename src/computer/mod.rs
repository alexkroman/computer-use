//! The screen, mouse and keyboard the agent drives. One trait, two backends:
//! X11 (xdotool) for the Linux benchmark, CoreGraphics (enigo) for the Mac.

use crate::keys::KeyTok;
use anyhow::Result;
use image::RgbImage;

#[cfg(target_os = "linux")]
pub mod linux;
#[cfg(target_os = "macos")]
pub mod macos;
pub mod mask;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    Left,
    Right,
    Middle,
}

/// Coordinates are logical screen points: on a Retina Mac that is half the
/// screenshot's pixel size, and `size` is what the mouse uses.
pub trait Computer {
    fn platform(&self) -> &'static str;
    fn size(&mut self) -> Result<(u32, u32)>;
    fn screenshot(&mut self) -> Result<RgbImage>;
    fn mouse_move(&mut self, x: i32, y: i32) -> Result<()>;
    fn click(&mut self, x: i32, y: i32, button: Button, count: u32) -> Result<()>;
    fn drag(&mut self, from: (i32, i32), to: (i32, i32)) -> Result<()>;
    /// Positive `dy` scrolls the content up (towards the top of the page).
    fn scroll(&mut self, x: i32, y: i32, dx: i32, dy: i32) -> Result<()>;
    fn type_text(&mut self, text: &str) -> Result<()>;
    fn key(&mut self, combo: &[KeyTok]) -> Result<()>;
    /// Presses keys without releasing them (`down`), or releases them.
    fn hold(&mut self, keys: &[KeyTok], down: bool) -> Result<()>;
    /// Opens an application by name, or a file or URL with its default app.
    fn open(&mut self, target: &str) -> Result<()>;
    /// The pointer's position, when the platform can report it.
    fn cursor(&mut self) -> Option<(i32, i32)>;
}

/// The computer this process runs on.
pub fn local() -> Result<Box<dyn Computer>> {
    #[cfg(target_os = "linux")]
    {
        Ok(Box::new(linux::X11Computer::from_env()?))
    }
    #[cfg(target_os = "macos")]
    {
        Ok(Box::new(macos::MacComputer::new()?))
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        anyhow::bail!("unsupported platform")
    }
}
