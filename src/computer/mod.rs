//! The screen, mouse and keyboard the agent drives. One trait, two backends:
//! X11 for the Linux benchmark and the Mac, with the mouse and keyboard
//! going through enigo on both.

use crate::keys::KeyTok;
use anyhow::Result;
use image::RgbImage;

#[cfg(any(target_os = "linux", target_os = "macos"))]
mod input;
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
    /// Runs a shell script on the computer and returns what it printed
    /// (output and errors together), stopping it after `limit`.
    fn run_code(&mut self, code: &str, limit: std::time::Duration) -> Result<String> {
        let _ = (code, limit);
        anyhow::bail!("running code is not supported here")
    }
    /// Brings an open window to the front, by part of its title or by its
    /// application's name.
    fn focus_window(&mut self, name: &str) -> Result<()> {
        anyhow::bail!("switching to the window {name:?} is not supported here")
    }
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

/// Runs `command` to the end or to `limit`, and returns its output and
/// errors as one text. A script that runs over is killed, and the text says
/// so.
pub fn run_with_limit(mut command: std::process::Command, limit: std::time::Duration) -> Result<String> {
    use std::io::Read;
    use std::process::Stdio;
    // Its own process group, so that stopping it stops what it started too.
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    let mut child = command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
    // Read both pipes as they fill, or a chatty script blocks on a full one.
    let mut readers = Vec::new();
    for pipe in
        [child.stdout.take().map(|p| Box::new(p) as Box<dyn Read + Send>), child.stderr.take().map(|p| Box::new(p) as Box<dyn Read + Send>)]
    {
        readers.push(std::thread::spawn(move || {
            let mut text = Vec::new();
            if let Some(mut pipe) = pipe {
                let _ = pipe.read_to_end(&mut text);
            }
            String::from_utf8_lossy(&text).into_owned()
        }));
    }
    let started = std::time::Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break Some(status);
        }
        if started.elapsed() >= limit {
            let _ = std::process::Command::new("sh").args(["-c", &format!("kill -s KILL -- -{}", child.id())]).status();
            let _ = child.kill();
            let _ = child.wait();
            break None;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    };
    let mut text = String::new();
    for reader in readers {
        text.push_str(&reader.join().unwrap_or_default());
    }
    match status {
        None => text.push_str(&format!("\n(stopped: still running after {} seconds)", limit.as_secs())),
        Some(status) if !status.success() => text.push_str(&format!("\n(exit status {})", status.code().unwrap_or(-1))),
        Some(_) => {}
    }
    Ok(text.trim().to_string())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::process::Command;
    use std::time::Duration;

    fn sh(script: &str) -> Command {
        let mut command = Command::new("sh");
        command.args(["-c", script]);
        command
    }

    #[test]
    fn a_script_returns_its_output_and_errors() {
        let text = run_with_limit(sh("echo out; echo err >&2; exit 3"), Duration::from_secs(5)).unwrap();
        assert!(text.contains("out") && text.contains("err") && text.contains("exit status 3"), "{text}");
    }

    #[test]
    fn a_script_that_runs_over_is_stopped_with_what_it_started() {
        let started = std::time::Instant::now();
        let text = run_with_limit(sh("echo begun; sleep 30 & sleep 30"), Duration::from_millis(300)).unwrap();
        assert!(started.elapsed() < Duration::from_secs(5), "it was not stopped");
        assert!(text.contains("begun") && text.contains("stopped"), "{text}");
    }
}
