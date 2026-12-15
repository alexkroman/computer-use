//! Drives the real macOS desktop through `MacComputer` and checks, with a
//! probe window that logs every event it receives, that each action arrived
//! as intended: where clicks land, which button, how many clicks, what was
//! typed, which modifiers were down, which way a scroll went, and that a
//! screenshot shows what is on screen at the right scale.
//!
//! Needs a logged-in desktop, Accessibility and Screen Recording permission,
//! and `swiftc`, so it is ignored by default:
//!
//!     cargo test --test mac_input -- --ignored --nocapture
//!
//! Everything it produces (probe log, screenshot, report) lands in
//! `target/mac-probe/`.
#![cfg(target_os = "macos")]

use cua::computer::macos::MacComputer;
use cua::computer::{Button, Computer};
use cua::keys::{parse_combo, KeyTok};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::time::{Duration, Instant};

struct Probe {
    child: Child,
    log: PathBuf,
    read: usize,
    ready: Value,
}

impl Probe {
    fn start(dir: &Path) -> Probe {
        let binary = dir.join("EventProbe");
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/mac/EventProbe.swift");
        let built = Command::new("swiftc")
            .args(["-O", "-swift-version", "5"])
            .arg(&source)
            .arg("-o")
            .arg(&binary)
            .status()
            .expect("running swiftc");
        assert!(built.success(), "could not compile {}", source.display());
        let log = dir.join("events.jsonl");
        let _ = std::fs::remove_file(&log);
        let child = Command::new(&binary).arg(&log).spawn().expect("starting the probe");
        let mut probe = Probe { child, log, read: 0, ready: Value::Null };
        let deadline = Instant::now() + Duration::from_secs(20);
        while Instant::now() < deadline {
            if let Some(ready) = probe.take().into_iter().find(|e| e["type"] == "ready") {
                probe.ready = ready;
                return probe;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        panic!("the probe window never reported ready");
    }

    /// Events logged since the last call.
    fn take(&mut self) -> Vec<Value> {
        let text = std::fs::read_to_string(&self.log).unwrap_or_default();
        let lines: Vec<&str> = text.lines().collect();
        let fresh = lines[self.read.min(lines.len())..].iter().filter_map(|l| serde_json::from_str(l).ok()).collect();
        self.read = lines.len();
        fresh
    }

    /// Events an action produced: waits for the window server to deliver them.
    fn after(&mut self) -> Vec<Value> {
        std::thread::sleep(Duration::from_millis(450));
        self.take()
    }

    /// Screen position of a point inside the probe window.
    fn at(&self, dx: f64, dy: f64) -> (i32, i32) {
        let w = &self.ready["window"];
        ((w[0].as_f64().unwrap() + dx) as i32, (w[1].as_f64().unwrap() + dy) as i32)
    }

    /// Screen position of a colour patch's centre.
    fn patch(&self, name: &str) -> (i32, i32) {
        let p = self.ready["patches"].as_array().unwrap().iter().find(|p| p["name"] == name).unwrap();
        self.at(p["x"].as_f64().unwrap() + p["w"].as_f64().unwrap() / 2.0, p["y"].as_f64().unwrap() + p["h"].as_f64().unwrap() / 2.0)
    }
}

impl Drop for Probe {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[derive(Default)]
struct Report {
    lines: Vec<String>,
    failures: usize,
}

impl Report {
    fn check(&mut self, name: &str, ok: bool, detail: impl std::fmt::Display) {
        if !ok {
            self.failures += 1;
        }
        let line = format!("{} {name}: {detail}", if ok { "PASS" } else { "FAIL" });
        println!("{line}");
        self.lines.push(line);
    }

    fn note(&mut self, text: String) {
        println!("NOTE {text}");
        self.lines.push(format!("NOTE {text}"));
    }
}

fn of_type<'a>(events: &'a [Value], kind: &str) -> Vec<&'a Value> {
    events.iter().filter(|e| e["type"] == kind).collect()
}

fn near(event: &Value, point: (i32, i32)) -> bool {
    let (x, y) = (event["x"].as_f64().unwrap_or(-1e9), event["y"].as_f64().unwrap_or(-1e9));
    (x - point.0 as f64).abs() <= 1.5 && (y - point.1 as f64).abs() <= 1.5
}

fn mods(event: &Value) -> Vec<String> {
    let mut names: Vec<String> =
        event["mods"].as_array().map(|a| a.iter().filter_map(|m| m.as_str().map(String::from)).collect()).unwrap_or_default();
    names.sort();
    names
}

fn brief(events: &[Value]) -> String {
    let shown: Vec<String> = events.iter().take(12).map(|e| e.to_string()).collect();
    format!("{} event(s) {}", events.len(), shown.join(" "))
}

/// Names a pixel by its dominant channel. `screencapture` returns pixels in
/// the display's colour space and the PNG decoder ignores the profile, so on a
/// wide-gamut panel sRGB green reads back as something like [155, 246, 83].
fn colour_name(pixel: [u8; 3]) -> &'static str {
    let [r, g, b] = pixel.map(|c| c as i32);
    if r > 200 && g > 200 && b > 200 {
        "white"
    } else if r < 60 && g < 60 && b < 60 {
        "black"
    } else if r > 150 && r > g + 60 && r > b + 60 {
        "red"
    } else if g > 150 && g > r + 60 && g > b + 60 {
        "green"
    } else if b > 150 && b > r + 60 && b > g + 60 {
        "blue"
    } else {
        "other"
    }
}

