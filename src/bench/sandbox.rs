//! One task's machine: an Xvfb display, a window manager and an empty home
//! directory. The stand-in for OSWorld's VM snapshot restore.

use super::Step;
use crate::computer::linux::shell_quote;
use anyhow::{anyhow, bail, Context, Result};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// The unprivileged account sandboxed programs run as when the harness
/// itself is root. Without it an agent with a terminal can change the host:
/// one run installed packages and started system daemons.
const SANDBOX_USER: &str = "cuabench";

fn running_as_root() -> bool {
    use std::os::unix::fs::MetadataExt;
    std::fs::metadata("/proc/self").map(|m| m.uid() == 0).unwrap_or(false)
}

/// The command prefix that drops to the sandbox user, creating the account
/// on first use. Empty when the harness is not root.
fn privilege_drop() -> Result<Vec<String>> {
    if !running_as_root() {
        return Ok(Vec::new());
    }
    let exists = Command::new("id").arg(SANDBOX_USER).stdout(Stdio::null()).stderr(Stdio::null()).status()?.success();
    if !exists {
        let made = Command::new("useradd").args(["--no-create-home", "--shell", "/bin/sh", SANDBOX_USER]).status()?;
        // Another task may have created it in the meantime.
        if !made.success() && !Command::new("id").arg(SANDBOX_USER).stdout(Stdio::null()).status()?.success() {
            bail!("could not create the sandbox user {SANDBOX_USER}");
        }
    }
    Ok(["setpriv", "--reuid", SANDBOX_USER, "--regid", SANDBOX_USER, "--init-groups", "--no-new-privs", "--"]
        .iter()
        .map(|s| s.to_string())
        .collect())
}

pub struct Sandbox {
    /// Prepended to every command so it runs as the sandbox user.
    pub prefix: Vec<String>,
    pub display: String,
    pub home: PathBuf,
    pub port: u32,
    fixtures: PathBuf,
    marker: String,
    dbus_address: Option<String>,
}

const OFFICE_SETTINGS: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<oor:items xmlns:oor="http://openoffice.org/2001/registry" xmlns:xs="http://www.w3.org/2001/XMLSchema" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance">
<item oor:path="/org.openoffice.Office.Common/Misc"><prop oor:name="ShowTipOfTheDay" oor:op="fuse"><value>false</value></prop></item>
<item oor:path="/org.openoffice.Office.Common/Misc"><prop oor:name="FirstRun" oor:op="fuse"><value>false</value></prop></item>
<item oor:path="/org.openoffice.Setup/Office"><prop oor:name="ooSetupInstCompleted" oor:op="fuse"><value>true</value></prop></item>
<item oor:path="/org.openoffice.Office.Recovery/RecoveryInfo"><prop oor:name="Enabled" oor:op="fuse"><value>false</value></prop></item>
</oor:items>
"#;

const CHROME_CANDIDATES: &[&str] = &["chromium", "chromium-browser", "google-chrome"];

fn find_chrome() -> Option<PathBuf> {
    if let Ok(path) = std::env::var("CUA_CHROME") {
        return Some(PathBuf::from(path));
    }
    // Playwright's bundled browser, when the image ships one.
    if let Ok(entries) = std::fs::read_dir("/opt/pw-browsers") {
        let mut dirs: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
        dirs.sort();
        for dir in dirs.into_iter().rev() {
            let name = dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            if name.starts_with("chromium-") {
                for sub in ["chrome-linux/chrome", "chrome-linux64/chrome"] {
                    let candidate = dir.join(sub);
                    if candidate.exists() {
                        return Some(candidate);
                    }
                }
            }
        }
    }
    for name in CHROME_CANDIDATES {
        let out = Command::new("sh").args(["-c", &format!("command -v {name}")]).output().ok()?;
        let path = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if out.status.success() && !path.is_empty() {
            return Some(PathBuf::from(path));
        }
    }
    None
}

