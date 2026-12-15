//! The observe → decide → act loop.

use crate::action::{decide, Action, GridPoint};
use crate::computer::Computer;
use crate::keys::parse_combo;
use crate::llm::Llm;
use anyhow::Result;
use base64::Engine;
use image::RgbImage;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
pub struct AgentConfig {
    pub max_steps: usize,
    /// How many of the latest screenshots the model sees; older turns keep
    /// their text only.
    pub history_images: usize,
    /// Longest edge of the screenshot sent to the model. Smaller screens are
    /// scaled up to it: at 1280 px the model misread small text ("482.75" as
    /// "462.75") that it reads correctly at 1920.
    pub image_edge: u32,
    /// Where to save screenshots and the trajectory, if anywhere.
    pub run_dir: Option<PathBuf>,
    pub verbose: bool,
    /// The home directory of the user whose desktop this is, told to the
    /// model so that "the Documents folder" becomes a path it can type.
    pub home: Option<String>,
}

impl Default for AgentConfig {
    fn default() -> Self {
        // Both can be set from the environment, so an experiment reaches the
        // benchmark's per-task subprocesses without new plumbing.
        let from_env = |name: &str, default: u32| std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(default);
        Self {
            max_steps: 30,
            history_images: from_env("CUA_HISTORY_IMAGES", 3) as usize,
            image_edge: from_env("CUA_IMAGE_EDGE", 0),
            run_dir: None,
            verbose: true,
            home: std::env::var("HOME").ok(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    /// The agent said it finished, with its answer if the task asked for one.
    Done { answer: Option<String> },
    /// The agent said the task cannot be done.
    Infeasible,
    MaxSteps,
    Cancelled,
    Error(String),
}

#[derive(Debug, Clone)]
pub struct RunResult {
    pub outcome: Outcome,
    pub steps: usize,
    pub seconds: f64,
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
}

struct Turn {
    image_b64: String,
    /// What the harness tells the model about the previous action.
    note: String,
    /// The assistant's reply as replayed in history; empty until decided.
    reply: String,
}

fn system_prompt(platform: &str, home: Option<&str>) -> String {
    let home_note = match home {
        Some(home) => format!(" The user's home folder is {home}; folders such as Documents, Downloads, Desktop and Pictures are inside it."),
        None => String::new(),
    };
    let tool = json!({
        "type": "function",
        "function": {
            "name": "computer_use",
            "description": "Use a mouse and keyboard to interact with a computer, and take screenshots.\n* This is an interface to a desktop GUI. You do not have access to a terminal or applications menu unless one is visible; start applications with the open_app action.\n* The screen's resolution is 1000x1000.\n* Make sure to click any buttons, links, icons, etc with the cursor tip in the center of the element.\n* Some applications take time to start or to process actions, so you may need to wait and look at the next screenshot.",
            "parameters": {
                "type": "object",
                "required": ["thought", "action"],
                "properties": {
                    "thought": {"type": "string", "description": "Always first: what the screenshot shows, any values you must remember or add up (written out), and what this action is for."},
                    "action": {
                        "type": "string",
                        "enum": ["key", "type", "mouse_move", "left_click", "left_click_drag", "right_click", "middle_click", "double_click", "triple_click", "scroll", "hscroll", "wait", "open_app", "terminate"],
                        "description": "The action to perform:\n* `key`: Press the keys in `keys` together as one combination, e.g. [\"ctrl\", \"s\"] or [\"Return\"].\n* `type`: Type `text` on the keyboard into the focused element. \"\\n\" presses Enter.\n* `mouse_move`: Move the cursor to `coordinate`.\n* `left_click`, `right_click`, `middle_click`, `double_click`, `triple_click`: Click at `coordinate`.\n* `left_click_drag`: Press at `start_coordinate`, drag to `coordinate`, release.\n* `scroll`, `hscroll`: Scroll the wheel at `coordinate` by `pixels` notches.\n* `wait`: Wait `time` seconds for something to finish.\n* `open_app`: Start the application named `app`, or open a file path or URL.\n* `terminate`: End the task and report its `status`."
                    },
                    "keys": {"type": "array", "description": "Keys for `key`, pressed together."},
                    "modifiers": {"type": "array", "description": "Optional, for clicks: keys held during the click, e.g. [\"shift\"] to extend a selection to the clicked point or [\"ctrl\"] to add to it."},
                    "text": {"type": "string", "description": "Text for `type`."},
                    "coordinate": {"type": "array", "description": "[x, y] on the 1000x1000 screen."},
                    "start_coordinate": {"type": "array", "description": "[x, y] where `left_click_drag` starts."},
                    "pixels": {"type": "number", "description": "Wheel notches for `scroll`: positive scrolls up, negative scrolls down."},
                    "time": {"type": "number", "description": "Seconds for `wait`."},
                    "app": {"type": "string", "description": "Application name, file path or URL for `open_app`."},
                    "status": {"type": "string", "enum": ["success", "failure"], "description": "For `terminate`."},
                    "answer": {"type": "string", "description": "For `terminate`: the answer, when the task asks a question."}
                }
            }
        }
    });
    let platform_notes = match platform {
        "macos" => "The computer is a Mac. Use cmd (not ctrl) for shortcuts: cmd+c, cmd+v, cmd+s, cmd+w, cmd+q, cmd+tab, cmd+space for Spotlight. Start applications with open_app (for example \"Safari\", \"Notes\", \"System Settings\") rather than hunting for them in the Dock. The menu bar of the frontmost application is at the top of the screen.",
        _ => "The computer runs Linux with a simple window manager. Use ctrl for shortcuts. Start applications with open_app using the program's command name (for example \"xterm\", \"mousepad\", \"pcmanfm\", \"galculator\", \"libreoffice --calc\").",
    };
    format!(
        "You are an agent that completes tasks on a computer by looking at screenshots and using the mouse and keyboard.\n\n\
# Tools\n\nYou may call one function per turn to act on the computer.\n\n\
You are provided with function signatures within <tools></tools> XML tags:\n<tools>\n{tool}\n</tools>\n\n\
For each function call, return a json object with function name and arguments within <tool_call></tool_call> XML tags:\n\
<tool_call>\n{{\"name\": <function-name>, \"arguments\": <args-json-object>}}\n</tool_call>\n\n\
# How to work\n\n\
- {platform_notes}{home_note}\n\
- Every turn, reply with one line starting with \"Thought:\" that says what the screenshot shows and what you will do next, followed by exactly one <tool_call>.\n\
- After each action you receive a new screenshot. Check that the last action did what you intended before going on; if it did not, try a different way instead of repeating it.\n\
- Click a text field before typing into it. To replace existing text, select it first (triple_click or select-all) and then type.\n\
- Prefer keyboard shortcuts and typing exact paths or names over long mouse sequences when they are reliable.\n\
- Changes to a document or setting only count once saved or applied; a file must end up exactly where the task says, with the requested name and format.\n\
- Do exactly what the task asks and nothing more. Dismiss dialogs that are in the way.\n\
- You only see the last few screenshots; older ones are removed. When the screen shows information you will need later (values to copy, a list of people, numbers to add up), write all of it out in full in your Thought at that moment, and work from those notes afterwards.\n\
- Never invent a value. A URL, name, number or path you enter must come from the task or from what is on screen (for a page's address, read it from the browser's address bar).\n\
- When a task needs arithmetic, write out each number and the running total in your Thought before giving the result.\n\
- When the task is complete, call terminate with status \"success\". If the task asks a question, put the answer in \"answer\", as short as possible (just the value).\n\
- The task may be a transcribed spoken request, so read it charitably: when the wording is ambiguous or slightly garbled, do the most sensible thing it could mean rather than giving up.\n\
- Some tasks are impossible: they ask for a feature the application does not have, hardware or an account this computer lacks, or data that does not exist. Judge this early. If one or two quick checks show the task cannot be done as asked, call terminate with status \"failure\" right away. If a file the task names is not where the task says it is, that is such a case: do not search the disk for a stand-in. Never install software, change system configuration, substitute other data or invent a workaround to force such a task through, and never report success for something you did not actually do.\n\
- If another window covers what you need to read, move or switch windows before trusting what you see; read numbers and names carefully, character by character."
    )
}

/// Long edge of the image the model is sent. `0` means automatic: at least
/// 2880 and at most 3840, so small screens are enlarged and large ones go at
/// their own size. Measured on this repo's click sets: a 1080p window sent at
/// 1920 scored 83% (icons 69%), at 2880 86% (icons 80%); the model answers
/// at about the centre of an image patch, and a 33 px toolbar icon is one
/// patch at 1920. A 4K screen halved to 1920 scored 74%, at full size 87%.
fn model_edge(native: u32, requested: u32) -> u32 {
    if requested == 0 {
        native.clamp(2880, 3840)
    } else {
        requested
    }
}

fn encode_for_model(shot: &RgbImage, edge: u32) -> Result<String> {
    let (w, h) = shot.dimensions();
    let scale = model_edge(w.max(h), edge) as f64 / w.max(h) as f64;
    let mut png = Vec::new();
    let encoder = image::codecs::png::PngEncoder::new_with_quality(
        &mut png,
        image::codecs::png::CompressionType::Fast,
        image::codecs::png::FilterType::Adaptive,
    );
    if (scale - 1.0).abs() > 0.02 {
        let (nw, nh) = ((w as f64 * scale).round() as u32, (h as f64 * scale).round() as u32);
        let filter = if scale > 1.0 { image::imageops::FilterType::CatmullRom } else { image::imageops::FilterType::Triangle };
        let scaled = image::imageops::resize(shot, nw.max(1), nh.max(1), filter);
        image::ImageEncoder::write_image(encoder, &scaled, nw, nh, image::ExtendedColorType::Rgb8)?;
    } else {
        image::ImageEncoder::write_image(encoder, shot, w, h, image::ExtendedColorType::Rgb8)?;
    }
    Ok(base64::engine::general_purpose::STANDARD.encode(png))
}

/// Fraction of sampled pixels that differ between two screenshots.
pub fn changed_fraction(a: &RgbImage, b: &RgbImage) -> f64 {
    if a.dimensions() != b.dimensions() {
        return 1.0;
    }
    let (mut total, mut differing) = (0u32, 0u32);
    for (pa, pb) in a.pixels().zip(b.pixels()).step_by(7) {
        total += 1;
        if pa != pb {
            differing += 1;
        }
    }
    differing as f64 / total.max(1) as f64
}

/// Screenshots until two in a row match, so the model sees a finished
/// animation or page load rather than a frame from the middle of it.
fn settled_screenshot(computer: &mut dyn Computer) -> Result<RgbImage> {
    std::thread::sleep(Duration::from_millis(350));
    let deadline = Instant::now() + Duration::from_millis(2600);
    let mut last = computer.screenshot()?;
    loop {
        std::thread::sleep(Duration::from_millis(250));
        let next = computer.screenshot()?;
        // A blinking text cursor changes a few pixels forever; ignore it.
        if changed_fraction(&last, &next) < 0.0005 || Instant::now() >= deadline {
            return Ok(next);
        }
        last = next;
    }
}

fn to_screen(point: GridPoint, size: (u32, u32)) -> (i32, i32) {
    let scale = |v: f64, extent: u32| -> i32 {
        let max = extent.saturating_sub(1) as f64;
        (v.clamp(0.0, 1000.0) / 1000.0 * max).round() as i32
    };
    (scale(point.0, size.0), scale(point.1, size.1))
}

/// Performs one action. `Terminate` is handled by the caller.
pub fn execute(computer: &mut dyn Computer, action: &Action) -> Result<()> {
    let size = computer.size()?;
    match action {
        Action::Click { at, button, count, modifiers } => {
            let (x, y) = to_screen(*at, size);
            let held = if modifiers.is_empty() { Vec::new() } else { parse_combo(modifiers).map_err(anyhow::Error::msg)? };
            computer.hold(&held, true)?;
            let clicked = computer.click(x, y, *button, *count);
            computer.hold(&held, false)?;
            clicked
        }
        Action::MouseMove { at } => {
            let (x, y) = to_screen(*at, size);
            computer.mouse_move(x, y)
        }
        Action::Drag { from, to } => computer.drag(to_screen(*from, size), to_screen(*to, size)),
        Action::Scroll { at, amount, horizontal } => {
            let (x, y) = to_screen(at.unwrap_or((500.0, 500.0)), size);
            if *horizontal {
                computer.scroll(x, y, *amount, 0)
            } else {
                computer.scroll(x, y, 0, *amount)
            }
        }
        Action::Type { text } => computer.type_text(text),
        Action::Key { keys } => {
            let combo = parse_combo(keys).map_err(anyhow::Error::msg)?;
            computer.key(&combo)
        }
        Action::Hold { keys, down } => {
            let combo = parse_combo(keys).map_err(anyhow::Error::msg)?;
            computer.hold(&combo, *down)
        }
        Action::Wait { seconds } => {
            std::thread::sleep(Duration::from_secs_f64(*seconds));
            Ok(())
        }
        Action::Open { target } => {
            computer.open(target)?;
            std::thread::sleep(Duration::from_millis(1500));
            Ok(())
        }
        Action::Terminate { .. } => Ok(()),
    }
}

fn build_messages(system: &str, task: &str, turns: &[Turn], history_images: usize) -> Vec<Value> {
    let mut messages = vec![json!({"role": "system", "content": system})];
    let first_with_image = turns.len().saturating_sub(history_images.max(1));
    for (i, turn) in turns.iter().enumerate() {
        let mut text = String::new();
        if i == 0 {
            text.push_str(&format!("Task: {task}\n\n"));
        }
        text.push_str(&turn.note);
        let mut content = Vec::new();
        if i >= first_with_image {
            content.push(json!({"type": "image_url", "image_url": {"url": format!("data:image/png;base64,{}", turn.image_b64)}}));
        } else {
            text.push_str(" (screenshot omitted)");
        }
        content.push(json!({"type": "text", "text": text}));
        messages.push(json!({"role": "user", "content": content}));
        if !turn.reply.is_empty() {
            messages.push(json!({"role": "assistant", "content": turn.reply}));
        }
    }
    messages
}

/// What the agent would do first on `shot` for `task`: the grounding eval's
/// one-step view of the same prompt and image scaling that `run_task` uses.
pub async fn first_action(
    llm: &Llm,
    shot: &RgbImage,
    platform: &str,
    task: &str,
    image_edge: u32,
) -> Result<crate::action::Decision> {
    let turn = Turn {
        image_b64: encode_for_model(shot, image_edge)?,
        note: "This is the current screen.".to_string(),
        reply: String::new(),
    };
    let messages = build_messages(&system_prompt(platform, None), task, &[turn], 1);
    Ok(decide(&llm.complete(&messages).await?))
}

fn describe(action: &Action) -> String {
    match action {
        Action::Click { at, button, count, modifiers } => {
            let held = if modifiers.is_empty() { String::new() } else { format!("{}+", modifiers.join("+")) };
            format!("{held}{button:?} click x{count} at ({:.0}, {:.0})", at.0, at.1)
        }
        Action::MouseMove { at } => format!("move to ({:.0}, {:.0})", at.0, at.1),
        Action::Drag { from, to } => format!("drag ({:.0}, {:.0}) → ({:.0}, {:.0})", from.0, from.1, to.0, to.1),
        Action::Scroll { amount, horizontal, .. } => {
            format!("scroll {} {amount}", if *horizontal { "horizontally" } else { "vertically" })
        }
        Action::Type { text } => format!("type {text:?}"),
        Action::Key { keys } => format!("key {}", keys.join("+")),
        Action::Hold { keys, down } => format!("{} {}", if *down { "hold" } else { "release" }, keys.join("+")),
        Action::Wait { seconds } => format!("wait {seconds}s"),
        Action::Open { target } => format!("open {target:?}"),
        Action::Terminate { success, answer } => match (success, answer) {
            (true, Some(a)) => format!("done, answer {a:?}"),
            (true, None) => "done".into(),
            (false, _) => "give up: infeasible".into(),
        },
    }
}

/// Runs one task to completion. `cancel` stops it between steps.
pub async fn run_task(
    llm: &Llm,
    computer: &mut dyn Computer,
    task: &str,
    config: &AgentConfig,
    cancel: &AtomicBool,
) -> RunResult {
    let started = Instant::now();
    let mut result = RunResult { outcome: Outcome::MaxSteps, steps: 0, seconds: 0.0, prompt_tokens: 0, completion_tokens: 0 };
    let system = system_prompt(computer.platform(), config.home.as_deref());
    let mut turns: Vec<Turn> = Vec::new();
    let mut log: Vec<Value> = Vec::new();
    let mut note = "This is the current screen.".to_string();
    let mut previous_shot: Option<RgbImage> = None;
    let mut previous_action: Option<Action> = None;
    let mut repeats = 0usize;
    let mut recent: Vec<String> = Vec::new();
    let mut held: Vec<String> = Vec::new();
    let mut bad_replies = 0usize;

    if let Some(dir) = &config.run_dir {
        let _ = std::fs::create_dir_all(dir);
    }

    result.outcome = 'steps: loop {
        if result.steps >= config.max_steps {
            break Outcome::MaxSteps;
        }
        if cancel.load(Ordering::Relaxed) {
            break Outcome::Cancelled;
        }
        // Mac safety stop: slam the pointer into the top-left corner.
        if computer.platform() == "macos" && result.steps > 0 && computer.cursor() == Some((0, 0)) {
            break Outcome::Cancelled;
        }
        let shot = match settled_screenshot(computer) {
            Ok(s) => s,
            Err(e) => break Outcome::Error(format!("screenshot failed: {e:#}")),
        };
        if let (Some(prev), Some(action)) = (&previous_shot, &previous_action) {
            let visible = !matches!(action, Action::Wait { .. } | Action::MouseMove { .. });
            if visible && changed_fraction(prev, &shot) < 0.0002 {
                note.push_str(" The screen did not change after your last action; it may have had no effect.");
            }
        }
        if let Some(dir) = &config.run_dir {
            let _ = shot.save(dir.join(format!("step_{:02}.png", result.steps)));
        }
        let image_b64 = match encode_for_model(&shot, config.image_edge) {
            Ok(b) => b,
            Err(e) => break Outcome::Error(format!("encoding screenshot failed: {e:#}")),
        };
        previous_shot = Some(shot);
        turns.push(Turn { image_b64, note: std::mem::take(&mut note), reply: String::new() });

        let messages = build_messages(&system, task, &turns, config.history_images);
        let completion = match llm.complete(&messages).await {
            Ok(c) => c,
            Err(e) => break Outcome::Error(format!("model call failed: {e:#}")),
        };
        result.prompt_tokens += completion.prompt_tokens;
        result.completion_tokens += completion.completion_tokens;
        result.steps += 1;
        let decision = decide(&completion);
        let turn = turns.last_mut().expect("just pushed");
        turn.reply = format!(
            "Thought: {}\n<tool_call>\n{}\n</tool_call>",
            decision.thought,
            json!({"name": "computer_use", "arguments": decision.call_json})
        );
        if config.verbose {
            eprintln!("  [{:>2}] {}", result.steps, decision.thought.replace('\n', " "));
        }
        let mut entry = json!({
            "step": result.steps,
            "thought": decision.thought,
            "call": decision.call_json,
            "provider": completion.provider,
        });

        let action = match decision.action {
            Ok(a) => a,
            Err(problem) => {
                bad_replies += 1;
                if config.verbose {
                    eprintln!("       ✗ {problem}");
                }
                entry["error"] = json!(problem);
                log.push(entry);
                if completion.content.trim().is_empty() && decision.call_json.is_null() {
                    turn.reply = "Thought: (no reply)".into();
                } else if decision.call_json.is_null() {
                    turn.reply = completion.content.clone();
                }
                if bad_replies >= 3 {
                    break 'steps Outcome::Error(format!("the model kept sending unusable actions: {problem}"));
                }
                note = format!("Your last reply could not be used: {problem}. Reply with a Thought line and exactly one <tool_call>.");
                previous_action = None;
                continue;
            }
        };
        if config.verbose {
            eprintln!("       → {}", describe(&action));
        }
        entry["action"] = json!(describe(&action));

        if let Action::Terminate { success, answer } = &action {
            log.push(entry);
            break if *success { Outcome::Done { answer: answer.clone() } } else { Outcome::Infeasible };
        }
        repeats = if previous_action.as_ref() == Some(&action) { repeats + 1 } else { 0 };
        // A loop of two or three actions never repeats one back to back.
        let told = describe(&action);
        let seen_before = recent.iter().filter(|past| **past == told).count();
        recent.push(told);
        if recent.len() > 12 {
            recent.remove(0);
        }
        note = "This is the screen after your last action.".to_string();
        let ran = execute(computer, &action);
        // A key the model holds stays down for one action only: a forgotten
        // shift turns every later click and keystroke into something else.
        match &action {
            Action::Hold { keys, down: true } => held = keys.clone(),
            _ if !held.is_empty() => {
                if let Ok(combo) = parse_combo(&held) {
                    let _ = computer.hold(&combo, false);
                }
                held.clear();
            }
            _ => {}
        }
        if let Err(e) = ran {
            entry["error"] = json!(format!("{e:#}"));
            note = format!("Your last action failed: {e:#}.");
        } else if seen_before >= 3 {
            note.push_str(" You are going round in circles: you have taken this exact action several times recently. The approach is not working; do something different (a menu, a dialog or a keyboard shortcut instead).");
        } else if repeats >= 2 {
            note.push_str(" You have now repeated the same action several times; it is not working, so do something different.");
        }
        log.push(entry);
        previous_action = Some(action);
    };

    result.seconds = started.elapsed().as_secs_f64();
    if let Some(dir) = &config.run_dir {
        if let Some(shot) = &previous_shot {
            let _ = shot.save(dir.join("final.png"));
        }
        let summary = json!({
            "task": task,
            "outcome": format!("{:?}", result.outcome),
            "steps": result.steps,
            "seconds": result.seconds,
            "model": llm.config.model,
            "trajectory": log,
        });
        let _ = std::fs::write(dir.join("trajectory.json"), serde_json::to_string_pretty(&summary).unwrap_or_default());
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::computer::Button;

    /// Records what was asked of it.
    #[derive(Default)]
    struct Recorder(Vec<String>);
    impl Computer for Recorder {
        fn platform(&self) -> &'static str {
            "linux"
        }
        fn size(&mut self) -> Result<(u32, u32)> {
            Ok((1001, 1001))
        }
        fn screenshot(&mut self) -> Result<image::RgbImage> {
            Ok(image::RgbImage::new(1, 1))
        }
        fn mouse_move(&mut self, _: i32, _: i32) -> Result<()> {
            Ok(())
        }
        fn click(&mut self, x: i32, y: i32, _: Button, count: u32) -> Result<()> {
            self.0.push(format!("click {x},{y} x{count}"));
            Ok(())
        }
        fn drag(&mut self, _: (i32, i32), _: (i32, i32)) -> Result<()> {
            Ok(())
        }
        fn scroll(&mut self, _: i32, _: i32, _: i32, _: i32) -> Result<()> {
            Ok(())
        }
        fn type_text(&mut self, _: &str) -> Result<()> {
            Ok(())
        }
        fn key(&mut self, _: &[crate::keys::KeyTok]) -> Result<()> {
            Ok(())
        }
        fn hold(&mut self, keys: &[crate::keys::KeyTok], down: bool) -> Result<()> {
            if !keys.is_empty() {
                self.0.push(format!("{} {}", if down { "down" } else { "up" }, keys.len()));
            }
            Ok(())
        }
        fn open(&mut self, _: &str) -> Result<()> {
            Ok(())
        }
        fn cursor(&mut self) -> Option<(i32, i32)> {
            None
        }
    }

    /// A click with no modifiers once failed outright ("no keys given"),
    /// which silently sank a whole benchmark run.
    #[test]
    fn plain_click_needs_no_modifiers() {
        let mut computer = Recorder::default();
        let click = Action::Click { at: (500.0, 250.0), button: Button::Left, count: 1, modifiers: vec![] };
        execute(&mut computer, &click).unwrap();
        assert_eq!(computer.0, ["click 500,250 x1"]);
    }

    #[test]
    fn modifiers_are_held_around_the_click() {
        let mut computer = Recorder::default();
        let click = Action::Click { at: (0.0, 0.0), button: Button::Left, count: 1, modifiers: vec!["shift".into()] };
        execute(&mut computer, &click).unwrap();
        assert_eq!(computer.0, ["down 1", "click 0,0 x1", "up 1"]);
    }

    #[test]
    fn automatic_image_size_keeps_large_screens_sharp() {
        assert_eq!(model_edge(1280, 0), 2880);
        assert_eq!(model_edge(2560, 0), 2880);
        assert_eq!(model_edge(3024, 0), 3024);
        assert_eq!(model_edge(3840, 0), 3840);
        assert_eq!(model_edge(5120, 0), 3840);
        assert_eq!(model_edge(3840, 1920), 1920);
    }

    #[test]
    fn grid_maps_onto_the_whole_screen() {
        assert_eq!(to_screen((0.0, 0.0), (1280, 800)), (0, 0));
        assert_eq!(to_screen((1000.0, 1000.0), (1280, 800)), (1279, 799));
        assert_eq!(to_screen((500.0, 500.0), (1280, 800)), (640, 400));
        assert_eq!(to_screen((1500.0, -3.0), (1280, 800)), (1279, 0));
    }

    #[test]
    fn only_recent_turns_keep_their_image() {
        let turn = |n: &str| Turn { image_b64: "AAAA".into(), note: n.into(), reply: "Thought: x".into() };
        let turns = vec![turn("one"), turn("two"), turn("three")];
        let messages = build_messages("sys", "do it", &turns, 2);
        // system + 3 × (user, assistant)
        assert_eq!(messages.len(), 7);
        let has_image = |m: &Value| m["content"].as_array().is_some_and(|c| c.iter().any(|p| p["type"] == "image_url"));
        assert!(!has_image(&messages[1]));
        assert!(has_image(&messages[3]));
        assert!(has_image(&messages[5]));
        assert!(messages[1]["content"][0]["text"].as_str().unwrap().starts_with("Task: do it"));
    }

    #[test]
    fn identical_screens_have_not_changed() {
        let a = RgbImage::from_pixel(64, 64, image::Rgb([10, 20, 30]));
        let mut b = a.clone();
        assert_eq!(changed_fraction(&a, &b), 0.0);
        for p in b.pixels_mut() {
            *p = image::Rgb([200, 0, 0]);
        }
        assert_eq!(changed_fraction(&a, &b), 1.0);
    }
}
