//! AssemblyAI realtime speech-to-text over the v3 streaming WebSocket.
//!
//! Protocol (docs: /streaming/message-sequence): binary frames of 16-bit
//! little-endian mono PCM go up; JSON `Begin`, `Turn` and `Termination`
//! messages come down. Each `Turn` replaces the previous one for the same
//! `turn_order`; the one with `end_of_turn: true` is final.

use anyhow::{anyhow, Context, Result};
use futures_util::{SinkExt, StreamExt};
use serde_json::Value;
use std::time::Duration;
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::Message;

/// The AssemblyAI key, under either name it is commonly exported as.
pub fn assemblyai_api_key() -> String {
    std::env::var("ASSEMBLYAI_API_KEY").or_else(|_| std::env::var("ASSEMBLY_API_KEY")).unwrap_or_default()
}

#[derive(Debug, Clone)]
pub struct SttConfig {
    pub url: String,
    pub api_key: String,
    pub model: String,
    pub sample_rate: u32,
}

impl SttConfig {
    pub const DEFAULT_URL: &'static str = "wss://streaming.assemblyai.com/v3/ws";
    /// AssemblyAI-STT-3.7-Realtime-Agent: the 3.7 realtime model tuned for
    /// turn-taking, which is what a spoken command is.
    pub const DEFAULT_MODEL: &'static str = "assemblyai-stt-3-7-realtime-agent";

    pub fn from_env() -> Self {
        Self {
            url: std::env::var("CUA_STT_URL").unwrap_or_else(|_| Self::DEFAULT_URL.to_string()),
            api_key: assemblyai_api_key(),
            model: std::env::var("CUA_STT_MODEL").unwrap_or_else(|_| Self::DEFAULT_MODEL.to_string()),
            sample_rate: 16_000,
        }
    }

