//! Voice control: every finished spoken turn becomes a task for the agent.
//! While a task runs, the microphone stays open so "stop" can cancel it.

use crate::agent::{run_task, AgentConfig, Outcome};
use crate::computer::Computer;
use crate::llm::Llm;
use crate::stt::{self, SttConfig, SttEvent};
use anyhow::Result;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tokio::sync::mpsc;

pub struct VoiceOptions {
    /// When set, only turns that start with this word are commands.
    pub wake_word: Option<String>,
    /// Speak the outcome aloud (macOS `say`).
    pub speak: bool,
    /// Stop after this many commands (used by tests and file input).
    pub max_commands: Option<usize>,
}

fn normalize(text: &str) -> String {
    text.chars()
        .filter(|c| c.is_alphanumeric() || c.is_whitespace())
        .collect::<String>()
        .to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Whether a spoken turn means "stop what you are doing".
pub fn is_stop(text: &str) -> bool {
    matches!(
        normalize(text).as_str(),
        "stop" | "cancel" | "abort" | "halt" | "stop it" | "stop that" | "cancel that" | "never mind" | "nevermind" | "stop stop"
    )
}

/// The command in a spoken turn: the whole turn, or what follows the wake
/// word when one is required. `None` when the turn is not a command.
pub fn command_from(text: &str, wake_word: Option<&str>) -> Option<String> {
    let trimmed = text.trim();
    let Some(wake) = wake_word.map(normalize).filter(|w| !w.is_empty()) else {
        return (!normalize(trimmed).is_empty()).then(|| trimmed.to_string());
    };
    // Walk the original text word by word so the command keeps its
    // punctuation and capitalization.
    let wake_words = wake.split(' ').count();
    let mut words = trimmed.split_whitespace();
    let spoken: Vec<&str> = words.by_ref().take(wake_words).collect();
    if normalize(&spoken.join(" ")) != wake {
        return None;
    }
    let rest = words.collect::<Vec<_>>().join(" ");
    let rest = rest.trim_start_matches(|c: char| !c.is_alphanumeric()).to_string();
    (!normalize(&rest).is_empty()).then_some(rest)
}

fn speak(enabled: bool, text: &str) {
    if enabled && cfg!(target_os = "macos") {
        let _ = std::process::Command::new("say").arg(text).spawn();
    }
}

/// Listens on `audio` and runs each spoken command on `computer` until the
/// audio ends.
pub async fn run(
    llm: &Llm,
    computer: &mut dyn Computer,
    stt_config: SttConfig,
    audio: mpsc::Receiver<Vec<i16>>,
    agent_config: &AgentConfig,
    options: VoiceOptions,
) -> Result<Vec<(String, Outcome)>> {
    let (event_tx, mut event_rx) = mpsc::channel::<SttEvent>(64);
    let (command_tx, mut command_rx) = mpsc::channel::<String>(8);
    let busy = Arc::new(AtomicBool::new(false));
    let cancel = Arc::new(AtomicBool::new(false));

    let stt_task = tokio::spawn(stt::stream(stt_config, audio, event_tx));

    // Routes transcripts: a command when idle, "stop" when busy.
    let router = {
        let (busy, cancel) = (busy.clone(), cancel.clone());
        let wake_word = options.wake_word.clone();
        tokio::spawn(async move {
            while let Some(event) = event_rx.recv().await {
                match event {
                    SttEvent::Begin => eprintln!("🎙  Listening. Say a task{}; say \"stop\" to cancel one.",
                        wake_word.as_deref().map(|w| format!(" starting with \"{w}\"")).unwrap_or_default()),
                    SttEvent::Partial(text) => {
                        if !busy.load(Ordering::Relaxed) {
                            eprint!("\r\x1b[2K… {text}");
                        }
                    }
                    SttEvent::Final(text) => {
                        if busy.load(Ordering::Relaxed) {
                            if is_stop(&text) {
                                eprintln!("⏹  Heard \"{text}\": stopping.");
                                cancel.store(true, Ordering::Relaxed);
                            }
                            continue;
                        }
                        eprint!("\r\x1b[2K");
                        match command_from(&text, wake_word.as_deref()) {
                            Some(command) if !is_stop(&command) => {
                                // Mark busy here, not in the runner, so the
                                // next turn cannot slip in as a second task.
                                busy.store(true, Ordering::Relaxed);
                                if command_tx.send(command).await.is_err() {
                                    break;
                                }
                            }
                            _ => eprintln!("   (ignored: \"{text}\")"),
                        }
                    }
                    SttEvent::Closed(reason) => {
                        if let Some(reason) = reason {
                            eprintln!("Speech session ended: {reason}");
                        }
                        break;
                    }
                }
            }
        })
    };

    let mut done = Vec::new();
    while let Some(command) = command_rx.recv().await {
        eprintln!("🗣  \"{command}\"");
        cancel.store(false, Ordering::Relaxed);
        let result = run_task(llm, computer, &command, agent_config, &cancel).await;
        let summary = match &result.outcome {
            Outcome::Done { answer: Some(answer) } => format!("Done. {answer}"),
            Outcome::Done { answer: None } => "Done.".to_string(),
            Outcome::Infeasible => "I could not do that.".to_string(),
            Outcome::MaxSteps => "I ran out of steps.".to_string(),
            Outcome::Cancelled => "Stopped.".to_string(),
            Outcome::Error(e) => format!("Something went wrong: {e}"),
        };
        eprintln!("✔  {summary} ({} steps, {:.0}s)", result.steps, result.seconds);
        speak(options.speak, &summary);
        done.push((command, result.outcome));
        busy.store(false, Ordering::Relaxed);
        if options.max_commands.is_some_and(|max| done.len() >= max) {
            break;
        }
    }
    router.abort();
    stt_task.abort();
    Ok(done)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stop_words() {
        assert!(is_stop("Stop."));
        assert!(is_stop("  never mind! "));
        assert!(!is_stop("Stop the music in Spotify"));
    }

    #[test]
    fn without_a_wake_word_every_turn_is_a_command() {
        assert_eq!(command_from(" Open Safari. ", None), Some("Open Safari.".into()));
        assert_eq!(command_from("...", None), None);
    }

    #[test]
    fn wake_word_gates_and_is_removed() {
        let wake = Some("computer");
        assert_eq!(command_from("Computer, open Safari.", wake), Some("open Safari.".into()));
        assert_eq!(command_from("computer open Notes", wake), Some("open Notes".into()));
        assert_eq!(command_from("Open Safari.", wake), None);
        assert_eq!(command_from("Computer.", wake), None);
        assert_eq!(command_from("Hey computer, open Mail", Some("hey computer")), Some("open Mail".into()));
    }
}
