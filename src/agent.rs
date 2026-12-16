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
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
pub struct AgentConfig {
    pub max_steps: usize,
    /// How many of the latest screenshots the model sees; older turns keep
    /// their text only.
    pub history_images: usize,
    /// Pixel budget for every screenshot but the current one. The model
    /// points on the current screenshot, which needs the detail; the earlier
    /// ones only show how the screen got here. Three full-size screenshots
    /// were 14,500 prompt tokens and 4.2 s a call.
    /// 1350 × 28 × 28 pixels is UI-TARS's budget; three screenshots did as well as
    /// its five on the long tasks. 0 keeps them full size.
    pub history_pixels: u32,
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
    /// Most actions the model may chain in one reply. Clicking 1, 7, × in a
    /// calculator needs no fresh screenshot between them, and each model call
    /// costs seconds.
    pub max_actions: usize,
    /// Ask the model about the first screenshot after an action while still
    /// waiting for the screen to settle (see `run_task`).
    pub early_call: bool,
    /// Whether the model may run shell scripts.
    pub code: CodeMode,
    /// Ask for calls as one tag a parameter (`CUA_CALL_FORMAT=tags`), the
    /// form Qwen4 writes, instead of as JSON.
    pub call_tags: bool,
}

impl Default for AgentConfig {
    fn default() -> Self {
        // Both can be set from the environment, so an experiment reaches the
        // benchmark's per-task subprocesses without new plumbing.
        let from_env = |name: &str, default: u32| std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(default);
        Self {
            max_steps: 30,
            history_images: from_env("CUA_HISTORY_IMAGES", 3) as usize,
            history_pixels: from_env("CUA_HISTORY_PIXELS", 1350 * 28 * 28),
            image_edge: from_env("CUA_IMAGE_EDGE", 0),
            run_dir: None,
            verbose: true,
            home: std::env::var("HOME").ok(),
            max_actions: from_env("CUA_MAX_ACTIONS", 5).max(1) as usize,
            early_call: from_env("CUA_EARLY_CALL", 1) != 0,
            code: CodeMode::from_env(),
            call_tags: std::env::var("CUA_CALL_FORMAT").is_ok_and(|v| v.trim().eq_ignore_ascii_case("tags")),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    /// The agent said it finished, with its answer if the task asked for one.
    Done {
        answer: Option<String>,
    },
    /// The agent said the task cannot be done.
    Infeasible,
    /// The agent needed the user and nobody answered.
    NeedsUser {
        question: String,
    },
    MaxSteps,
    Cancelled,
    Error(String),
}

/// Whether the model has a `run_code` action. A script can do anything the
/// user's account can, so it is off unless asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CodeMode {
    /// The model is not told about `run_code`, and a call to it is refused.
    Off,
    /// Each script is shown to the user, who must say yes before it runs.
    Ask,
    /// Scripts run without asking: for a sandbox, as in the benchmark.
    On,
}

impl CodeMode {
    /// `CUA_CODE`: `ask` or `on`; anything else, or nothing, is off.
    pub fn from_env() -> Self {
        match std::env::var("CUA_CODE").unwrap_or_default().trim().to_ascii_lowercase().as_str() {
            "ask" => CodeMode::Ask,
            "on" | "1" | "yes" => CodeMode::On,
            _ => CodeMode::Off,
        }
    }
}

/// How long a script may run, and how much of its output the model is shown.
const CODE_LIMIT: Duration = Duration::from_secs(60);
const CODE_OUTPUT: usize = 4000;

/// A script's output as the model is shown it: the start and the end of
/// anything too long.
fn clip_output(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= CODE_OUTPUT {
        return text.to_string();
    }
    let half = CODE_OUTPUT / 2;
    let (head, tail): (String, String) = (chars[..half].iter().collect(), chars[chars.len() - half..].iter().collect());
    format!("{head}\n… ({} characters left out) …\n{tail}", chars.len() - CODE_OUTPUT)
}

#[derive(Debug, Clone)]
pub struct RunResult {
    pub outcome: Outcome,
    pub steps: usize,
    pub seconds: f64,
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
}

/// A future answer to the agent's question; `None` when nobody answered.
pub type Answer = std::pin::Pin<Box<dyn std::future::Future<Output = Option<String>>>>;

/// Puts the agent's questions to the user.
pub trait AskUser {
    /// `secret`: the answer is a password or code, so do not show it.
    fn ask(&mut self, question: &str, secret: bool) -> Answer;
}

/// For unattended runs (the benchmark): there is nobody to ask.
pub struct NoOne;

impl AskUser for NoOne {
    fn ask(&mut self, _: &str, _: bool) -> Answer {
        Box::pin(async { None })
    }
}

/// The placeholder the model types for the `n`th secret answer (from 1).
fn secret_token(n: usize) -> String {
    format!("{{{{secret_{n}}}}}")
}

/// `action` with secret placeholders replaced by the real answers, for
/// execution only: the model, the terminal and the trajectory only ever see
/// the placeholder.
fn with_secrets(action: &Action, secrets: &[String]) -> Action {
    match action {
        Action::Type { text } if text.contains("{{secret_") => {
            let mut text = text.clone();
            for (i, secret) in secrets.iter().enumerate() {
                text = text.replace(&secret_token(i + 1), secret);
            }
            Action::Type { text }
        }
        other => other.clone(),
    }
}

/// `text` with every secret answer replaced by its placeholder, for anything
/// that goes to the model, the terminal or the trajectory (an error from a
/// failed `type`, say).
fn scrub(text: &str, secrets: &[String]) -> String {
    let mut text = text.to_string();
    for (i, secret) in secrets.iter().enumerate().filter(|(_, s)| !s.is_empty()) {
        text = text.replace(secret.as_str(), &secret_token(i + 1));
    }
    text
}

/// Questions a task may ask before it counts as needing the user outright.
const MAX_QUESTIONS: usize = 3;

struct Turn {
    image_b64: String,
    /// The same screenshot within `history_pixels`, which replaces
    /// `image_b64` once a newer screenshot exists.
    smaller_b64: Option<String>,
    /// Whether this screenshot looks the same as before the last action.
    unchanged: bool,
    /// What the harness tells the model about the previous action.
    note: String,
    /// The assistant's reply as replayed in history; empty until decided.
    reply: String,
}

/// A call as it is written back into history, in the form the model was
/// asked to use.
fn render_call(call: &Value, tags: bool) -> String {
    if !tags {
        return format!("<tool_call>\n{}\n</tool_call>", json!({"name": "computer_use", "arguments": call}));
    }
    let mut text = String::from("<tool_call>\n<function=computer_use>\n");
    for (name, value) in call.as_object().into_iter().flatten() {
        let value = value.as_str().map_or_else(|| value.to_string(), str::to_string);
        text.push_str(&format!("<parameter={name}>\n{value}\n</parameter>\n"));
    }
    text.push_str("</function>\n</tool_call>");
    text
}

/// How much of a runaway reply is kept in the history.
const RUNAWAY_KEPT: usize = 300;

fn system_prompt(platform: &str, home: Option<&str>, max_actions: usize, code: bool, call_tags: bool) -> String {
    let home_note = match home {
        Some(home) => {
            format!(" The user's home folder is {home}; folders such as Documents, Downloads, Desktop and Pictures are inside it.")
        }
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
                        "enum": ["key", "type", "mouse_move", "left_click", "left_click_drag", "right_click", "middle_click", "double_click", "triple_click", "scroll", "hscroll", "wait", "open_app", "switch_window", "ask_user", "terminate"],
                        "description": "The action to perform:\n* `key`: Press the keys in `keys` together as one combination, e.g. [\"ctrl\", \"s\"] or [\"Return\"].\n* `type`: Type `text` on the keyboard into the focused element. \"\\n\" presses Enter.\n* `mouse_move`: Move the cursor to `coordinate`.\n* `left_click`, `right_click`, `middle_click`, `double_click`, `triple_click`: Click at `coordinate`.\n* `left_click_drag`: Press at `start_coordinate`, drag to `coordinate`, release.\n* `scroll`, `hscroll`: Scroll the wheel at `coordinate` by `pixels` notches.\n* `wait`: Wait `time` seconds for something to finish.\n* `open_app`: Start the application named `app`, or open a file path or URL.\n* `switch_window`: Bring a window that is already open to the front; `app` is part of its title or its application's name.\n* `ask_user`: Ask the user `question` and wait for the answer.\n* `terminate`: End the task and report its `status`."
                    },
                    "keys": {"type": "array", "description": "Keys for `key`, pressed together."},
                    "modifiers": {"type": "array", "description": "Optional, for clicks: keys held during the click, e.g. [\"shift\"] to extend a selection to the clicked point or [\"ctrl\"] to add to it."},
                    "text": {"type": "string", "description": "Text for `type`."},
                    "coordinate": {"type": "array", "description": "[x, y] on the 1000x1000 screen."},
                    "start_coordinate": {"type": "array", "description": "[x, y] where `left_click_drag` starts."},
                    "pixels": {"type": "number", "description": "Wheel notches for `scroll`: positive scrolls up, negative scrolls down."},
                    "time": {"type": "number", "description": "Seconds for `wait`."},
                    "app": {"type": "string", "description": "Application name, file path or URL for `open_app`; part of the window title for `switch_window`."},
                    "question": {"type": "string", "description": "For `ask_user`: one short question the user can answer in a few words."},
                    "secret": {"type": "boolean", "description": "For `ask_user`: true when the answer is a password, one-time code or other credential, so it is never shown or logged."},
                    "status": {"type": "string", "enum": ["success", "failure"], "description": "For `terminate`."},
                    "answer": {"type": "string", "description": "For `terminate`: the answer, when the task asks a question."}
                }
            }
        }
    });
    let platform_notes = match platform {
        "macos" => "The computer is a Mac. Use cmd (not ctrl) for shortcuts: cmd+c, cmd+v, cmd+s, cmd+w, cmd+q, cmd+tab, cmd+space for Spotlight. Start applications with open_app (for example \"Safari\", \"Notes\", \"System Settings\") rather than hunting for them in the Dock. The menu bar of the frontmost application is at the top of the screen. A flat grey rectangle is the console window this agent runs in, hidden on purpose: do not click it or try to read it; if it covers something you need, bring that application's window to the front instead.",
        _ => "The computer runs Linux with a simple window manager. Use ctrl for shortcuts. Start applications with open_app using the program's command name (for example \"xterm\", \"mousepad\", \"pcmanfm\", \"galculator\", \"libreoffice --calc\").",
    };
    let reply_rule = "Every turn, reply with one line starting with \"Thought:\" that says what the screenshot shows and what you will do next, followed by exactly one <tool_call>.";
    let next_rule = if max_actions > 1 {
        format!("\n- To save time, keyboard actions that follow from this screenshot can ride along in the same call: give the first action as usual and up to {} type, key or wait actions, in order, in `next`. Good uses: clicking a field and then typing into it, typing and then pressing Return, a shortcut and then typing. When you click into a text field you can see, put what you will type (and a Return, if needed) in that click's `next` rather than waiting a turn. `next` itself holds only keyboard actions: a further click, drag or scroll needs a new call, after you have seen the screen. Leave `next` out when the first action will open a menu, dialog, page or application you have not seen yet. Example, searching from a visible search box:\n{}", max_actions - 1, render_call(&json!({"action": "left_click", "coordinate": [500, 80], "next": [{"action": "type", "text": "flights to Lisbon"}, {"action": "key", "keys": ["Return"]}]}), call_tags))
    } else {
        String::new()
    };
    let next_property = if max_actions > 1 {
        json!({"type": "array", "description": "Optional: keyboard actions (type, key, wait) to run straight after this one, in order, e.g. [{\"action\": \"type\", \"text\": \"hello\"}, {\"action\": \"key\", \"keys\": [\"Return\"]}]."})
    } else {
        Value::Null
    };
    let mut tool = tool;
    let call_rule = if call_tags {
        "For each function call, give the function name and each argument in this XML format, a list or number written as JSON:\n<tool_call>\n<function=example_function_name>\n<parameter=example_parameter_1>\nvalue_1\n</parameter>\n<parameter=example_parameter_2>\nvalue_2\n</parameter>\n</function>\n</tool_call>"
    } else {
        "For each function call, return a json object with function name and arguments within <tool_call></tool_call> XML tags:\n<tool_call>\n{\"name\": <function-name>, \"arguments\": <args-json-object>}\n</tool_call>"
    };
    let code_rule = if code {
        let shell = if platform == "macos" { "zsh-compatible sh on macOS" } else { "sh on Linux, with python3 available" };
        tool["function"]["parameters"]["properties"]["action"]["enum"]
            .as_array_mut()
            .expect("the action list")
            .insert(13, json!("run_code"));
        let actions = &mut tool["function"]["parameters"]["properties"]["action"]["description"];
        *actions = json!(format!(
            "{}\n* `run_code`: Run the shell script in `code` and get back what it prints.",
            actions.as_str().unwrap_or_default()
        ));
        tool["function"]["parameters"]["properties"]["code"] = json!({"type": "string", "description": "For `run_code`: a shell script. It runs in the home folder, without a terminal, and is stopped after 60 seconds."});
        format!("\n- You can also run a shell script with run_code ({shell}); what it prints comes back as text with the next screenshot. Use it where a script is more exact than the mouse: reading a file's contents or exact values, calculating over data, finding files, checking that a file you saved holds what it should. It runs unseen, with no terminal: do not start applications or anything that waits for input with it (use open_app). Do not use it to change a document that is open in an application: change that in the application, and save there. When the task says to do something in a particular application or to show something on screen, do it there, not with a script.")
    } else {
        String::new()
    };
    if !next_property.is_null() {
        tool["function"]["parameters"]["properties"]["next"] = next_property;
    }
    format!(
        "You are an agent that completes tasks on a computer by looking at screenshots and using the mouse and keyboard.\n\n\
# Tools\n\nYou may call one function per turn to act on the computer.\n\n\
You are provided with function signatures within <tools></tools> XML tags:\n<tools>\n{tool}\n</tools>\n\n\
{call_rule}\n\n\
# How to work\n\n\
- {platform_notes}{home_note}\n\
- {reply_rule}{next_rule}\n\
- After each action you receive a new screenshot. Check that the last action did what you intended before going on; if it did not, try a different way instead of repeating it.\n\
- Click a text field before typing into it. To replace existing text, select it first (triple_click or select-all) and then type.\n\
- Prefer keyboard shortcuts and typing exact paths or names over long mouse sequences when they are reliable.\n\
- To go back to a window that is already open, use switch_window with part of its title rather than open_app (which may start a second copy) or hunting for it on screen.{code_rule}\n\
- Changes to an existing file or setting only count once saved or applied; a file must end up exactly where the task says, with the requested name and format. Do not save a new, untitled document unless the task asks for it to be saved.\n\
- Do exactly what the task asks and nothing more. Dismiss dialogs that are in the way.\n\
- You only see the last few screenshots; older ones are removed. When the screen shows information you will need later (values to copy, a list of people, numbers to add up), write all of it out in full in your Thought at that moment, and work from those notes afterwards.\n\
- Never invent a value. A URL, name, number or path you enter must come from the task or from what is on screen (for a page's address, read it from the browser's address bar).\n\
- When a task needs arithmetic, write out each number and the running total in your Thought before giving the result.\n\
- Use ask_user only for something only the user can supply: a password or one-time code, a choice the task leaves open that matters (which of several matching contacts, files or accounts), or a go-ahead before something hard to undo that the task did not clearly ask for (sending, buying, deleting). Ask one short question that can be answered in a few words, with secret set to true when asking for a password or code; the answer arrives with the next screenshot. Never repeat a secret answer in your Thought. Never ask about something you can see or work out, and never ask permission for what the task already says to do.\n\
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
    let longest = shot.width().max(shot.height());
    encode_scaled(shot, model_edge(longest, edge) as f64 / longest as f64)
}

