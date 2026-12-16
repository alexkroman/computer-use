//! An OSWorld-style benchmark that runs on Linux in seconds per task.
//!
//! It keeps OSWorld's shape: a task is a JSON file with an `instruction`,
//! a `config` list that prepares the machine, and an `evaluator` that
//! inspects the machine's final state (never the agent's own claims, except
//! for infeasible tasks and question-answering ones). Where OSWorld restores
//! a VM snapshot, this starts a fresh Xvfb display and an empty home
//! directory per task, which is what makes it fast and parallel.

pub mod eval;
pub mod sandbox;

use crate::agent::{run_task, AgentConfig, NoOne, Outcome};
use crate::computer::linux::X11Computer;
use crate::llm::Llm;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

#[derive(Debug, Clone, Deserialize)]
pub struct Step {
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub parameters: Value,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Evaluator {
    #[serde(default)]
    pub postconfig: Vec<Step>,
    /// One metric name or a list of them.
    pub func: Value,
    /// "and" (default) or "or", when `func` is a list.
    #[serde(default)]
    pub conj: Option<String>,
    #[serde(default)]
    pub result: Value,
    #[serde(default)]
    pub expected: Value,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Task {
    pub id: String,
    pub instruction: String,
    #[serde(default)]
    pub related_apps: Vec<String>,
    #[serde(default)]
    pub config: Vec<Step>,
    pub evaluator: Evaluator,
    /// A step limit of the task's own, for one that needs more turns than the run allows (a game).
    #[serde(default)]
    pub max_steps: Option<usize>,
    /// Filled in from the file's directory name.
    #[serde(skip)]
    pub domain: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaskResult {
    pub id: String,
    pub domain: String,
    pub score: f64,
    pub outcome: String,
    pub steps: usize,
    pub seconds: f64,
    pub detail: String,
}

pub fn load_task(path: &Path) -> Result<Task> {
    let text = std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    let mut task: Task = serde_json::from_str(&text).with_context(|| format!("parsing {}", path.display()))?;
    task.domain = path.parent().and_then(Path::file_name).map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "misc".into());
    Ok(task)
}

/// Every task file under `dir` (one level of domain directories), sorted.
pub fn find_tasks(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut found = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for entry in std::fs::read_dir(&d).with_context(|| format!("listing {}", d.display()))? {
            let path = entry?.path();
            let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            if path.is_dir() {
                if name != "fixtures" {
                    stack.push(path);
                }
            } else if name.ends_with(".json") {
                found.push(path);
            }
        }
    }
    found.sort();
    Ok(found)
}

pub struct OneOptions {
    pub slot: u32,
    pub out_dir: PathBuf,
    pub fixtures: PathBuf,
    pub max_steps: usize,
    pub screen: (u32, u32),
    pub verbose: bool,
}

/// Runs one task in its own display and home directory and scores it.
pub async fn run_one(llm: &Llm, task: &Task, options: &OneOptions) -> TaskResult {
    let mut result = TaskResult {
        id: task.id.clone(),
        domain: task.domain.clone(),
        score: 0.0,
        outcome: String::new(),
        steps: 0,
        seconds: 0.0,
        detail: String::new(),
    };
    let sandbox = match sandbox::Sandbox::start(&options.out_dir, options.slot, options.screen, &options.fixtures) {
        Ok(s) => s,
        Err(e) => {
            result.outcome = "SetupError".into();
            result.detail = format!("{e:#}");
            return result;
        }
    };
    if let Err(e) = sandbox.run_steps(&task.config) {
        result.outcome = "SetupError".into();
        result.detail = format!("config failed: {e:#}");
        return result;
    }
    let mut computer = match X11Computer::new(sandbox.display.clone()) {
        Ok(computer) => computer,
        Err(e) => {
            result.detail = format!("display failed: {e:#}");
            return result;
        }
    };
    computer.env = sandbox.env();
    computer.prefix = sandbox.prefix.clone();
    let config = AgentConfig {
        max_steps: task.max_steps.unwrap_or(options.max_steps),
        run_dir: Some(options.out_dir.clone()),
        verbose: options.verbose,
        home: Some(sandbox.home.display().to_string()),
        ..AgentConfig::default()
    };
    let cancel = AtomicBool::new(false);
    let run = run_task(llm, &mut computer, &task.instruction, &config, &cancel, &mut NoOne).await;
    result.steps = run.steps;
    result.seconds = run.seconds;
    result.outcome = match &run.outcome {
        Outcome::Done { .. } => "Done".into(),
        Outcome::Infeasible => "Infeasible".into(),
        Outcome::NeedsUser { question } => format!("NeedsUser: {question}"),
        Outcome::MaxSteps => "MaxSteps".into(),
        Outcome::Cancelled => "Cancelled".into(),
        Outcome::Error(e) => format!("Error: {e}"),
    };
    // Let the last action land (a save dialog closing, a file write).
    std::thread::sleep(std::time::Duration::from_millis(800));
    match eval::evaluate(&sandbox, &task.evaluator, &run.outcome) {
        Ok((score, detail)) => {
            result.score = score;
            result.detail = detail;
        }
        Err(e) => result.detail = format!("evaluator error: {e:#}"),
    }
    let _ = std::fs::write(options.out_dir.join("result.json"), serde_json::to_string_pretty(&result).unwrap_or_default());
    result
}

/// Per-domain and overall success rates, as a Markdown table.
pub fn report(results: &[TaskResult]) -> String {
    let mut domains: Vec<&str> = results.iter().map(|r| r.domain.as_str()).collect();
    domains.sort();
    domains.dedup();
    let mut out = String::from("| Domain | Passed | Tasks | Success |\n| --- | ---: | ---: | ---: |\n");
    let line = |name: &str, rows: &[&TaskResult]| {
        let passed: f64 = rows.iter().map(|r| r.score).sum();
        let rate = if rows.is_empty() { 0.0 } else { 100.0 * passed / rows.len() as f64 };
        format!("| {name} | {passed:.0} | {} | {rate:.1}% |\n", rows.len())
    };
    for domain in domains {
        let rows: Vec<&TaskResult> = results.iter().filter(|r| r.domain == domain).collect();
        out.push_str(&line(domain, &rows));
    }
    let all: Vec<&TaskResult> = results.iter().collect();
    out.push_str(&line("**All**", &all));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn report_counts_by_domain() {
        let row = |id: &str, domain: &str, score: f64| TaskResult {
            id: id.into(),
            domain: domain.into(),
            score,
            outcome: "Done".into(),
            steps: 3,
            seconds: 1.0,
            detail: String::new(),
        };
        let text = report(&[row("a", "os", 1.0), row("b", "os", 0.0), row("c", "chrome", 1.0)]);
        assert!(text.contains("| os | 1 | 2 | 50.0% |"), "{text}");
        assert!(text.contains("| chrome | 1 | 1 | 100.0% |"), "{text}");
        assert!(text.contains("| **All** | 2 | 3 | 66.7% |"), "{text}");
    }

    #[test]
    fn task_files_parse() {
        let text = r#"{"id":"t","instruction":"do it","config":[{"type":"execute","parameters":{"command":"true"}}],
            "evaluator":{"func":"exact_match","result":{"type":"vm_command_line","command":"echo hi"},
            "expected":{"type":"rule","rules":{"expected":"hi"}}}}"#;
        let task: Task = serde_json::from_str(text).unwrap();
        assert_eq!(task.config[0].kind, "execute");
        assert_eq!(task.evaluator.func, "exact_match");
    }
}