impl Sandbox {
    pub fn start(out_dir: &Path, slot: u32, screen: (u32, u32), fixtures: &Path) -> Result<Self> {
        let home = out_dir.join("home");
        if home.exists() {
            std::fs::remove_dir_all(&home).ok();
        }
        for sub in ["Desktop", "Documents", "Downloads", ".config", "bin"] {
            std::fs::create_dir_all(home.join(sub))?;
        }
        let home = home.canonicalize()?;

        // A display number nobody is using.
        let mut number = 100 + slot * 3;
        while Path::new(&format!("/tmp/.X11-unix/X{number}")).exists() || Path::new(&format!("/tmp/.X{number}-lock")).exists() {
            number += 1;
        }
        let mut sandbox = Sandbox {
            prefix: privilege_drop()?,
            display: format!(":{number}"),
            home,
            port: 18000 + number,
            fixtures: fixtures.canonicalize().unwrap_or_else(|_| fixtures.to_path_buf()),
            marker: format!("cua-{}-{number}", std::process::id()),
            dbus_address: None,
        };

        // Browser shim: tasks and the agent can both say "chromium".
        if let Some(chrome) = find_chrome() {
            let shim = format!(
                "#!/bin/sh\nexec {} --no-sandbox --no-first-run --no-default-browser-check --disable-gpu --disable-dev-shm-usage --password-store=basic --disable-features=Translate,MediaRouter --user-data-dir=\"$HOME/.chrome-profile\" \"$@\"\n",
                shell_quote(&chrome.to_string_lossy())
            );
            for name in CHROME_CANDIDATES {
                let path = sandbox.home.join("bin").join(name);
                std::fs::write(&path, &shim)?;
                Command::new("chmod").arg("+x").arg(&path).status()?;
            }
        }

        // LibreOffice: no first-run wizard, tip of the day or crash recovery.
        let office = sandbox.home.join(".config/libreoffice/4/user");
        std::fs::create_dir_all(&office)?;
        std::fs::write(office.join("registrymodifications.xcu"), OFFICE_SETTINGS)?;

        sandbox.own(&sandbox.home);
        let geometry = format!("{}x{}x24", screen.0, screen.1);
        sandbox.spawn_raw("Xvfb", &[&sandbox.display, "-screen", "0", &geometry, "-nolisten", "tcp", "-ac"])?;
        let socket = format!("/tmp/.X11-unix/X{number}");
        let deadline = Instant::now() + Duration::from_secs(10);
        while !Path::new(&socket).exists() {
            if Instant::now() > deadline {
                bail!("Xvfb did not start on {}", sandbox.display);
            }
            std::thread::sleep(Duration::from_millis(50));
        }

        // A session bus, so GTK apps and the file manager behave as on a desktop.
        if let Ok(out) = sandbox.command("dbus-daemon").args(["--session", "--fork", "--print-address=1"]).output()
        {
            let address = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !address.is_empty() {
                sandbox.dbus_address = Some(address);
            }
        }
        sandbox.shell("xsetroot -solid '#31506b'")?;
        sandbox.launch("openbox")?;
        sandbox.launch("tint2")?;
        std::thread::sleep(Duration::from_millis(400));
        Ok(sandbox)
    }

    /// Environment for everything that runs inside the sandbox.
    pub fn env(&self) -> Vec<(String, String)> {
        let home = self.home.to_string_lossy().into_owned();
        let path = format!("{home}/bin:{}", std::env::var("PATH").unwrap_or_default());
        let mut env = vec![
            ("DISPLAY".to_string(), self.display.clone()),
            ("HOME".to_string(), home.clone()),
            ("PATH".to_string(), path),
            ("XDG_CONFIG_HOME".to_string(), format!("{home}/.config")),
            ("XDG_DATA_HOME".to_string(), format!("{home}/.local/share")),
            ("XDG_CACHE_HOME".to_string(), format!("{home}/.cache")),
            ("XDG_DOWNLOAD_DIR".to_string(), format!("{home}/Downloads")),
            ("CUA_SANDBOX".to_string(), self.marker.clone()),
            ("CUA_PORT".to_string(), self.port.to_string()),
            ("CUA_FIXTURES".to_string(), self.fixtures.to_string_lossy().into_owned()),
            ("NO_AT_BRIDGE".to_string(), "1".to_string()),
            // Local pages must not go through the outbound proxy.
            ("no_proxy".to_string(), "localhost,127.0.0.1".to_string()),
            ("NO_PROXY".to_string(), "localhost,127.0.0.1".to_string()),
        ];
        if let Some(address) = &self.dbus_address {
            env.push(("DBUS_SESSION_BUS_ADDRESS".to_string(), address.clone()));
        }
        env
    }

    /// A command that runs inside the sandbox: as the sandbox user, with its
    /// environment and home directory.
    fn command(&self, program: &str) -> Command {
        let mut command = match self.prefix.split_first() {
            Some((first, rest)) => {
                let mut c = Command::new(first);
                c.args(rest).arg(program);
                c
            }
            None => Command::new(program),
        };
        command.envs(self.env()).current_dir(&self.home).stdin(Stdio::null());
        command
    }

    /// Hands files the harness wrote over to the sandbox user.
    fn own(&self, path: &Path) {
        if !self.prefix.is_empty() {
            let _ = Command::new("chown").args(["-R", &format!("{SANDBOX_USER}:{SANDBOX_USER}")]).arg(path).status();
        }
    }

    fn spawn_raw(&self, program: &str, args: &[&str]) -> Result<()> {
        self.command(program)
            .args(args)
            .envs(self.env())
            .current_dir(&self.home)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .with_context(|| format!("starting {program}"))?;
        Ok(())
    }

