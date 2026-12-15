//! X11 backend: xdotool for input, ImageMagick `import` for screenshots. It
//! talks to whichever display it is given, so the benchmark can run one
//! Xvfb per task.

use super::{Button, Computer};
use crate::keys::{xdotool_name, KeyTok};
use anyhow::{bail, Context, Result};
use image::RgbImage;
use std::process::{Command, Stdio};

pub struct X11Computer {
    display: String,
    /// Extra environment for programs `open` starts (HOME, markers).
    pub env: Vec<(String, String)>,
    /// Command prefix for programs `open` starts (the benchmark's privilege drop).
    pub prefix: Vec<String>,
}

impl X11Computer {
    pub fn new(display: impl Into<String>) -> Self {
        Self { display: display.into(), env: Vec::new(), prefix: Vec::new() }
    }

    pub fn from_env() -> Result<Self> {
        let display = std::env::var("DISPLAY").context("DISPLAY is not set: no X11 screen to control")?;
        Ok(Self::new(display))
    }

    fn xdotool(&self, args: &[&str]) -> Result<String> {
        let out =
            Command::new("xdotool").args(args).env("DISPLAY", &self.display).output().context("running xdotool (is it installed?)")?;
        if !out.status.success() {
            // Never echo what was typed: it may be a password.
            let shown: Vec<&str> = if args.first() == Some(&"type") { vec!["type", "(text hidden)"] } else { args.to_vec() };
            bail!("xdotool {:?} failed: {}", shown, String::from_utf8_lossy(&out.stderr).trim());
        }
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    }
}

fn button_number(button: Button) -> &'static str {
    match button {
        Button::Left => "1",
        Button::Middle => "2",
        Button::Right => "3",
    }
}

impl Computer for X11Computer {
    fn platform(&self) -> &'static str {
        "linux"
    }

    fn size(&mut self) -> Result<(u32, u32)> {
        let out = self.xdotool(&["getdisplaygeometry"])?;
        let mut parts = out.split_whitespace().map(|p| p.parse::<u32>());
        match (parts.next(), parts.next()) {
            (Some(Ok(w)), Some(Ok(h))) => Ok((w, h)),
            _ => bail!("unexpected xdotool getdisplaygeometry output {out:?}"),
        }
    }

    fn screenshot(&mut self) -> Result<RgbImage> {
        // Raw pixels: compressing a PNG here only to decode it again cost
        // more than the capture itself, twice or more every step.
        let (width, height) = self.size()?;
        let out = Command::new("import")
            .args(["-window", "root", "-depth", "8", "rgb:-"])
            .env("DISPLAY", &self.display)
            .output()
            .context("running import (ImageMagick)")?;
        if !out.status.success() {
            bail!("import failed: {}", String::from_utf8_lossy(&out.stderr).trim());
        }
        let bytes = out.stdout.len();
        RgbImage::from_raw(width, height, out.stdout)
            .with_context(|| format!("import returned {bytes} bytes for a {width}x{height} screen"))
    }

    fn mouse_move(&mut self, x: i32, y: i32) -> Result<()> {
        self.xdotool(&["mousemove", &x.to_string(), &y.to_string()]).map(drop)
    }

    fn click(&mut self, x: i32, y: i32, button: Button, count: u32) -> Result<()> {
        self.mouse_move(x, y)?;
        std::thread::sleep(std::time::Duration::from_millis(40));
        let count = count.max(1).to_string();
        self.xdotool(&["click", "--repeat", &count, "--delay", "90", button_number(button)]).map(drop)
    }

    fn drag(&mut self, from: (i32, i32), to: (i32, i32)) -> Result<()> {
        self.mouse_move(from.0, from.1)?;
        self.xdotool(&["mousedown", "1"])?;
        // Intermediate moves: toolkits ignore a drag that teleports.
        let steps = 12;
        for i in 1..=steps {
            let x = from.0 + (to.0 - from.0) * i / steps;
            let y = from.1 + (to.1 - from.1) * i / steps;
            self.mouse_move(x, y)?;
            std::thread::sleep(std::time::Duration::from_millis(15));
        }
        std::thread::sleep(std::time::Duration::from_millis(80));
        self.xdotool(&["mouseup", "1"]).map(drop)
    }

    fn scroll(&mut self, x: i32, y: i32, dx: i32, dy: i32) -> Result<()> {
        self.mouse_move(x, y)?;
        for (amount, positive, negative) in [(dy, "4", "5"), (dx, "6", "7")] {
            if amount != 0 {
                let button = if amount > 0 { positive } else { negative };
                let count = amount.unsigned_abs().to_string();
                self.xdotool(&["click", "--repeat", &count, "--delay", "20", button])?;
            }
        }
        Ok(())
    }

    fn type_text(&mut self, text: &str) -> Result<()> {
        // xdotool types "\n" as Return only on some layouts; send it as a key.
        for (i, line) in text.split('\n').enumerate() {
            if i > 0 {
                self.xdotool(&["key", "Return"])?;
            }
            if !line.is_empty() {
                self.xdotool(&["type", "--delay", "10", "--", line])?;
            }
        }
        Ok(())
    }

    fn key(&mut self, combo: &[KeyTok]) -> Result<()> {
        let names: Vec<String> = combo.iter().copied().map(xdotool_name).collect();
        self.xdotool(&["key", &names.join("+")]).map(drop)
    }

    fn hold(&mut self, keys: &[KeyTok], down: bool) -> Result<()> {
        let verb = if down { "keydown" } else { "keyup" };
        for key in keys {
            self.xdotool(&[verb, &xdotool_name(*key)])?;
        }
        Ok(())
    }

    fn open(&mut self, target: &str) -> Result<()> {
        let looks_like_path = target.contains('/') || target.contains("://");
        let command = if looks_like_path { format!("xdg-open {}", shell_quote(target)) } else { target.to_ascii_lowercase() };
        let mut argv: Vec<&str> = self.prefix.iter().map(String::as_str).collect();
        argv.extend(["setsid", "sh", "-c", &command]);
        let home = self.env.iter().find(|(k, _)| k == "HOME").map(|(_, v)| v.clone());
        let mut child = Command::new(argv[0]);
        if let Some(home) = home {
            child.current_dir(home);
        }
        child
            .args(&argv[1..])
            .env("DISPLAY", &self.display)
            .envs(self.env.iter().cloned())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .with_context(|| format!("starting {command:?}"))?;
        Ok(())
    }

    fn cursor(&mut self) -> Option<(i32, i32)> {
        let out = self.xdotool(&["getmouselocation", "--shell"]).ok()?;
        let field = |name: &str| out.lines().find_map(|l| l.strip_prefix(name)).and_then(|v| v.trim().parse::<i32>().ok());
        Some((field("X=")?, field("Y=")?))
    }
}

pub fn shell_quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', "'\\''"))
}
