//! The agent's actions and how they are read out of a model reply.

use crate::llm::Completion;
use serde_json::Value;

/// A point on the model's 1000x1000 grid over the screenshot.
pub type GridPoint = (f64, f64);

#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    Click {
        at: GridPoint,
        button: crate::computer::Button,
        count: u32,
        modifiers: Vec<String>,
    },
    MouseMove {
        at: GridPoint,
    },
    Drag {
        from: GridPoint,
        to: GridPoint,
    },
    /// `amount` is in wheel notches; positive scrolls up.
    Scroll {
        at: Option<GridPoint>,
        amount: i32,
        horizontal: bool,
    },
    Type {
        text: String,
    },
    Key {
        keys: Vec<String>,
    },
    /// Hold keys down (`down`) or let them go, for shift-click and the like.
    Hold {
        keys: Vec<String>,
        down: bool,
    },
    Wait {
        seconds: f64,
    },
    Open {
        target: String,
    },
    /// Run a shell script and read what it prints.
    RunCode {
        code: String,
    },
    /// Bring an open window to the front by part of its title.
    SwitchWindow {
        name: String,
    },
    /// Ask the user something only they can answer; the reply comes back as a
    /// note. `secret` answers (passwords, codes) are never echoed or logged.
    AskUser {
        question: String,
        secret: bool,
    },
    Terminate {
        success: bool,
        answer: Option<String>,
    },
}