    /// Starts a long-running program and returns at once.
    pub fn launch(&self, command: &str) -> Result<()> {
        self.spawn_raw("setsid", &["sh", "-c", command])
    }

    /// Runs a shell command to completion and returns its stdout.
    pub fn shell(&self, command: &str) -> Result<String> {
        let out = self
            .command("timeout")
            .args(["60", "sh", "-c", command])
            .output()
            .with_context(|| format!("running {command:?}"))?;
        if !out.status.success() {
            bail!(
                "{command:?} exited with {}: {}",
                out.status,
                String::from_utf8_lossy(&out.stderr).trim()
            );
        }
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    }

    /// Like `shell`, but a failing command yields its output, not an error:
    /// evaluators often probe for things that may not exist.
    pub fn probe(&self, command: &str) -> String {
        self.command("timeout")
            .args(["60", "sh", "-c", command])
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
            .unwrap_or_default()
    }

    /// Expands a leading `~/` against the sandbox home.
    pub fn path(&self, raw: &str) -> PathBuf {
        match raw.strip_prefix("~/") {
            Some(rest) => self.home.join(rest),
            None if raw == "~" => self.home.clone(),
            None => PathBuf::from(raw),
        }
    }

    pub fn run_steps(&self, steps: &[Step]) -> Result<()> {
        for step in steps {
            let p = &step.parameters;
            let text = |key: &str| -> Result<String> {
                match p.get(key) {
                    Some(Value::String(s)) => Ok(s.clone()),
                    // OSWorld writes commands as argv lists.
                    Some(Value::Array(items)) => Ok(items
                        .iter()
                        .filter_map(Value::as_str)
                        .map(shell_quote)
                        .collect::<Vec<_>>()
                        .join(" ")),
                    _ => Err(anyhow!("{} step needs {key:?}", step.kind)),
                }
            };
            match step.kind.as_str() {
                "execute" | "command" => {
                    self.shell(&text("command")?)?;
                }
                "launch" => {
                    self.launch(&text("command")?)?;
                    let wait = p.get("wait").and_then(Value::as_f64).unwrap_or(2.0);
                    std::thread::sleep(Duration::from_secs_f64(wait));
                }
                "sleep" => {
                    let seconds = p.get("seconds").and_then(Value::as_f64).unwrap_or(1.0);
                    std::thread::sleep(Duration::from_secs_f64(seconds));
                }
                "write_file" => {
                    let path = self.path(&text("path")?);
                    if let Some(parent) = path.parent() {
                        std::fs::create_dir_all(parent)?;
                    }
                    std::fs::write(&path, text("content")?)?;
                    self.own(&self.home);
                }
                // OSWorld's `download` fetches a fixture; here it is copied
                // from the fixtures directory, so tasks need no network.
                "download" | "copy_fixture" => {
                    let files = p.get("files").and_then(Value::as_array).cloned().unwrap_or_default();
                    for file in files {
                        let from = file.get("fixture").and_then(Value::as_str).ok_or_else(|| anyhow!("file needs \"fixture\""))?;
                        let to = file.get("path").and_then(Value::as_str).ok_or_else(|| anyhow!("file needs \"path\""))?;
                        let to = self.path(to);
                        if let Some(parent) = to.parent() {
                            std::fs::create_dir_all(parent)?;
                        }
                        std::fs::copy(self.fixtures.join(from), &to)
                            .with_context(|| format!("copying fixture {from}"))?;
                    }
                    self.own(&self.home);
                }
                "open" => {
                    self.launch(&format!("xdg-open {}", shell_quote(&self.path(&text("path")?).to_string_lossy())))?;
                    std::thread::sleep(Duration::from_secs(2));
                }
                "activate_window" => {
                    let name = text("window_name")?;
                    let _ = self.shell(&format!("wmctrl -a {}", shell_quote(&name)));
                }
                other => bail!("unknown config step type {other:?}"),
            }
        }
        Ok(())
    }

    /// Kills every process started inside this sandbox.
    fn kill_all(&self) {
        let needle = format!("CUA_SANDBOX={}", self.marker);
        let Ok(entries) = std::fs::read_dir("/proc") else { return };
        let mut pids = Vec::new();
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let Ok(pid) = name.parse::<u32>() else { continue };
            if pid == std::process::id() {
                continue;
            }
            if let Ok(environ) = std::fs::read(entry.path().join("environ")) {
                if environ.split(|b| *b == 0).any(|var| var == needle.as_bytes()) {
                    pids.push(pid.to_string());
                }
            }
        }
        if !pids.is_empty() {
            let _ = Command::new("kill").arg("-9").args(&pids).stderr(Stdio::null()).status();
        }
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        self.kill_all();
        let number = self.display.trim_start_matches(':');
        let _ = std::fs::remove_file(format!("/tmp/.X{number}-lock"));
        let _ = std::fs::remove_file(format!("/tmp/.X11-unix/X{number}"));
    }
}