#[test]
#[ignore = "drives the real desktop: needs a GUI session, permissions and swiftc"]
fn mac_backend_delivers_what_it_is_asked_to() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/mac-probe");
    std::fs::create_dir_all(&dir).unwrap();
    let mut report = Report::default();

    let screen_access = core_graphics::access::ScreenCaptureAccess.preflight();
    report.note(format!("screen capture preflight: {screen_access}"));

    let mut mac = match MacComputer::new() {
        Ok(mac) => mac,
        Err(e) => panic!("cannot create the Mac backend: {e:#}"),
    };
    let mut probe = Probe::start(&dir);
    report.note(format!("probe ready: {}", probe.ready));

    // --- Screen size and screenshot -------------------------------------
    let size = mac.size().expect("size");
    let screen = (probe.ready["screen"][0].as_f64().unwrap() as u32, probe.ready["screen"][1].as_f64().unwrap() as u32);
    report.check("size() is the main screen in points", size == screen, format!("size {size:?}, AppKit says {screen:?}"));

    // The screenshot includes the pointer: park it on blank window background,
    // away from the patches and from the points sampled below.
    let park = probe.at(400.0, 450.0);
    mac.mouse_move(park.0, park.1).expect("mouse_move");
    std::thread::sleep(Duration::from_millis(150));
    match mac.screenshot() {
        Ok(shot) => {
            let _ = shot.save(dir.join("screenshot.png"));
            let scale = probe.ready["scale"].as_f64().unwrap();
            let (kx, ky) = (shot.width() as f64 / size.0 as f64, shot.height() as f64 / size.1 as f64);
            report.check(
                "screenshot covers the whole screen",
                (kx - ky).abs() < 0.02 && ((kx - scale).abs() < 0.02 || (kx - 1.0).abs() < 0.02),
                format!("{}x{} pixels for {size:?} points, backing scale {scale}", shot.width(), shot.height()),
            );
            for name in ["red", "green", "blue", "black"] {
                let (x, y) = probe.patch(name);
                let pixel =
                    shot.get_pixel(((x as f64 * kx) as u32).min(shot.width() - 1), ((y as f64 * ky) as u32).min(shot.height() - 1)).0;
                report.check(
                    &format!("screenshot shows the {name} patch where it is"),
                    colour_name(pixel) == name,
                    format!("pixel {pixel:?} at point ({x}, {y})"),
                );
            }
            let (x, y) = probe.at(400.0, 250.0);
            let pixel = shot.get_pixel((x as f64 * kx) as u32, (y as f64 * ky) as u32).0;
            report.check("screenshot shows the window background", colour_name(pixel) == "white", format!("pixel {pixel:?}"));
        }
        Err(e) => report.check("screenshot", false, format!("{e:#}")),
    }

    // --- Pointer --------------------------------------------------------
    let target = probe.at(400.0, 250.0);
    mac.mouse_move(target.0, target.1).expect("mouse_move");
    std::thread::sleep(Duration::from_millis(200));
    let cursor = mac.cursor();
    report.check(
        "pointer goes where it is sent",
        cursor.is_some_and(|c| (c.0 - target.0).abs() <= 1 && (c.1 - target.1).abs() <= 1),
        format!("sent {target:?}, now {cursor:?}"),
    );

    // Since macOS 14 an app cannot take focus by itself, so the window starts
    // out inactive when launched from a background process; a click gives it
    // focus, as it would for any app the agent clicks into.
    mac.click(target.0, target.1, Button::Left, 1).expect("click");
    let events = probe.after();
    let key = of_type(&events, "focus").last().map_or(probe.ready["key"] == true, |e| e["key"] == true);
    report.check("probe window is key after clicking it", key, brief(&events));

    // --- Clicks ---------------------------------------------------------
    for (name, count) in [("red", 1u32), ("green", 2), ("blue", 3)] {
        let point = probe.patch(name);
        mac.click(point.0, point.1, Button::Left, count).expect("click");
        let events = probe.after();
        let downs = of_type(&events, "leftDown");
        let most = downs.iter().filter_map(|e| e["clicks"].as_u64()).max().unwrap_or(0);
        report.check(
            &format!("left click x{count} lands on the {name} patch"),
            downs.len() == count as usize
                && downs.iter().all(|e| near(e, point))
                && most == count as u64
                && of_type(&events, "leftUp").len() == count as usize,
            format!("target {point:?}; {}", brief(&events)),
        );
    }
    for (button, kind, number) in [(Button::Right, "rightDown", 1), (Button::Middle, "otherDown", 2)] {
        let point = probe.patch("black");
        mac.click(point.0, point.1, button, 1).expect("click");
        let events = probe.after();
        let downs = of_type(&events, kind);
        report.check(
            &format!("{button:?} click arrives as {kind}"),
            downs.len() == 1 && near(downs[0], point) && downs[0]["button"] == number,
            format!("target {point:?}; {}", brief(&events)),
        );
    }

    // --- Drag -----------------------------------------------------------
    let (from, to) = (probe.at(300.0, 200.0), probe.at(520.0, 320.0));
    mac.drag(from, to).expect("drag");
    let events = probe.after();
    let (downs, ups, drags) = (of_type(&events, "leftDown"), of_type(&events, "leftUp"), of_type(&events, "leftDragged"));
    report.check(
        "drag presses at the start, moves, releases at the end",
        downs.len() == 1 && near(downs[0], from) && ups.len() == 1 && near(ups[0], to) && !drags.is_empty(),
        format!(
            "{from:?} -> {to:?}; {} down, {} dragged, {} up; down {:?} up {:?}",
            downs.len(),
            drags.len(),
            ups.len(),
            downs.first(),
            ups.first()
        ),
    );

    // --- Scroll ---------------------------------------------------------
    for (dy, wanted) in [(3, 1.0), (-3, -1.0)] {
        let point = probe.at(400.0, 250.0);
        mac.scroll(point.0, point.1, 0, dy).expect("scroll");
        let events = probe.after();
        let total: f64 = of_type(&events, "scroll").iter().filter_map(|e| e["dy"].as_f64()).sum();
        report.check(
            &format!("scroll dy={dy} moves the content {}", if dy > 0 { "towards the top" } else { "towards the bottom" }),
            total * wanted > 0.0,
            format!("AppKit scrollingDeltaY total {total}; {}", brief(&events)),
        );
    }
    let point = probe.at(400.0, 250.0);
    mac.scroll(point.0, point.1, 3, 0).expect("scroll");
    let events = probe.after();
    let total: f64 = of_type(&events, "scroll").iter().filter_map(|e| e["dx"].as_f64()).sum();
    report.check(
        "horizontal scroll arrives as a horizontal scroll",
        total != 0.0,
        format!("scrollingDeltaX total {total}; {}", brief(&events)),
    );

    // --- Typing ---------------------------------------------------------
    for text in ["hello world", "Hello, World! 123 @#$%&*()_+-=[]{};':\",./<>?", "café naïve — ünïcödé ✓", "one\ntwo"] {
        mac.type_text(text).expect("type_text");
        let events = probe.after();
        let keys = of_type(&events, "keyDown");
        let typed: String = keys.iter().filter_map(|e| e["chars"].as_str()).collect::<String>().replace('\r', "\n");
        let stray = keys.iter().any(|e| mods(e).iter().any(|m| m != "shift"));
        report.check(&format!("typing {text:?}"), typed == text && !stray, format!("received {typed:?}; {}", brief(&events)));
    }

    // --- Keys and combinations, as the model would write them -----------
    let combos: [(&str, &str, Option<i64>, &[&str]); 20] = [
        ("Return", "", Some(36), &[]),
        ("Tab", "", Some(48), &[]),
        ("Escape", "", Some(53), &[]),
        ("BackSpace", "", Some(51), &[]),
        ("Delete", "", Some(117), &[]),
        ("space", " ", Some(49), &[]),
        ("Left", "", Some(123), &[]),
        ("Right", "", Some(124), &[]),
        ("Down", "", Some(125), &[]),
        ("Up", "", Some(126), &[]),
        ("Home", "", Some(115), &[]),
        ("End", "", Some(119), &[]),
        ("Page_Up", "", Some(116), &[]),
        ("Page_Down", "", Some(121), &[]),
        ("F5", "", Some(96), &[]),
        ("cmd+a", "a", None, &["cmd"]),
        ("cmd+shift+z", "z", None, &["cmd", "shift"]),
        ("ctrl+a", "a", None, &["ctrl"]),
        ("alt+Left", "", Some(123), &["alt"]),
        // Not cmd+shift+3/4/5: macOS takes those for screenshots. A letter, since
        // the base character of shift+digit is the symbol (shift+4 is "$").
        ("cmd+shift+k", "k", None, &["cmd", "shift"]),
    ];
    for (combo, base, code, wanted_mods) in combos {
        let parsed = match parse_combo(&[combo.to_string()]) {
            Ok(parsed) => parsed,
            Err(e) => {
                report.check(&format!("key {combo}"), false, format!("does not parse: {e:#}"));
                continue;
            }
        };
        let sent = mac.key(&parsed);
        let events = probe.after();
        if of_type(&events, "focus").iter().any(|e| e["key"] == false) {
            report.note(format!("the probe window lost focus during {combo}: something else took it"));
        }
        // Other apps may answer a modifier with keys of their own (a dictation
        // app sending cmd+c when ctrl goes down): set aside key presses
        // carrying modifiers this combination did not ask for. A wrong
        // modifier from the backend still fails, as the wanted key is missing.
        let (keys, foreign): (Vec<&Value>, Vec<&Value>) =
            of_type(&events, "keyDown").into_iter().partition(|e| mods(e).iter().all(|m| wanted_mods.contains(&m.as_str())));
        if !foreign.is_empty() {
            report.note(format!(
                "{combo}: ignoring key presses from another app: {}",
                brief(&foreign.into_iter().cloned().collect::<Vec<_>>())
            ));
        }
        let ok = sent.is_ok()
            && keys.len() == 1
            && code.is_none_or(|c| keys[0]["keyCode"] == c)
            && (base.is_empty() || keys[0]["base"].as_str().is_some_and(|b| b.eq_ignore_ascii_case(base)))
            && wanted_mods.iter().all(|m| mods(keys[0]).contains(&m.to_string()))
            && mods(keys[0]).iter().all(|m| wanted_mods.contains(&m.as_str()));
        report.check(&format!("key {combo}"), ok, format!("sent {sent:?}; {}", brief(&events)));
    }

    // Nothing may be left held down after a combination.
    mac.key(&[KeyTok::Char('x')]).expect("key");
    let events = probe.after();
    let keys = of_type(&events, "keyDown");
    report.check(
        "no modifier is left held after combinations",
        keys.len() == 1 && mods(keys[0]).is_empty() && keys[0]["chars"] == "x",
        brief(&events),
    );

    // --- Held modifiers around a click (shift-click, cmd-click) ---------
    for (key, name) in [(KeyTok::Shift, "shift"), (KeyTok::Meta, "cmd")] {
        let point = probe.patch("red");
        mac.hold(&[key], true).expect("hold");
        std::thread::sleep(Duration::from_millis(60));
        let clicked = mac.click(point.0, point.1, Button::Left, 1);
        let released = mac.hold(&[key], false);
        let events = probe.after();
        let downs = of_type(&events, "leftDown");
        report.check(
            &format!("{name}-click carries the modifier"),
            clicked.is_ok() && released.is_ok() && downs.len() == 1 && mods(downs[0]) == vec![name.to_string()],
            brief(&events),
        );
    }
    let point = probe.patch("red");
    mac.click(point.0, point.1, Button::Left, 1).expect("click");
    let events = probe.after();
    let downs = of_type(&events, "leftDown");
    report.check("a click after a held modifier is plain again", downs.len() == 1 && mods(downs[0]).is_empty(), brief(&events));

    // --- Opening an application -----------------------------------------
    let running = |name: &str| Command::new("pgrep").args(["-x", name]).output().map(|o| o.status.success()).unwrap_or(false);
    if running("Calculator") {
        report.note("Calculator is already running; skipping the open test".into());
    } else {
        let opened = mac.open("Calculator");
        let deadline = Instant::now() + Duration::from_secs(15);
        while !running("Calculator") && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(250));
        }
        report.check("open(\"Calculator\") starts the app", opened.is_ok() && running("Calculator"), format!("{opened:?}"));
        let _ = Command::new("pkill").args(["-x", "Calculator"]).status();
    }

    drop(probe);
    std::fs::write(dir.join("report.txt"), report.lines.join("\n") + "\n").unwrap();
    assert!(
        report.failures == 0,
        "{} check(s) failed:\n{}",
        report.failures,
        report.lines.iter().filter(|l| l.starts_with("FAIL")).cloned().collect::<Vec<_>>().join("\n")
    );
}
