//! X11 backend: enigo for input and a GetImage request for screenshots. It
//! talks to whichever display it is given, so the benchmark can run one
//! Xvfb per task.

use super::{input::Input, Button, Computer};
use crate::keys::KeyTok;
use anyhow::{bail, Context, Result};
use image::RgbImage;
use std::process::{Command, Stdio};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{ConnectionExt, ImageFormat};
use x11rb::rust_connection::RustConnection;

pub struct X11Computer {
    display: String,
    input: Input,
    /// For screenshots.
    connection: RustConnection,
    screen: usize,
    /// Extra environment for programs `open` starts (HOME, markers).
    pub env: Vec<(String, String)>,
    /// Command prefix for programs `open` starts (the benchmark's privilege drop).
    pub prefix: Vec<String>,
}

impl X11Computer {
    pub fn new(display: impl Into<String>) -> Result<Self> {
        let display = display.into();
        let settings = enigo::Settings { x11_display: Some(display.clone()), ..enigo::Settings::default() };
        let input = Input::new(&settings).with_context(|| format!("connecting to the X11 display {display}"))?;
        let (connection, screen) =
            RustConnection::connect(Some(&display)).with_context(|| format!("connecting to the X11 display {display}"))?;
        Ok(Self { display, input, connection, screen, env: Vec::new(), prefix: Vec::new() })
    }

    pub fn from_env() -> Result<Self> {
        let display = std::env::var("DISPLAY").context("DISPLAY is not set: no X11 screen to control")?;
        Self::new(display)
    }
}

impl Computer for X11Computer {
    fn platform(&self) -> &'static str {
        "linux"
    }

    fn size(&mut self) -> Result<(u32, u32)> {
        let screen = &self.connection.setup().roots[self.screen];
        Ok((screen.width_in_pixels as u32, screen.height_in_pixels as u32))
    }

    fn screenshot(&mut self) -> Result<RgbImage> {
        let setup = self.connection.setup();
        let screen = &setup.roots[self.screen];
        let (width, height) = (screen.width_in_pixels, screen.height_in_pixels);
        let image = self
            .connection
            .get_image(ImageFormat::Z_PIXMAP, screen.root, 0, 0, width, height, !0)?
            .reply()
            .context("reading the screen")?;
        // True-colour X servers send 4 bytes a pixel: blue, green, red and
        // padding on a little-endian server, the reverse on a big-endian one.
        let pixels = width as usize * height as usize;
        if image.depth < 24 || image.data.len() != pixels * 4 {
            bail!("unsupported screen format: depth {} with {} bytes for {width}x{height}", image.depth, image.data.len());
        }
        let little_endian = setup.image_byte_order == x11rb::protocol::xproto::ImageOrder::LSB_FIRST;
        let mut rgb = Vec::with_capacity(pixels * 3);
        for pixel in image.data.as_chunks::<4>().0 {
            if little_endian {
                rgb.extend_from_slice(&[pixel[2], pixel[1], pixel[0]]);
            } else {
                rgb.extend_from_slice(&[pixel[1], pixel[2], pixel[3]]);
            }
        }
        RgbImage::from_raw(width as u32, height as u32, rgb).context("building the screenshot")
    }

    fn mouse_move(&mut self, x: i32, y: i32) -> Result<()> {
        self.input.mouse_move(x, y)
    }

    fn click(&mut self, x: i32, y: i32, button: Button, count: u32) -> Result<()> {
        self.input.click(x, y, button, count)
    }

    fn drag(&mut self, from: (i32, i32), to: (i32, i32)) -> Result<()> {
        self.input.drag(from, to)
    }

    fn scroll(&mut self, x: i32, y: i32, dx: i32, dy: i32) -> Result<()> {
        self.input.scroll(x, y, dx, dy)
    }

    fn type_text(&mut self, text: &str) -> Result<()> {
        self.input.type_text(text)
    }

    fn key(&mut self, combo: &[KeyTok]) -> Result<()> {
        self.input.key(combo)
    }

    fn hold(&mut self, keys: &[KeyTok], down: bool) -> Result<()> {
        self.input.hold(keys, down)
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

    fn run_code(&mut self, code: &str, limit: std::time::Duration) -> Result<String> {
        // As the same user, in the same home and on the same display as the
        // programs the agent opens.
        let mut argv: Vec<&str> = self.prefix.iter().map(String::as_str).collect();
        argv.extend(["sh", "-c", code]);
        let mut command = Command::new(argv[0]);
        if let Some((_, home)) = self.env.iter().find(|(k, _)| k == "HOME") {
            command.current_dir(home);
        }
        command.args(&argv[1..]).env("DISPLAY", &self.display).envs(self.env.iter().cloned());
        super::run_with_limit(command, limit).context("running the script")
    }

    fn focus_window(&mut self, name: &str) -> Result<()> {
        let wmctrl = |args: &[&str]| Command::new("wmctrl").args(args).env("DISPLAY", &self.display).output();
        // By title first, then by the window's class (the program's name).
        for by in [&["-a", name][..], &["-x", "-a", name][..]] {
            if wmctrl(by).context("running wmctrl (is it installed?)")?.status.success() {
                return Ok(());
            }
        }
        let open = wmctrl(&["-l"]).map(|out| String::from_utf8_lossy(&out.stdout).into_owned()).unwrap_or_default();
        let titles: Vec<&str> = open.lines().filter_map(|line| line.splitn(4, ' ').nth(3)).map(str::trim).collect();
        bail!("no open window has {name:?} in its title; the open windows are: {}", titles.join("; "))
    }

    fn cursor(&mut self) -> Option<(i32, i32)> {
        self.input.cursor()
    }
}

pub fn shell_quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', "'\\''"))
}
