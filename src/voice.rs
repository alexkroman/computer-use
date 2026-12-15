//! Voice control: every finished spoken turn becomes a task for the agent.
//! While a task runs, the microphone stays open so "stop" can cancel it.

use crate::agent::{run_task, AgentConfig, Answer, AskUser, Outcome};
use crate::computer::Computer;
use crate::llm::Llm;
use crate::stt::{self, SttConfig, SttEvent};
use crate::tts::Tts;
use anyhow::Result;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::{mpsc, oneshot};

pub struct VoiceOptions {
    /// When set, only turns that start with this word are commands.
    pub wake_word: Option<String>,
    /// Speak the outcome aloud (AssemblyAI text-to-speech).
    pub speak: bool,
    /// The voice that asks questions and, with `speak`, says outcomes.
    pub tts: Arc<Tts>,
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

/// Whether a transcript is the agent's own spoken question picked up by the
/// microphone, rather than the user's answer. Answers often repeat a choice
/// the question offered ("Sarah Chen"), so a fragment only counts as echo
/// when it is a good part of the question.
pub fn is_echo(question: &str, heard: &str) -> bool {
    let (question, heard) = (normalize(question), normalize(heard));
    let words = |s: &str| s.split(' ').filter(|w| !w.is_empty()).count();
    if heard.is_empty() {
        return false;
    }
    heard.contains(&question) || (question.contains(&heard) && words(&heard) >= 3.max(words(&question) / 2))
}

/// A question waiting for its spoken answer.
/// The flag marks a secret answer, which is kept off the screen.
type Pending = Arc<Mutex<Option<(String, bool, oneshot::Sender<String>)>>>;

/// Asks aloud and takes the next spoken turn as the answer.
struct VoiceAsker {
    pending: Pending,
    tts: Arc<Tts>,
}

impl AskUser for VoiceAsker {
    fn ask(&mut self, question: &str, secret: bool) -> Answer {
        let (pending, tts, question) = (self.pending.clone(), self.tts.clone(), question.to_string());
        Box::pin(async move {
            // Always aloud, whatever --speak says: the user may not be looking
            // at the terminal. Only listen once the question has been said, or
            // the microphone hears it and answers for them.
            tts.say(&question).await;
            eprintln!("🎙  Waiting for your answer (say \"stop\" to cancel).");
            let (tx, rx) = oneshot::channel();
            *pending.lock().expect("pending lock") = Some((question, secret, tx));
            let answer = tokio::time::timeout(Duration::from_secs(90), rx).await.ok().and_then(Result::ok);
            pending.lock().expect("pending lock").take();
            answer
        })
    }
}

/// Says the outcome without holding up the next command.
fn speak(options: &VoiceOptions, text: &str) {
    if options.speak {
        let (tts, text) = (options.tts.clone(), text.to_string());
        tokio::spawn(async move { tts.say(&text).await });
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
    let pending: Pending = Arc::new(Mutex::new(None));

    let stt_task = tokio::spawn(stt::stream(stt_config, audio, event_tx));

    // Routes transcripts: a command when idle, "stop" when busy.
    let router = {
        let (busy, cancel, pending) = (busy.clone(), cancel.clone(), pending.clone());
        let wake_word = options.wake_word.clone();
        tokio::spawn(async move {
            while let Some(event) = event_rx.recv().await {
                match event {
                    SttEvent::Begin => eprintln!(
                        "🎙  Listening. Say a task{}; say \"stop\" to cancel one.",
                        wake_word.as_deref().map(|w| format!(" starting with \"{w}\"")).unwrap_or_default()
                    ),
                    SttEvent::Partial(text) => {
                        // While a question waits, show what is heard unless the
                        // answer is a secret.
                        let answering = matches!(&*pending.lock().expect("pending lock"), Some((_, false, _)));
                        if !busy.load(Ordering::Relaxed) || answering {
                            eprint!("\r\x1b[2K… {text}");
                        }
                    }
                    SttEvent::Final(text) => {
                        if busy.load(Ordering::Relaxed) {
                            let mut waiting = pending.lock().expect("pending lock");
                            if is_stop(&text) {
                                eprintln!("\r\x1b[2K⏹  Heard \"{text}\": stopping.");
                                cancel.store(true, Ordering::Relaxed);
                                // Dropping the sender wakes a pending question.
                                waiting.take();
                            } else if let Some((question, secret, tx)) = waiting.take() {
                                if is_echo(&question, &text) {
                                    *waiting = Some((question, secret, tx));
                                } else {
                                    eprint!("\r\x1b[2K");
                                    let _ = tx.send(text);
                                }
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
        let mut asker = VoiceAsker { pending: pending.clone(), tts: options.tts.clone() };
        let result = run_task(llm, computer, &command, agent_config, &cancel, &mut asker).await;
        let summary = match &result.outcome {
            Outcome::Done { answer: Some(answer) } => format!("Done. {answer}"),
            Outcome::Done { answer: None } => "Done.".to_string(),
            Outcome::Infeasible => "I could not do that.".to_string(),
            Outcome::NeedsUser { question } => format!("I stopped: I needed an answer to \"{question}\"."),
            Outcome::MaxSteps => "I ran out of steps.".to_string(),
            Outcome::Cancelled => "Stopped.".to_string(),
            Outcome::Error(e) => format!("Something went wrong: {e}"),
        };
        eprintln!("✔  {summary} ({} steps, {:.0}s)", result.steps, result.seconds);
        speak(&options, &summary);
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
    fn the_agents_own_question_is_not_an_answer() {
        let q = "Which Sarah should I message, Sarah Chen or Sarah Patel?";
        assert!(is_echo(q, "which Sarah should I message"));
        assert!(is_echo(q, "Which Sarah should I message, Sarah Chen or Sarah Patel?"));
        assert!(!is_echo(q, "Sarah Chen."));
        assert!(!is_echo(q, ""));
    }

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
