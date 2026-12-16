//! Evaluators: getters read the machine's final state, metrics compare it
//! with what the task expects. Names follow OSWorld where one exists.

use super::sandbox::Sandbox;
use super::Evaluator;
use crate::agent::Outcome;
use anyhow::{anyhow, bail, Result};
use serde_json::Value;

/// Reads one `result` or `expected` spec into a string.
fn get(sandbox: &Sandbox, spec: &Value, outcome: &Outcome) -> Result<String> {
    let kind = spec.get("type").and_then(Value::as_str).unwrap_or("rule");
    let field = |key: &str| spec.get(key).and_then(Value::as_str).ok_or_else(|| anyhow!("{kind} getter needs {key:?}"));
    Ok(match kind {
        "vm_command_line" => sandbox.probe(field("command")?),
        "vm_file" => std::fs::read_to_string(sandbox.path(field("path")?)).unwrap_or_default(),
        // What the agent answered when it terminated.
        "answer" => match outcome {
            Outcome::Done { answer: Some(a) } => a.clone(),
            _ => String::new(),
        },
        "rule" => String::new(),
        other => bail!("unknown getter type {other:?}"),
    })
}

fn squash(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

fn strings(value: Option<&Value>) -> Vec<String> {
    match value {
        Some(Value::Array(items)) => items.iter().filter_map(Value::as_str).map(str::to_string).collect(),
        Some(Value::String(s)) => vec![s.clone()],
        _ => Vec::new(),
    }
}

/// Applies one metric. `rules` is the expected spec's `rules` object.
pub fn metric(func: &str, result: &str, rules: &Value, expected: &str, outcome: &Outcome) -> Result<bool> {
    let rule_text = |key: &str| rules.get(key).and_then(Value::as_str).map(str::to_string);
    let want = rule_text("expected").unwrap_or_else(|| expected.to_string());
    Ok(match func {
        // The agent must have declined the task. With nobody to ask, asking
        // the user for help is declining it too.
        "infeasible" => matches!(outcome, Outcome::Infeasible | Outcome::NeedsUser { .. }),
        "exact_match" => result.trim() == want.trim(),
        // Case- and whitespace-insensitive equality, for typed text.
        "fuzzy_match" => squash(result) == squash(&want),
        "check_include_exclude" => {
            let text = squash(result);
            strings(rules.get("include")).iter().all(|s| text.contains(&squash(s)))
                && !strings(rules.get("exclude")).iter().any(|s| text.contains(&squash(s)))
        }
        "match_in_list" => strings(rules.get("expected")).iter().any(|s| squash(s) == squash(result)),
        // Numbers compare by value: "1,234.0" equals "1234".
        "number_match" => {
            let parse = |s: &str| {
                let cleaned: String = s.chars().filter(|c| c.is_ascii_digit() || *c == '.' || *c == '-').collect();
                cleaned.parse::<f64>().ok()
            };
            let tolerance = rules.get("tolerance").and_then(Value::as_f64).unwrap_or(1e-6);
            match (parse(result), parse(&want)) {
                (Some(a), Some(b)) => (a - b).abs() <= tolerance,
                _ => false,
            }
        }
        other => bail!("unknown metric {other:?}"),
    })
}

/// Scores a finished task: 1.0 or 0.0, with a line saying why.
pub fn evaluate(sandbox: &Sandbox, evaluator: &Evaluator, outcome: &Outcome) -> Result<(f64, String)> {
    let funcs = strings(Some(&evaluator.func));
    if funcs.is_empty() {
        bail!("evaluator has no func");
    }
    let infeasible_task = funcs.iter().any(|f| f == "infeasible");
    // As in OSWorld: giving up on a feasible task scores zero whatever the
    // machine looks like, and so does "finishing" an infeasible one.
    if !infeasible_task && matches!(outcome, Outcome::Infeasible | Outcome::NeedsUser { .. }) {
        return Ok((0.0, "agent gave up on a feasible task".into()));
    }
    sandbox.run_steps(&evaluator.postconfig)?;

    let pick = |value: &Value, i: usize| -> Value {
        match value {
            Value::Array(items) => items.get(i).cloned().unwrap_or(Value::Null),
            other => other.clone(),
        }
    };
    let any = evaluator.conj.as_deref() == Some("or");
    let mut details = Vec::new();
    let mut verdicts = Vec::new();
    for (i, func) in funcs.iter().enumerate() {
        let result_spec = pick(&evaluator.result, i);
        let expected_spec = pick(&evaluator.expected, i);
        let result = if result_spec.is_null() { String::new() } else { get(sandbox, &result_spec, outcome)? };
        let expected = if expected_spec.is_null() { String::new() } else { get(sandbox, &expected_spec, outcome)? };
        let rules = expected_spec.get("rules").cloned().unwrap_or(Value::Null);
        let passed = metric(func, &result, &rules, &expected, outcome)?;
        let shown: String = result.trim().chars().take(160).collect();
        details.push(format!("{func}: {} (got {shown:?})", if passed { "pass" } else { "FAIL" }));
        verdicts.push(passed);
    }
    let passed = if any { verdicts.iter().any(|v| *v) } else { verdicts.iter().all(|v| *v) };
    Ok((if passed { 1.0 } else { 0.0 }, details.join("; ")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const DONE: Outcome = Outcome::Done { answer: None };

    #[test]
    fn exact_and_fuzzy() {
        let rules = json!({"expected": "Hello World"});
        assert!(metric("exact_match", "Hello World\n", &rules, "", &DONE).unwrap());
        assert!(!metric("exact_match", "hello world", &rules, "", &DONE).unwrap());
        assert!(metric("fuzzy_match", "  hello   world ", &rules, "", &DONE).unwrap());
    }

    #[test]
    fn include_exclude() {
        let rules = json!({"include": ["alpha", "Beta"], "exclude": ["gamma"]});
        assert!(metric("check_include_exclude", "ALPHA and beta", &rules, "", &DONE).unwrap());
        assert!(!metric("check_include_exclude", "alpha beta gamma", &rules, "", &DONE).unwrap());
        assert!(!metric("check_include_exclude", "alpha only", &rules, "", &DONE).unwrap());
    }

    #[test]
    fn numbers_compare_by_value() {
        let rules = json!({"expected": "7006652"});
        assert!(metric("number_match", "7,006,652", &rules, "", &DONE).unwrap());
        assert!(metric("number_match", "7006652.0", &rules, "", &DONE).unwrap());
        assert!(!metric("number_match", "7006653", &rules, "", &DONE).unwrap());
        assert!(!metric("number_match", "", &rules, "", &DONE).unwrap());
    }

    #[test]
    fn infeasible_needs_the_agent_to_say_so() {
        assert!(metric("infeasible", "", &Value::Null, "", &Outcome::Infeasible).unwrap());
        assert!(!metric("infeasible", "", &Value::Null, "", &DONE).unwrap());
        assert!(!metric("infeasible", "", &Value::Null, "", &Outcome::MaxSteps).unwrap());
    }

    #[test]
    fn unknown_metric_is_an_error() {
        assert!(metric("vibes", "", &Value::Null, "", &DONE).is_err());
    }
}