    pub fn endpoint(&self) -> String {
        let join = if self.url.contains('?') { '&' } else { '?' };
        format!("{}{join}sample_rate={}&encoding=pcm_s16le&speech_model={}", self.url, self.sample_rate, self.model)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum SttEvent {
    /// The session is open and audio is being accepted.
    Begin,
    /// The turn so far; replaces the previous partial.
    Partial(String),
    /// A finished turn.
    Final(String),
    /// The session ended; the text says why when it was not asked for.
    Closed(Option<String>),
}

/// Reads one server message into an event. `last_final` is the order of the
/// last turn already reported, so a turn is never reported twice.
pub fn event_from_message(text: &str, last_final: &mut Option<i64>) -> Option<SttEvent> {
    let value: Value = serde_json::from_str(text).ok()?;
    match value.get("type").and_then(Value::as_str)? {
        "Begin" => Some(SttEvent::Begin),
        "Turn" => {
            let transcript = value.get("transcript").and_then(Value::as_str).unwrap_or_default().trim().to_string();
            let order = value.get("turn_order").and_then(Value::as_i64).unwrap_or(0);
            if *last_final == Some(order) {
                return None;
            }
            if value.get("end_of_turn").and_then(Value::as_bool).unwrap_or(false) {
                *last_final = Some(order);
                if transcript.is_empty() {
                    return None;
                }
                Some(SttEvent::Final(transcript))
            } else if transcript.is_empty() {
                None
            } else {
                Some(SttEvent::Partial(transcript))
            }
        }
        "Termination" => Some(SttEvent::Closed(None)),
        "Error" => {
            let reason = value.get("error").and_then(Value::as_str).unwrap_or(text).to_string();
            Some(SttEvent::Closed(Some(reason)))
        }
        _ => None,
    }
}

/// Samples per frame sent: 100 ms. The API accepts 50 ms to 1 s.
fn frame_samples(sample_rate: u32) -> usize {
    (sample_rate / 10) as usize
}

/// Streams `audio` (mono PCM at `config.sample_rate`, any chunk size) and
/// reports transcripts on `events` until the audio channel closes or the
/// server ends the session.
pub async fn stream(config: SttConfig, mut audio: mpsc::Receiver<Vec<i16>>, events: mpsc::Sender<SttEvent>) -> Result<()> {
    let mut request = config.endpoint().into_client_request().context("building the streaming request")?;
    if !config.api_key.is_empty() {
        // No "Bearer" prefix: the streaming API takes the bare key.
        request.headers_mut().insert("Authorization", config.api_key.parse().context("API key is not a valid header value")?);
    }
    let (socket, _) = tokio_tungstenite::connect_async(request).await.map_err(|e| {
        anyhow!("could not open the AssemblyAI streaming connection to {}: {e}. Check ASSEMBLYAI_API_KEY and that WebSockets are allowed on this network.", config.url)
    })?;
    let (mut sink, mut source) = socket.split();
    let frame = frame_samples(config.sample_rate);
    let mut pending: Vec<i16> = Vec::with_capacity(frame * 2);
    let mut last_final = None;
    let mut audio_open = true;
    let mut terminate_deadline: Option<tokio::time::Instant> = None;

    loop {
        let deadline = terminate_deadline.unwrap_or_else(|| tokio::time::Instant::now() + Duration::from_secs(3600));
        tokio::select! {
            chunk = audio.recv(), if audio_open => match chunk {
                Some(samples) => {
                    pending.extend_from_slice(&samples);
                    while pending.len() >= frame {
                        let bytes: Vec<u8> = pending.drain(..frame).flat_map(|s| s.to_le_bytes()).collect();
                        sink.send(Message::Binary(bytes.into())).await.context("sending audio")?;
                    }
                }
                None => {
                    audio_open = false;
                    if pending.len() >= frame / 2 {
                        let bytes: Vec<u8> = pending.drain(..).flat_map(|s| s.to_le_bytes()).collect();
                        sink.send(Message::Binary(bytes.into())).await.context("sending audio")?;
                    }
                    sink.send(Message::Text(r#"{"type":"Terminate"}"#.into())).await.context("ending the session")?;
                    terminate_deadline = Some(tokio::time::Instant::now() + Duration::from_secs(8));
                }
            },
            message = source.next() => match message {
                Some(Ok(Message::Text(text))) => {
                    if let Some(event) = event_from_message(text.as_str(), &mut last_final) {
                        let closed = matches!(event, SttEvent::Closed(_));
                        if events.send(event).await.is_err() || closed {
                            return Ok(());
                        }
                    }
                }
                Some(Ok(Message::Close(frame))) => {
                    let reason = frame.map(|f| format!("{} {}", f.code, f.reason)).filter(|_| audio_open);
                    let _ = events.send(SttEvent::Closed(reason)).await;
                    return Ok(());
                }
                Some(Ok(_)) => {}
                Some(Err(e)) => {
                    let _ = events.send(SttEvent::Closed(Some(e.to_string()))).await;
                    return Err(anyhow!("streaming connection failed: {e}"));
                }
                None => {
                    let _ = events.send(SttEvent::Closed(None)).await;
                    return Ok(());
                }
            },
            _ = tokio::time::sleep_until(deadline), if terminate_deadline.is_some() => {
                let _ = events.send(SttEvent::Closed(Some("no Termination message from the server".into()))).await;
                return Ok(());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turns_become_partials_then_one_final() {
        let mut last = None;
        let partial = r#"{"type":"Turn","turn_order":0,"end_of_turn":false,"transcript":"open the"}"#;
        assert_eq!(event_from_message(partial, &mut last), Some(SttEvent::Partial("open the".into())));
        let done = r#"{"type":"Turn","turn_order":0,"end_of_turn":true,"turn_is_formatted":true,"transcript":"Open the calculator."}"#;
        assert_eq!(event_from_message(done, &mut last), Some(SttEvent::Final("Open the calculator.".into())));
        // A repeat of the finished turn is not reported again.
        assert_eq!(event_from_message(done, &mut last), None);
        let next = r#"{"type":"Turn","turn_order":1,"end_of_turn":true,"transcript":"Stop."}"#;
        assert_eq!(event_from_message(next, &mut last), Some(SttEvent::Final("Stop.".into())));
    }

    #[test]
    fn session_messages() {
        let mut last = None;
        assert_eq!(event_from_message(r#"{"type":"Begin","id":"x","expires_at":1}"#, &mut last), Some(SttEvent::Begin));
        assert_eq!(event_from_message(r#"{"type":"Termination","audio_duration_seconds":3}"#, &mut last), Some(SttEvent::Closed(None)));
        assert_eq!(event_from_message("not json", &mut last), None);
        assert_eq!(event_from_message(r#"{"type":"Turn","turn_order":4,"end_of_turn":true,"transcript":""}"#, &mut last), None);
    }

    #[test]
    fn endpoint_carries_the_model_and_format() {
        let config = SttConfig {
            url: SttConfig::DEFAULT_URL.into(),
            api_key: "k".into(),
            model: SttConfig::DEFAULT_MODEL.into(),
            sample_rate: 16_000,
        };
        assert_eq!(
            config.endpoint(),
            "wss://streaming.assemblyai.com/v3/ws?sample_rate=16000&encoding=pcm_s16le&speech_model=assemblyai-stt-3-7-realtime-agent"
        );
    }
}