fn number(value: &Value) -> Option<f64> {
    match value {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

fn point(value: Option<&Value>) -> Option<GridPoint> {
    match value? {
        Value::Array(items) if items.len() >= 2 => Some((number(&items[0])?, number(&items[1])?)),
        // [[512, 300]]: the pair wrapped in a list of its own.
        Value::Array(items) if items.len() == 1 => point(items.first()),
        // "[512, 300]" or "512, 300" as a string.
        Value::String(s) => {
            let nums: Vec<f64> = s.split(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-')).filter_map(|p| p.parse().ok()).collect();
            (nums.len() >= 2).then(|| (nums[0], nums[1]))
        }
        _ => None,
    }
}

fn text(args: &Value, names: &[&str]) -> Option<String> {
    names.iter().find_map(|n| args.get(*n).and_then(Value::as_str)).map(str::to_string)
}

/// Builds an action from a `computer_use` call's arguments.
pub fn from_args(args: &Value) -> Result<Action, String> {
    use crate::computer::Button;
    let name = args.get("action").and_then(Value::as_str).ok_or("missing \"action\"")?;
    let at = point(args.get("coordinate"));
    let need_at = || at.ok_or_else(|| format!("{name} needs \"coordinate\": [x, y]"));
    let modifiers: Vec<String> = ["modifiers", "key_down", "keys"]
        .iter()
        .find_map(|name| args.get(*name).and_then(Value::as_array))
        .map(|keys| keys.iter().filter_map(|k| k.as_str().map(str::to_string)).collect())
        .unwrap_or_default();
    let click = |button, count| Ok(Action::Click { at: need_at()?, button, count, modifiers: modifiers.clone() });
    match name {
        "left_click" | "click" => click(Button::Left, 1),
        "right_click" => click(Button::Right, 1),
        "middle_click" => click(Button::Middle, 1),
        "double_click" => click(Button::Left, 2),
        "triple_click" => click(Button::Left, 3),
        "mouse_move" | "move" | "hover" => Ok(Action::MouseMove { at: need_at()? }),
        "left_click_drag" | "drag" => {
            let from = point(args.get("start_coordinate")).ok_or("left_click_drag needs \"start_coordinate\": [x, y]")?;
            Ok(Action::Drag { from, to: need_at()? })
        }
        "scroll" | "hscroll" => {
            let raw = args.get("pixels").or_else(|| args.get("amount")).and_then(number).unwrap_or(-5.0);
            // Models trained on pixel deltas send hundreds; treat those as pixels.
            let notches = if raw.abs() > 30.0 { raw / 60.0 } else { raw };
            let amount = (notches.round() as i32).clamp(-30, 30);
            let amount = if amount == 0 { raw.signum() as i32 } else { amount };
            Ok(Action::Scroll { at, amount, horizontal: name == "hscroll" })
        }
        "type" | "write" => {
            let text = text(args, &["text", "content"]).ok_or("type needs \"text\"")?;
            Ok(Action::Type { text })
        }
        "key" | "hotkey" | "press" => {
            let keys = match args.get("keys").or_else(|| args.get("key")) {
                Some(Value::Array(items)) => items.iter().filter_map(|k| k.as_str().map(str::to_string)).collect::<Vec<_>>(),
                Some(Value::String(s)) => vec![s.clone()],
                _ => Vec::new(),
            };
            // The model sometimes splits a shortcut the way a click is
            // written: {"keys": ["s"], "modifiers": ["ctrl"]}.
            let held = args.get("modifiers").and_then(Value::as_array).cloned().unwrap_or_default();
            let mut keys: Vec<String> =
                held.iter().filter_map(|k| k.as_str().map(str::to_string)).filter(|m| !keys.contains(m)).chain(keys.clone()).collect();
            keys.dedup();
            if keys.is_empty() {
                return Err("key needs \"keys\": [\"ctrl\", \"c\"]".into());
            }
            Ok(Action::Key { keys })
        }
        "key_down" | "key_up" => {
            let keys = match args.get("keys").or_else(|| args.get("key")) {
                Some(Value::Array(items)) => items.iter().filter_map(|k| k.as_str().map(str::to_string)).collect::<Vec<_>>(),
                Some(Value::String(s)) => vec![s.clone()],
                _ => Vec::new(),
            };
            if keys.is_empty() {
                return Err(format!("{name} needs \"keys\": [\"shift\"]"));
            }
            Ok(Action::Hold { keys, down: name == "key_down" })
        }
        "wait" => {
            let seconds = args.get("time").or_else(|| args.get("seconds")).and_then(number).unwrap_or(1.0);
            Ok(Action::Wait { seconds: seconds.clamp(0.1, 10.0) })
        }
        "open_app" | "open" => {
            let target = text(args, &["app", "name", "target", "text"]).ok_or("open_app needs \"app\"")?;
            Ok(Action::Open { target })
        }
        "run_code" | "run_command" | "shell" | "bash" => {
            let code = text(args, &["code", "command", "text"])
                .filter(|c| !c.trim().is_empty())
                .ok_or("run_code needs \"code\": the shell script to run")?;
            Ok(Action::RunCode { code })
        }
        "switch_window" | "focus_window" | "activate_window" => {
            let name = text(args, &["app", "name", "title", "window", "text"])
                .filter(|n| !n.trim().is_empty())
                .ok_or("switch_window needs \"app\": part of the window's title")?;
            Ok(Action::SwitchWindow { name })
        }
        "ask_user" | "call_user" | "ask" => {
            let question = text(args, &["question", "text"]).filter(|q| !q.trim().is_empty()).ok_or("ask_user needs \"question\"")?;
            let secret = args.get("secret").is_some_and(|v| v.as_bool() == Some(true) || v.as_str() == Some("true"));
            Ok(Action::AskUser { question, secret })
        }
        "terminate" | "done" | "answer" => {
            let status = text(args, &["status"]).unwrap_or_else(|| "success".into());
            let success = !matches!(status.to_ascii_lowercase().as_str(), "failure" | "fail" | "failed" | "infeasible");
            Ok(Action::Terminate { success, answer: text(args, &["answer", "text"]) })
        }
        other => Err(format!("unknown action {other:?}")),
    }
}

/// The JSON value that starts at `start`, whatever text follows it.
fn json_value_at(text: &str, start: usize) -> Option<Value> {
    serde_json::Deserializer::from_str(&text[start..]).into_iter::<Value>().next()?.ok()
}

/// A call the model left a brace or two short, which it does every so often
/// (`{"arguments":{"action":"key","keys":["ctrl","a"],"name":"computer_use"}`):
/// everything up to the closing tag, with the missing braces added.
fn unclosed_object(text: &str, start: usize) -> Option<Value> {
    let rest = &text[start..];
    let body = rest[..rest.find("</tool_call>").unwrap_or(rest.len())].trim_end();
    (1..=3).find_map(|missing| serde_json::from_str::<Value>(&format!("{body}{}", "}".repeat(missing))).ok())
}

/// What a reply asked for: the model's stated reasoning and its actions.
#[derive(Debug, Clone, PartialEq)]
pub struct Decision {
    pub thought: String,
    /// The first action.
    pub action: Result<Action, String>,
    /// The call as it is replayed to the model in later turns.
    pub call_json: Value,
    /// Further actions in the same reply, in order, each with its call.
    pub more: Vec<(Value, Result<Action, String>)>,
}

/// The `computer_use` arguments in the JSON object starting at `start`.
fn call_args(content: &str, start: usize) -> Option<Value> {
    let value = json_value_at(content, start).or_else(|| unclosed_object(content, start))?;
    let candidate = value.get("arguments").cloned().unwrap_or(value);
    let candidate = match candidate {
        Value::String(s) => serde_json::from_str(&s).unwrap_or(Value::Null),
        v => v,
    };
    candidate.get("action").is_some().then_some(candidate)
}

/// A call in the other format Qwen models write, one parameter a tag:
/// `<function=computer_use><parameter=action>left_click</parameter>
/// <parameter=coordinate>[500, 12]</parameter></function>`. A value that is
/// JSON (a number, a list) is read as such, anything else as text.
fn function_call(body: &str) -> Option<Value> {
    let mut rest = &body[body.find("<function=")?..];
    let mut args = serde_json::Map::new();
    while let Some(start) = rest.find("<parameter=") {
        rest = &rest[start + "<parameter=".len()..];
        let name_end = rest.find('>')?;
        let value_end = rest.find("</parameter>")?;
        let raw = rest.get(name_end + 1..value_end)?.trim();
        args.insert(rest[..name_end].trim().to_string(), serde_json::from_str(raw).unwrap_or_else(|_| Value::String(raw.to_string())));
        rest = &rest[value_end..];
    }
    args.contains_key("action").then_some(Value::Object(args))
}

/// Reads the decision out of a reply. Providers differ: some parse
/// `<tool_call>` into `tool_calls`, others leave it in the text.
pub fn decide(completion: &Completion) -> Decision {
    let mut thought = completion.content.clone();
    let mut calls: Vec<Value> = completion.tool_calls.iter().map(|(_, a)| a.clone()).collect();
    if calls.is_empty() {
        let content = &completion.content;
        let tags: Vec<usize> = content.match_indices("<tool_call>").map(|(i, _)| i).collect();
        if tags.is_empty() {
            // No tag: take the last object that parses and names an action.
            for (start, _) in content.match_indices('{') {
                if let Some(call) = call_args(content, start) {
                    thought = content[..start].to_string();
                    calls = vec![call];
                }
            }
        } else {
            for &tag in &tags {
                let from = tag + "<tool_call>".len();
                let until = content[from..].find("<tool_call>").map_or(content.len(), |i| from + i);
                let body = &content[from..until];
                if let Some(call) = function_call(body).or_else(|| body.find('{').and_then(|i| call_args(content, from + i))) {
                    calls.push(call);
                }
            }
            if !calls.is_empty() {
                thought = content[..tags[0]].to_string();
            }
        }
    }
    let thought = thought.replace("```json", "").replace("```", "").trim().trim_start_matches("Thought:").trim().to_string();
    // Providers that parse the call out of the reply drop the text around
    // it, so the thought also travels inside the arguments.
    let in_call = calls.first().and_then(|a| a.get("thought")).and_then(Value::as_str).unwrap_or("").trim();
    let thought = if thought.is_empty() { in_call.to_string() } else { thought };
    let thought = if thought.is_empty() { completion.reasoning.trim().to_string() } else { thought };
    let mut calls = calls.into_iter();
    match calls.next() {
        Some(args) => {
            // Actions chained inside the call's `next`, then any further calls.
            let chained: Vec<Value> = args.get("next").and_then(Value::as_array).cloned().unwrap_or_default();
            let more = chained.into_iter().chain(calls).map(|call| (call.clone(), from_args(&call))).collect();
            Decision { thought, action: from_args(&args), call_json: args, more }
        }
        None => Decision { thought, action: Err("no <tool_call> found in the reply".into()), call_json: Value::Null, more: Vec::new() },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::computer::Button;
    use serde_json::json;

    fn reply(content: &str) -> Completion {
        Completion { content: content.to_string(), ..Default::default() }
    }

    #[test]
    fn reads_tagged_call_from_text() {
        let d = decide(&reply(
            "Thought: the Save button is visible.\n<tool_call>\n{\"name\": \"computer_use\", \"arguments\": {\"action\": \"left_click\", \"coordinate\": [558, 437]}}\n</tool_call>",
        ));
        assert_eq!(d.thought, "the Save button is visible.");
        assert_eq!(d.action, Ok(Action::Click { at: (558.0, 437.0), button: Button::Left, count: 1, modifiers: vec![] }));
    }

    #[test]
    fn a_call_missing_its_last_brace_is_still_read() {
        let d = decide(&reply(
            "I'll select all.\n<tool_call>\n{\"arguments\":{\"action\":\"key\",\"keys\":[\"ctrl\",\"a\"],\"name\":\"computer_use\"}\n</tool_call>",
        ));
        assert_eq!(d.thought, "I'll select all.");
        assert!(matches!(d.action, Ok(Action::Key { .. })), "{:?}", d.action);
    }

    #[test]
    fn a_shortcut_split_into_keys_and_modifiers_keeps_its_modifiers() {
        let a = from_args(&json!({"action": "key", "keys": ["s"], "modifiers": ["ctrl"]}));
        assert_eq!(a, Ok(Action::Key { keys: vec!["ctrl".into(), "s".into()] }));
    }

    #[test]
    fn reads_provider_parsed_call() {
        let c = Completion {
            content: "Typing the name.".into(),
            tool_calls: vec![("computer_use".into(), json!({"action": "type", "text": "hello {world}"}))],
            ..Default::default()
        };
        let d = decide(&c);
        assert_eq!(d.action, Ok(Action::Type { text: "hello {world}".into() }));
        assert_eq!(d.thought, "Typing the name.");
    }

    #[test]
    fn braces_inside_strings_do_not_end_the_object() {
        let d = decide(&reply(
            "<tool_call>{\"name\":\"computer_use\",\"arguments\":{\"action\":\"type\",\"text\":\"a } b \\\" {\"}}</tool_call>",
        ));
        assert_eq!(d.action, Ok(Action::Type { text: "a } b \" {".into() }));
    }

    #[test]
    fn untagged_json_still_works() {
        let d = decide(&reply("```json\n{\"action\": \"key\", \"keys\": [\"ctrl\", \"s\"]}\n```"));
        assert_eq!(d.action, Ok(Action::Key { keys: vec!["ctrl".into(), "s".into()] }));
    }

    #[test]
    fn terminate_statuses() {
        let ok = from_args(&json!({"action": "terminate", "status": "success", "answer": "42"}));
        assert_eq!(ok, Ok(Action::Terminate { success: true, answer: Some("42".into()) }));
        let no = from_args(&json!({"action": "terminate", "status": "failure"}));
        assert_eq!(no, Ok(Action::Terminate { success: false, answer: None }));
    }

    #[test]
    fn scroll_accepts_notches_and_pixels() {
        let notches = from_args(&json!({"action": "scroll", "coordinate": [500, 500], "pixels": -5}));
        assert_eq!(notches, Ok(Action::Scroll { at: Some((500.0, 500.0)), amount: -5, horizontal: false }));
        let pixels = from_args(&json!({"action": "scroll", "pixels": 600}));
        assert_eq!(pixels, Ok(Action::Scroll { at: None, amount: 10, horizontal: false }));
    }

    #[test]
    fn reports_what_is_missing() {
        assert!(from_args(&json!({"action": "left_click"})).unwrap_err().contains("coordinate"));
        let nested = from_args(&json!({"action": "left_click", "coordinate": [[651, 783]]}));
        assert!(matches!(nested, Ok(Action::Click { at, .. }) if at == (651.0, 783.0)), "{nested:?}");
        assert!(decide(&reply("I will click the button.")).action.is_err());
        assert!(from_args(&json!({"action": "teleport"})).unwrap_err().contains("unknown action"));
    }

    #[test]
    fn several_calls_in_one_reply_are_all_read() {
        let call = |args: &str| format!("<tool_call>\n{{\"name\": \"computer_use\", \"arguments\": {args}}}\n</tool_call>");
        let d = decide(&reply(&format!(
            "Thought: click 1 then 7.\n{}\n{}\n{}",
            call(r#"{"action": "left_click", "coordinate": [385, 414]}"#),
            call(r#"{"action": "left_click", "coordinate": [385, 312]}"#),
            call(r#"{"action": "teleport"}"#),
        )));
        assert_eq!(d.thought, "click 1 then 7.");
        assert!(matches!(d.action, Ok(Action::Click { at: (385.0, 414.0), .. })));
        assert_eq!(d.more.len(), 2);
        assert!(matches!(d.more[0].1, Ok(Action::Click { at: (385.0, 312.0), .. })));
        assert!(d.more[1].1.is_err());
    }

    #[test]
    fn actions_chained_in_next_follow_the_first() {
        let d = decide(&reply(
            r#"Thought: 1 then 7.
<tool_call>
{"name": "computer_use", "arguments": {"action": "left_click", "coordinate": [385, 414], "next": [{"action": "left_click", "coordinate": [385, 312]}, {"action": "type", "text": "x"}]}}
</tool_call>"#,
        ));
        assert!(matches!(d.action, Ok(Action::Click { at: (385.0, 414.0), .. })));
        assert_eq!(d.more.len(), 2);
        assert!(matches!(d.more[0].1, Ok(Action::Click { at: (385.0, 312.0), .. })));
        assert_eq!(d.more[1].1, Ok(Action::Type { text: "x".into() }));
    }

    #[test]
    fn ask_user_needs_a_question() {
        let a = from_args(&json!({"action": "ask_user", "question": "Which account?"}));
        assert_eq!(a, Ok(Action::AskUser { question: "Which account?".into(), secret: false }));
        let code = from_args(&json!({"action": "ask_user", "question": "What is the code?", "secret": true}));
        assert_eq!(code, Ok(Action::AskUser { question: "What is the code?".into(), secret: true }));
        assert!(from_args(&json!({"action": "ask_user"})).is_err());
    }

    #[test]
    fn reads_a_call_written_as_parameter_tags() {
        let d = decide(&reply(
            "Thought: the clock is in the top bar.\n<tool_call>\n<function=computer_use>\n<parameter=action>\nleft_click\n</parameter>\n<parameter=coordinate>\n[500, 12]\n</parameter>\n</function>\n</tool_call>",
        ));
        assert_eq!(d.action, Ok(Action::Click { at: (500.0, 12.0), button: Button::Left, count: 1, modifiers: vec![] }));
        assert_eq!(d.thought, "the clock is in the top bar.");
        let d = decide(&reply("<tool_call>\n<function=computer_use>\n<parameter=action>type</parameter>\n<parameter=text>hello [world]</parameter>\n</function>\n</tool_call>"));
        assert_eq!(d.action, Ok(Action::Type { text: "hello [world]".into() }));
    }

    #[test]
    fn windows_and_scripts_need_their_argument() {
        let a = from_args(&json!({"action": "switch_window", "app": "budget.ods"}));
        assert_eq!(a, Ok(Action::SwitchWindow { name: "budget.ods".into() }));
        assert!(from_args(&json!({"action": "switch_window"})).is_err());
        let a = from_args(&json!({"action": "run_code", "code": "wc -l notes.txt"}));
        assert_eq!(a, Ok(Action::RunCode { code: "wc -l notes.txt".into() }));
        assert!(from_args(&json!({"action": "run_code", "code": " "})).is_err());
    }

    #[test]
    fn coordinates_as_strings() {
        let a = from_args(&json!({"action": "double_click", "coordinate": "[120, 88]"}));
        assert_eq!(a, Ok(Action::Click { at: (120.0, 88.0), button: Button::Left, count: 2, modifiers: vec![] }));
    }
}