/// The screenshot as it is kept in history: within `pixels`, or `None` when
/// that would be no smaller than what the model was sent in the first place.
fn encode_for_history(shot: &RgbImage, edge: u32, pixels: u32) -> Result<Option<String>> {
    let longest = shot.width().max(shot.height());
    let sent = model_edge(longest, edge) as f64 / longest as f64;
    let scale = (pixels as f64 / (shot.width() as f64 * shot.height() as f64)).sqrt();
    if pixels == 0 || scale >= sent * 0.98 {
        return Ok(None);
    }
    encode_scaled(shot, scale).map(Some)
}

fn encode_scaled(shot: &RgbImage, scale: f64) -> Result<String> {
    let (w, h) = shot.dimensions();
    let mut png = Vec::new();
    let encoder = image::codecs::png::PngEncoder::new_with_quality(
        &mut png,
        image::codecs::png::CompressionType::Fast,
        image::codecs::png::FilterType::Adaptive,
    );
    if (scale - 1.0).abs() > 0.02 {
        let (nw, nh) = ((w as f64 * scale).round() as u32, (h as f64 * scale).round() as u32);
        // SIMD resize: the `image` crate's own took half a second to enlarge
        // a 1080p screenshot, this takes about 30 ms.
        use fast_image_resize::{FilterType, ResizeAlg, ResizeOptions, Resizer};
        let filter = if scale > 1.0 { FilterType::CatmullRom } else { FilterType::Bilinear };
        let mut scaled = RgbImage::new(nw.max(1), nh.max(1));
        Resizer::new().resize(shot, &mut scaled, &ResizeOptions::new().resize_alg(ResizeAlg::Convolution(filter)))?;
        image::ImageEncoder::write_image(encoder, &scaled, scaled.width(), scaled.height(), image::ExtendedColorType::Rgb8)?;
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

/// Whether an action is expected to change what is on screen.
fn changes_screen(action: &Action) -> bool {
    !matches!(action, Action::Wait { .. } | Action::MouseMove { .. } | Action::AskUser { .. })
}

/// Where an action points, if anywhere.
fn target(action: &Action) -> Option<GridPoint> {
    match action {
        Action::Click { at, .. } | Action::MouseMove { at } => Some(*at),
        Action::Drag { from, .. } => Some(*from),
        Action::Scroll { at, .. } => *at,
        _ => None,
    }
}

/// Fraction of the square around `point` (a grid point) whose pixels clearly
/// differ between two screenshots. Small differences (a text cursor, font
/// smoothing) are ignored, and so is everything outside the square, such as a
/// video playing elsewhere on screen.
fn changed_near(a: &RgbImage, b: &RgbImage, point: GridPoint) -> f64 {
    if a.dimensions() != b.dimensions() {
        return 1.0;
    }
    let (w, h) = a.dimensions();
    let half = (w.max(h) / 32).max(8) as i64;
    let cx = (point.0.clamp(0.0, 1000.0) / 1000.0 * (w - 1) as f64) as i64;
    let cy = (point.1.clamp(0.0, 1000.0) / 1000.0 * (h - 1) as f64) as i64;
    let (mut total, mut differing) = (0u32, 0u32);
    for y in (cy - half).max(0)..(cy + half).min(h as i64) {
        for x in (cx - half).max(0)..(cx + half).min(w as i64) {
            let (pa, pb) = (a.get_pixel(x as u32, y as u32).0, b.get_pixel(x as u32, y as u32).0);
            total += 1;
            if pa.iter().zip(pb).any(|(p, q)| p.abs_diff(q) > 24) {
                differing += 1;
            }
        }
    }
    differing as f64 / total.max(1) as f64
}

/// Below this fraction of changed pixels, the screen counts as unchanged.
const NO_CHANGE: f64 = 0.0002;
/// Two screenshots this close are the same screen: a blinking text cursor
/// changes a few pixels forever.
const STILL: f64 = 0.0005;
/// Time between screenshots while waiting for the screen to settle.
const SETTLE_POLL: Duration = Duration::from_millis(120);

/// Milliseconds since `clock` was last read, restarting it.
fn lap(clock: &mut Instant) -> u64 {
    let ms = clock.elapsed().as_millis() as u64;
    *clock = Instant::now();
    ms
}

/// The tool calls of a reply, whatever the wording of the thought before them.
fn calls(reply: &str) -> Option<&str> {
    reply.find("<tool_call>").map(|at| &reply[at..])
}

/// Screenshots until two in a row match, so the model sees a finished
/// animation or page load rather than a frame from the middle of it.
///
/// `before` is the screen as it was before an action that should have changed
/// it. A screen that has not reacted yet looks settled, so how long to wait
/// depends on how much has changed since `before`:
/// - a large change (a window, a page, a dialog) is the reaction itself, and
///   two matching frames end the wait at once;
/// - a small one may be only a hover highlight or a pressed button ahead of
///   the real response, so it gets `SMALL_CHANGE` first;
/// - none at all gets `REACTION`, for an app that is slow to respond.
///
/// Also returns the fraction of the screen that differs from `before`.
///
/// `first` is the screenshot already taken one poll after the action.
async fn settled_screenshot(
    computer: &mut dyn Computer,
    started: Instant,
    first: &RgbImage,
    before: Option<&RgbImage>,
) -> Result<(RgbImage, Option<f64>)> {
    const LARGE_CHANGE: f64 = 0.01;
    const SMALL_CHANGE: Duration = Duration::from_millis(500);
    const REACTION: Duration = Duration::from_millis(900);
    const LIMIT: Duration = Duration::from_millis(2600);
    let mut last = first.clone();
    loop {
        tokio::time::sleep(SETTLE_POLL).await;
        let next = computer.screenshot()?;
        let waited = started.elapsed();
        if changed_fraction(&last, &next) < STILL || waited >= LIMIT {
            let changed = before.map(|b| changed_fraction(b, &next));
            let enough = match changed {
                None => Duration::ZERO,
                Some(changed) if changed >= LARGE_CHANGE => Duration::ZERO,
                Some(changed) if changed >= NO_CHANGE => SMALL_CHANGE,
                Some(_) => REACTION,
            };
            if waited >= enough.min(LIMIT) {
                return Ok((next, changed));
            }
        }
        last = next;
    }
}

/// The turn that shows the model `shot`, where `changed` is how much of the
/// screen differs from before the last action.
fn turn_for(shot: &RgbImage, changed: Option<f64>, note: &str, edge: u32) -> Result<Turn> {
    let mut note = note.to_string();
    let unchanged = changed.is_some_and(|changed| changed < NO_CHANGE);
    if unchanged {
        note.push_str(" The screen looks the same as before your last action. A click that only places the cursor or focuses a field changes nothing visible, so that may be fine; otherwise the action had no effect.");
    }
    Ok(Turn { image_b64: encode_for_model(shot, edge)?, smaller_b64: None, unchanged, note, reply: String::new() })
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
        Action::SwitchWindow { name } => {
            computer.focus_window(name)?;
            std::thread::sleep(Duration::from_millis(300));
            Ok(())
        }
        // Handled by the caller, which needs the answer or the output.
        Action::Terminate { .. } | Action::AskUser { .. } | Action::RunCode { .. } => Ok(()),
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
pub async fn first_action(llm: &Llm, shot: &RgbImage, platform: &str, task: &str, image_edge: u32) -> Result<crate::action::Decision> {
    let turn = Turn {
        image_b64: encode_for_model(shot, image_edge)?,
        smaller_b64: None,
        unchanged: false,
        note: "This is the current screen.".to_string(),
        reply: String::new(),
    };
    let messages = build_messages(
        &system_prompt(platform, None, AgentConfig::default().max_actions, false, AgentConfig::default().call_tags),
        task,
        &[turn],
        1,
    );
    Ok(decide(&llm.complete(&messages).await?))
}

/// A better aim for a click at `at` that did nothing: the model is shown only
/// the enlarged surroundings and asked to point at the same thing again. At
/// full size it puts a small control a few pixels off, and told that it
/// missed it still answers with the same coordinates; asked on the
/// enlarged image, it can tell the control from its label. (Showing it the
/// close-up beside the screenshot made things worse: it took the second
/// image for the screen at another scale and began to say the window kept
/// resizing.)
async fn re_aim(llm: &Llm, shot: &RgbImage, at: GridPoint, thought: &str, platform: &str, edge: u32) -> Option<GridPoint> {
    let (x0, y0, cw, ch) = crate::marks::closeup_region(shot, at);
    let crop = image::imageops::crop_imm(shot, x0, y0, cw, ch).to_image();
    let task = format!(
        "This is an enlarged part of a screen. Click the one control this note is about, in the middle of the control itself rather than its label. Ignore any coordinates in the note; they are for a different image. The note: {thought}"
    );
    let Ok(Action::Click { at: (x, y), .. }) = first_action(llm, &crop, platform, &task, edge).await.ok()?.action else {
        return None;
    };
    let (w, h) = shot.dimensions();
    let full = |v: f64, origin: u32, part: u32, whole: u32| {
        (origin as f64 + v.clamp(0.0, 1000.0) / 1000.0 * part.saturating_sub(1) as f64) / whole.saturating_sub(1).max(1) as f64 * 1000.0
    };
    Some((full(x, x0, cw, w), full(y, y0, ch, h)))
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
        Action::SwitchWindow { name } => format!("switch to window {name:?}"),
        Action::RunCode { code } => format!("run {:?}", crate::llm::snippet(code)),
        Action::AskUser { question, .. } => format!("ask {question:?}"),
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
    ask: &mut dyn AskUser,
) -> RunResult {
    let started = Instant::now();
    let mut result = RunResult { outcome: Outcome::MaxSteps, steps: 0, seconds: 0.0, prompt_tokens: 0, completion_tokens: 0 };
    let system =
        system_prompt(computer.platform(), config.home.as_deref(), config.max_actions, config.code != CodeMode::Off, config.call_tags);
    let mut turns: Vec<Turn> = Vec::new();
    let mut log: Vec<Value> = Vec::new();
    let mut note = "This is the current screen.".to_string();
    let mut previous_shot: Option<Arc<RgbImage>> = None;
    let mut previous_actions: Vec<Action> = Vec::new();
    let mut previous_told: Option<String> = None;
    let mut questions = 0usize;
    let mut secrets: Vec<String> = Vec::new();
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
        let mut clock = Instant::now();
        let visible = previous_actions.iter().any(changes_screen);
        let before = previous_shot.clone().filter(|_| visible);
        let started = Instant::now();
        tokio::time::sleep(SETTLE_POLL).await;
        let first = match computer.screenshot() {
            Ok(s) => s,
            Err(e) => break Outcome::Error(format!("screenshot failed: {e:#}")),
        };
        // The screenshot before this one is history now.
        if let Some(past) = turns.last_mut() {
            if let Some(smaller) = past.smaller_b64.take() {
                past.image_b64 = smaller;
            }
        }
        // Most screens have finished changing by the first screenshot, so the
        // model is asked about that one at once, while the wait for the
        // screen to settle goes on. If the settled screen turns out to be a
        // different one, that call is dropped and made again.
        let step_note = std::mem::take(&mut note);
        // The model answers the same way to the same input, and a loop makes
        // each step's input the same as the last. Once it is repeating
        // itself, let it answer differently.
        let temperature = if repeats >= 2 || bad_replies > 0 { 0.7 } else { llm.config.temperature };
        let first_changed = before.as_deref().map(|b| changed_fraction(b, &first));
        let encoding = Instant::now();
        match turn_for(&first, first_changed, &step_note, config.image_edge) {
            Ok(turn) => turns.push(turn),
            Err(e) => break Outcome::Error(format!("encoding screenshot failed: {e:#}")),
        }
        let mut encode_ms = encoding.elapsed().as_millis() as u64;
        let (shot, changed, early) = {
            let messages = build_messages(&system, task, &turns, config.history_images);
            let call = async {
                if config.early_call {
                    llm.complete_at(&messages, temperature).await
                } else {
                    std::future::pending().await
                }
            };
            let settle = settled_screenshot(computer, started, &first, before.as_deref());
            tokio::pin!(call, settle);
            let mut answer = None;
            let settled = loop {
                tokio::select! {
                    settled = &mut settle => break settled,
                    completion = &mut call, if answer.is_none() => answer = Some(completion),
                }
            };
            let (shot, changed) = match settled {
                Ok(s) => s,
                Err(e) => break 'steps Outcome::Error(format!("screenshot failed: {e:#}")),
            };
            let unchanged = |c: Option<f64>| c.is_some_and(|c| c < NO_CHANGE);
            // Exactly the same, not merely close: a digit appearing in a cell
            // or a ticked box is a handful of pixels, and the model must not
            // be shown the screen without it.
            let same = config.early_call && first == shot && unchanged(first_changed) == unchanged(changed);
            let early = match (same, answer) {
                (false, _) => None,
                (true, Some(completion)) => Some(completion),
                (true, None) => Some(call.await),
            };
            (shot, changed, early)
        };
        let settle_ms = lap(&mut clock);
        if let Some(dir) = &config.run_dir {
            let _ = shot.save(dir.join(format!("step_{:02}.png", result.steps)));
        }
        let save_ms = lap(&mut clock);
        let was_early = early.is_some();
        let completion = match early {
            Some(completion) => completion,
            None => {
                let encoding = Instant::now();
                match turn_for(&shot, changed, &step_note, config.image_edge) {
                    Ok(turn) => *turns.last_mut().expect("just pushed") = turn,
                    Err(e) => break Outcome::Error(format!("encoding screenshot failed: {e:#}")),
                }
                encode_ms += encoding.elapsed().as_millis() as u64;
                let messages = build_messages(&system, task, &turns, config.history_images);
                llm.complete_at(&messages, temperature).await
            }
        };
        let image_kb = turns.last().expect("just pushed").image_b64.len() as u64 * 3 / 4 / 1024;
        let shot = Arc::new(shot);
        previous_shot = Some(shot.clone());
        // The smaller copy is not needed until the next step. If making it
        // fails, history keeps the full size.
        if config.history_images > 1 {
            let (edge, pixels) = (config.image_edge, config.history_pixels);
            let smaller = tokio::task::spawn_blocking(move || encode_for_history(&shot, edge, pixels));
            turns.last_mut().expect("just pushed").smaller_b64 = smaller.await.ok().and_then(Result::ok).flatten();
        }
        let completion = match completion {
            Ok(c) => c,
            Err(e) => break Outcome::Error(format!("model call failed: {e:#}")),
        };
        let model_ms = lap(&mut clock);
        result.prompt_tokens += completion.prompt_tokens;
        result.completion_tokens += completion.completion_tokens;
        result.steps += 1;
        let decision = decide(&completion);
        let turn = turns.last_mut().expect("just pushed");
        turn.reply = format!("Thought: {}", decision.thought);
        for call in std::iter::once(&decision.call_json).chain(decision.more.iter().map(|(call, _)| call)) {
            turn.reply.push_str(&format!("\n{}", render_call(call, config.call_tags)));
        }
        if config.verbose {
            eprintln!("  [{:>2}] {}", result.steps, decision.thought.replace('\n', " "));
        }
        let mut entry = json!({
            "step": result.steps,
            "thought": decision.thought,
            "call": decision.call_json,
            "provider": completion.provider,
            // Where the step's time went, to keep the loop honest about speed.
            "ms": {"settle": settle_ms, "save": save_ms, "encode": encode_ms, "model": model_ms},
            // Whether the model was asked before the screen had settled.
            "early": was_early,
            "image_kb": image_kb,
            "tokens": [completion.prompt_tokens, completion.completion_tokens],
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
                // A reply that ran to the length limit without a call is the
                // model repeating a phrase until it is cut off. Shown back
                // whole, it is two thousand tokens of that phrase, and the
                // next reply continues it.
                let ran_on = decision.call_json.is_null() && completion.completion_tokens >= u64::from(llm.config.max_tokens);
                if ran_on {
                    let kept: String = completion.content.chars().take(RUNAWAY_KEPT).collect();
                    turn.reply = format!("{kept} … (cut off)");
                }
                if bad_replies >= 3 {
                    break 'steps Outcome::Error(format!("the model kept sending unusable actions: {problem}"));
                }
                note = if ran_on {
                    "Your last reply repeated itself until it was cut off, before any <tool_call>. Reply with a Thought of a few sentences and one <tool_call>. If you were writing something long to type, make it much shorter or do the job another way.".to_string()
                } else {
                    format!("Your last reply could not be used: {problem}. Reply with a Thought line and a <tool_call>.")
                };
                previous_actions.clear();
                // An unusable reply breaks a run of repeats: the turn before
                // the next reply is this one, not a copy of it.
                previous_told = None;
                continue;
            }
        };
        if let Action::Terminate { success, answer } = &action {
            if config.verbose {
                eprintln!("       → {}", describe(&action));
            }
            entry["action"] = json!(describe(&action));
            log.push(entry);
            break if *success { Outcome::Done { answer: answer.clone() } } else { Outcome::Infeasible };
        }

        // The actions this reply asked for, cut down to what may run.
        let mut batch = vec![action];
        let mut batch_note = String::new();
        for (i, (_, parsed)) in decision.more.into_iter().enumerate() {
            match parsed {
                // Measured on a Mac calculator: chained clicks after the first
                // were planned from the layout, not pointed at, and missed
                // (8 for 1, 6 for 7), while single clicks all landed.
                Ok(next) if !matches!(next, Action::Type { .. } | Action::Key { .. } | Action::Wait { .. }) => {
                    batch_note.push_str(&format!(" Action {} of your reply ({}) was not run: only type, key and wait actions may follow in `next`; give each click its own call after looking at the screen.", i + 2, describe(&next)));
                    break;
                }
                Ok(next) => batch.push(next),
                Err(problem) => {
                    batch_note.push_str(&format!(
                        " Action {} of your reply could not be used ({problem}); it and any after it were not run.",
                        i + 2
                    ));
                    break;
                }
            }
        }
        if batch.len() > config.max_actions {
            batch_note.push_str(&format!(" Only the first {} actions of your reply were run.", config.max_actions));
            batch.truncate(config.max_actions);
        }
        // A task is only finished once its result has been seen.
        if let Some(i) = batch.iter().position(|a| matches!(a, Action::Terminate { .. })) {
            batch.truncate(i);
            batch_note.push_str(" You called terminate in the same reply as other actions, so it was ignored: check the result on this screen and call terminate on its own if the task is done.");
        }
        // Nothing runs after a question: the answer may change the plan.
        if let Some(i) = batch.iter().position(|a| matches!(a, Action::AskUser { .. })) {
            batch.truncate(i + 1);
        }

        // What the model asked for, which is what counts as a repeat.
        let told = batch.iter().map(describe).collect::<Vec<_>>().join("; ");
        // The same click again on a screen that did not react to it the
        // first time: aim it again on the enlarged surroundings.
        let missed = turns.last().is_some_and(|t| t.unchanged) && previous_told.as_deref() == Some(told.as_str());
        if let (true, [Action::Click { at, .. }], Some(seen)) = (missed, batch.as_mut_slice(), &previous_shot) {
            if let Some(better) = re_aim(llm, seen, *at, &decision.thought, computer.platform(), config.image_edge).await {
                batch_note.push_str(&format!(
                    " Your click at ({:.0}, {:.0}) had already done nothing once, so it was aimed again on a close-up and went to ({:.0}, {:.0}) instead.",
                    at.0, at.1, better.0, better.1
                ));
                *at = better;
            }
        }
        entry["action"] = json!(batch.iter().map(describe).collect::<Vec<_>>().join("; "));
        if batch.len() > 1 {
            entry["actions"] = json!(batch.iter().map(describe).collect::<Vec<_>>());
        }
        repeats = if previous_told.as_deref() == Some(told.as_str()) { repeats + 1 } else { 0 };
        // A transcript that shows the same reply several times over is one
        // the model continues with the same reply again: it once clicked a
        // spot 38 times running through every warning. Keep one copy.
        // Only a turn that really is a copy goes, and never a question: its
        // note carries the user's answer.
        if repeats >= 2
            && turns.len() >= 2
            && !batch.iter().any(|a| matches!(a, Action::AskUser { .. }))
            && calls(&turns[turns.len() - 2].reply) == calls(&turns[turns.len() - 1].reply)
        {
            turns.remove(turns.len() - 2);
        }
        // A loop of two or three actions never repeats one back to back.
        let seen_before = recent.iter().filter(|past| **past == told).count();
        recent.push(told.clone());
        if recent.len() > 12 {
            recent.remove(0);
        }

        clock = Instant::now();
        let mut ran: Vec<Action> = Vec::new();
        let mut failure: Option<String> = None;
        let mut cut_short = false;
        let mut answered: Option<String> = None;
        for (i, action) in batch.iter().enumerate() {
            if i > 0 {
                if cancel.load(Ordering::Relaxed) {
                    break;
                }
                // Later actions were planned on the screenshot the model saw.
                // If the place this one acts on has changed since (a dialog
                // or menu over it, a new page), it would land on the wrong
                // thing. Keys and typing go where the last click put focus.
                std::thread::sleep(Duration::from_millis(200));
                let check_at = target(action).or_else(|| ran.iter().rev().find_map(target));
                let moved_on = matches!(ran.last(), Some(Action::Open { .. }))
                    || match (check_at, &previous_shot) {
                        (Some(point), Some(seen)) => computer.screenshot().map_or(true, |now| changed_near(seen, &now, point) > 0.35),
                        _ => false,
                    };
                if moved_on {
                    cut_short = true;
                    break;
                }
            }
            if config.verbose {
                eprintln!("       → {}", describe(action));
            }
            if let Action::AskUser { question, secret } = action {
                questions += 1;
                if config.verbose {
                    eprintln!("❓ {question}");
                }
                let answer = if questions > MAX_QUESTIONS { None } else { ask.ask(question, *secret).await };
                if cancel.load(Ordering::Relaxed) {
                    log.push(entry);
                    break 'steps Outcome::Cancelled;
                }
                let Some(answer) = answer else {
                    entry["error"] = json!("nobody answered");
                    log.push(entry);
                    break 'steps Outcome::NeedsUser { question: question.clone() };
                };
                if *secret {
                    // The model never receives a secret: it types a
                    // placeholder, which becomes the answer only as it is
                    // typed. So the secret stays out of the model provider,
                    // the terminal and the trajectory.
                    secrets.push(answer);
                    let token = secret_token(secrets.len());
                    if config.verbose {
                        eprintln!("💬 (answer hidden; the model types it as {token})");
                    }
                    entry["answer"] = json!("<redacted>");
                    answered = Some(format!(" You asked the user {question:?}. The answer is secret and hidden from you: to enter it, use the type action with the text {token} exactly, and it is replaced by the real answer as it is typed."));
                } else {
                    if config.verbose {
                        eprintln!("💬 {answer}");
                    }
                    entry["answer"] = json!(answer);
                    answered = Some(format!(" You asked the user {question:?} and they answered: {answer:?}"));
                }
                ran.push(action.clone());
                break;
            }
            if let Action::RunCode { code } = action {
                let allowed = match config.code {
                    CodeMode::Off => false,
                    CodeMode::On => true,
                    CodeMode::Ask => {
                        eprintln!("⚠️  The agent wants to run this script:\n{code}");
                        let reply = ask.ask("May I run the script shown on the terminal? Say yes or no.", false).await;
                        reply.is_some_and(|r| {
                            matches!(
                                r.trim().trim_end_matches('.').to_ascii_lowercase().as_str(),
                                "y" | "yes" | "yeah" | "yep" | "ok" | "okay" | "sure"
                            )
                        })
                    }
                };
                if cancel.load(Ordering::Relaxed) {
                    log.push(entry);
                    break 'steps Outcome::Cancelled;
                }
                if !allowed {
                    failure = Some(
                        "Your script was not run: running scripts is not allowed here. Do this with the mouse and keyboard instead.".into(),
                    );
                    break;
                }
                // A secret may not go into a script: its text is logged.
                match computer.run_code(code, CODE_LIMIT) {
                    Ok(output) => {
                        let output = scrub(&clip_output(&output), &secrets);
                        entry["output"] = json!(output);
                        if config.verbose {
                            eprintln!("       ⇠ {}", crate::llm::snippet(&output));
                        }
                        answered = Some(if output.is_empty() {
                            " Your script ran and printed nothing.".into()
                        } else {
                            format!(" Your script printed:\n{output}")
                        });
                    }
                    Err(e) => failure = Some(format!("Your script could not be run: {e:#}.")),
                }
                ran.push(action.clone());
                break;
            }
            let result = execute(computer, &with_secrets(action, &secrets));
            ran.push(action.clone());
            // A key the model holds stays down for one action only: a forgotten
            // shift turns every later click and keystroke into something else.
            match action {
                Action::Hold { keys, down: true } => held = keys.clone(),
                _ if !held.is_empty() => {
                    if let Ok(combo) = parse_combo(&held) {
                        let _ = computer.hold(&combo, false);
                    }
                    held.clear();
                }
                _ => {}
            }
            if let Err(e) = result {
                let e = scrub(&format!("{e:#}"), &secrets);
                failure = Some(if batch.len() > 1 {
                    format!("Action {} ({}) failed: {e}.", i + 1, describe(action))
                } else {
                    format!("Your last action failed: {e}.")
                });
                break;
            }
        }

        entry["ms"]["act"] = json!(lap(&mut clock));
        if let (Some(dir), Some(seen)) = (&config.run_dir, &previous_shot) {
            if let Some(marked) = crate::marks::mark_actions(seen, &ran) {
                let _ = marked.save(dir.join(format!("step_{:02}_actions.png", result.steps - 1)));
            }
        }
        entry["ms"]["marks"] = json!(lap(&mut clock));

        note = if ran.len() > 1 { "This is the screen after your last actions." } else { "This is the screen after your last action." }
            .to_string();
        if let Some(failure) = &failure {
            entry["error"] = json!(failure);
            note = failure.clone();
        } else if repeats >= 2 {
            note.push_str(&format!(" You have now taken this same action {} times in a row. Do not take it again. If it was meant to place the cursor or focus a field, it has done that: carry on with the next step (typing, for example). Otherwise it is not working, so do something different.", repeats + 1));
        } else if seen_before >= 3 {
            note.push_str(" You are going round in circles: you have taken this exact action several times recently. The approach is not working; do something different (a menu, a dialog or a keyboard shortcut instead).");
        }
        if cut_short {
            note.push_str(&format!(
                " Only the first {} of your {} actions ran: the screen changed, so the rest were planned on an old screenshot.",
                ran.len(),
                batch.len()
            ));
        }
        note.push_str(&batch_note);
        if let Some(answered) = answered {
            note.push_str(&answered);
        }
        log.push(entry);
        previous_told = Some(told);
        previous_actions = ran;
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
        let turn =
            |n: &str| Turn { image_b64: "AAAA".into(), smaller_b64: None, unchanged: false, note: n.into(), reply: "Thought: x".into() };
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
    fn secrets_are_filled_in_only_for_typing() {
        let secrets = vec!["hunter2".to_string(), "4821".to_string()];
        let typed = with_secrets(&Action::Type { text: "{{secret_1}}\n".into() }, &secrets);
        assert_eq!(typed, Action::Type { text: "hunter2\n".into() });
        let code = with_secrets(&Action::Type { text: "code {{secret_2}}".into() }, &secrets);
        assert_eq!(code, Action::Type { text: "code 4821".into() });
        let plain = Action::Type { text: "hello".into() };
        assert_eq!(with_secrets(&plain, &secrets), plain);
        assert_eq!(describe(&Action::Type { text: "{{secret_1}}".into() }), "type \"{{secret_1}}\"", "logs keep the placeholder");
        assert_eq!(scrub("xdotool type hunter2 failed", &secrets), "xdotool type {{secret_1}} failed");
    }

    #[test]
    fn change_far_from_the_target_is_ignored() {
        let a = RgbImage::from_pixel(1000, 1000, image::Rgb([255, 255, 255]));
        let mut b = a.clone();
        // A "video" filling the right half changes; the target is on the left.
        for y in 0..1000 {
            for x in 500..1000 {
                b.put_pixel(x, y, image::Rgb([0, 0, 0]));
            }
        }
        assert_eq!(changed_near(&a, &b, (200.0, 500.0)), 0.0);
        assert!(changed_near(&a, &b, (800.0, 500.0)) > 0.9);
        // A text cursor's faint change does not count.
        let mut c = a.clone();
        c.put_pixel(200, 500, image::Rgb([240, 240, 240]));
        assert_eq!(changed_near(&a, &c, (200.0, 500.0)), 0.0);
    }

    #[test]
    fn scripts_are_offered_only_when_allowed() {
        assert!(!system_prompt("linux", None, 5, false, false).contains("run_code"));
        let with = system_prompt("linux", None, 5, true, false);
        assert!(with.contains("\"run_code\"") && with.contains("`run_code`: Run the shell script"));
    }

    #[test]
    fn long_output_keeps_both_ends() {
        let long = format!("start{}end", "x".repeat(3 * CODE_OUTPUT));
        let shown = clip_output(&long);
        assert!(shown.starts_with("start") && shown.ends_with("end") && shown.chars().count() < CODE_OUTPUT + 100);
        assert_eq!(clip_output("short"), "short");
    }

    #[test]
    fn a_call_written_as_tags_reads_back_the_same() {
        let call = json!({"action": "left_click", "coordinate": [500, 80], "next": [{"action": "type", "text": "hi"}]});
        let completion = crate::llm::Completion { content: format!("Thought: go.\n{}", render_call(&call, true)), ..Default::default() };
        assert_eq!(decide(&completion).call_json, call);
        assert!(system_prompt("linux", None, 5, false, true).contains("<function=computer_use>"));
        assert!(!system_prompt("linux", None, 5, false, false).contains("<function="));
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

    fn decoded_size(b64: &str) -> (u32, u32) {
        use base64::Engine;
        let bytes = base64::engine::general_purpose::STANDARD.decode(b64).unwrap();
        image::load_from_memory(&bytes).unwrap().to_rgb8().dimensions()
    }

    #[test]
    fn history_screenshots_fit_the_pixel_budget() {
        let shot = RgbImage::new(1920, 1080);
        let small = encode_for_history(&shot, 0, 1350 * 28 * 28).unwrap().expect("smaller than 2880 wide");
        let (w, h) = decoded_size(&small);
        assert!(w * h <= 1350 * 28 * 28 + 2000 && w > 1300, "{w}x{h}");
        assert_eq!(decoded_size(&encode_for_model(&shot, 0).unwrap()).0, 2880);
    }

    #[test]
    fn history_keeps_full_size_when_the_budget_is_no_smaller() {
        let shot = RgbImage::new(640, 360);
        assert!(encode_for_history(&shot, 640, 1350 * 28 * 28).unwrap().is_none());
        assert!(encode_for_history(&shot, 0, 0).unwrap().is_none());
    }
}
