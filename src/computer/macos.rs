//! macOS backend: enigo (CoreGraphics events) for input, `screencapture` for
//! screenshots. The terminal running this needs Accessibility and Screen
//! Recording permission (System Settings › Privacy & Security).

use super::{input::Input, mask, Button, Computer};
use crate::keys::KeyTok;
use anyhow::{bail, Context, Result};
use image::RgbImage;
use std::process::Command;

pub struct MacComputer {
    input: Input,
    shot_path: std::path::PathBuf,
    /// This process and its ancestors: whichever of them owns a window (the
    /// terminal app) has that window greyed out of screenshots.
    own_pids: Vec<i64>,
}

impl MacComputer {
    pub fn new() -> Result<Self> {
        let input = Input::new(&enigo::Settings::default()).context(
            "Grant this terminal Accessibility permission in System Settings › Privacy & Security › Accessibility, then restart it",
        )?;
        let shot_path = std::env::temp_dir().join(format!("cua-shot-{}.png", std::process::id()));
        // CUA_SHOW_OWN_WINDOW=1 leaves the console visible, for debugging.
        let own_pids = if std::env::var("CUA_SHOW_OWN_WINDOW").is_ok_and(|v| v == "1") { Vec::new() } else { own_processes() };
        Ok(Self { input, shot_path, own_pids })
    }
}

/// This process and the chain of processes that started it, up to launchd.
fn own_processes() -> Vec<i64> {
    let me = std::process::id() as i64;
    let Ok(out) = Command::new("ps").args(["-A", "-o", "pid=,ppid="]).output() else {
        return vec![me];
    };
    let parents: Vec<(i64, i64)> = String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace().map(|f| f.parse::<i64>());
            Some((fields.next()?.ok()?, fields.next()?.ok()?))
        })
        .collect();
    mask::ancestry(me, &parents)
}

/// The window server's on-screen windows, front to back.
fn on_screen_windows() -> Vec<mask::Window> {
    use core_foundation::base::{CFType, TCFType};
    use core_foundation::dictionary::{CFDictionary, CFDictionaryRef};
    use core_foundation::number::CFNumber;
    use core_foundation::string::CFString;
    use core_graphics::window::{copy_window_info, kCGNullWindowID, kCGWindowListExcludeDesktopElements, kCGWindowListOptionOnScreenOnly};

    let Some(list) = copy_window_info(kCGWindowListOptionOnScreenOnly | kCGWindowListExcludeDesktopElements, kCGNullWindowID) else {
        return Vec::new();
    };
    let number = |dict: &CFDictionary<CFString, CFType>, key: &'static str| -> Option<f64> {
        dict.find(CFString::from_static_string(key))?.downcast::<CFNumber>()?.to_f64()
    };
    list.iter()
        .filter_map(|item| {
            // SAFETY: CGWindowListCopyWindowInfo returns an array of dictionaries
            // keyed by strings; the array keeps each one alive while we read it.
            let dict: CFDictionary<CFString, CFType> = unsafe { CFDictionary::wrap_under_get_rule(*item as CFDictionaryRef) };
            let bounds = dict.find(CFString::from_static_string("kCGWindowBounds"))?.downcast::<CFDictionary>()?;
            // SAFETY: the bounds dictionary also has string keys and number values.
            let bounds: CFDictionary<CFString, CFType> = unsafe { CFDictionary::wrap_under_get_rule(bounds.as_concrete_TypeRef()) };
            Some(mask::Window {
                pid: number(&dict, "kCGWindowOwnerPID")? as i64,
                layer: number(&dict, "kCGWindowLayer")? as i64,
                alpha: number(&dict, "kCGWindowAlpha").unwrap_or(1.0),
                bounds: mask::Rect {
                    x: number(&bounds, "X")?,
                    y: number(&bounds, "Y")?,
                    w: number(&bounds, "Width")?,
                    h: number(&bounds, "Height")?,
                },
            })
        })
        .collect()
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

#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    static kAXTrustedCheckOptionPrompt: core_foundation::string::CFStringRef;
    fn AXIsProcessTrustedWithOptions(options: core_foundation::dictionary::CFDictionaryRef) -> u8;
}

/// Whether macOS lets this process send mouse and keyboard events. Without it
/// the events are dropped without any error. With `prompt`, macOS also shows
/// its dialog pointing at the Accessibility settings, if access is not granted.
pub fn accessibility_allowed(prompt: bool) -> bool {
    use core_foundation::base::TCFType;
    use core_foundation::boolean::CFBoolean;
    use core_foundation::dictionary::CFDictionary;
    use core_foundation::string::CFString;

    // SAFETY: the key is a constant CFString exported by ApplicationServices,
    // and the dictionary stays alive for the duration of the call.
    unsafe {
        let key = CFString::wrap_under_get_rule(kAXTrustedCheckOptionPrompt);
        let options = CFDictionary::from_CFType_pairs(&[(key, CFBoolean::from(prompt))]);
        AXIsProcessTrustedWithOptions(options.as_concrete_TypeRef()) != 0
    }
}

impl Drop for MacComputer {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.shot_path);
    }
}

impl Computer for MacComputer {
    fn platform(&self) -> &'static str {
        "macos"
    }

    fn size(&mut self) -> Result<(u32, u32)> {
        self.input.display_size()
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
        let mut shot = image::open(&self.shot_path)?.to_rgb8();
        if !self.own_pids.is_empty() {
            let areas = mask::own_visible_areas(&on_screen_windows(), &self.own_pids);
            if !areas.is_empty() {
                let points_wide = self.size()?.0.max(1) as f64;
                let scale = shot.width() as f64 / points_wide;
                mask::paint(&mut shot, &areas, scale);
            }
        }
        Ok(shot)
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

    fn run_code(&mut self, code: &str, limit: std::time::Duration) -> Result<String> {
        let mut command = Command::new("/bin/sh");
        command.args(["-c", code]);
        if let Some(home) = std::env::var_os("HOME") {
            command.current_dir(home);
        }
        super::run_with_limit(command, limit).context("running the script")
    }

    fn focus_window(&mut self, name: &str) -> Result<()> {
        // A window whose title contains the name, else an application whose
        // name does. The name is passed as an argument, never spliced into
        // the script.
        const SCRIPT: &str = r#"on run argv
  set wanted to item 1 of argv
  tell application "System Events"
    repeat with p in (application processes whose background only is false)
      repeat with w in windows of p
        if name of w contains wanted then
          perform action "AXRaise" of w
          set frontmost of p to true
          return "ok"
        end if
      end repeat
    end repeat
    repeat with p in (application processes whose background only is false)
      if name of p contains wanted then
        set frontmost of p to true
        return "ok"
      end if
    end repeat
  end tell
  return "none"
end run"#;
        let out = Command::new("osascript").args(["-e", SCRIPT, name]).output().context("running osascript")?;
        if !out.status.success() {
            bail!("could not switch windows: {}", String::from_utf8_lossy(&out.stderr).trim());
        }
        if String::from_utf8_lossy(&out.stdout).trim() != "ok" {
            bail!("no open window or application has {name:?} in its name");
        }
        Ok(())
    }

    fn cursor(&mut self) -> Option<(i32, i32)> {
        self.input.cursor()
    }
}
