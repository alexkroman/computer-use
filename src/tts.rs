//! Speech out: AssemblyAI streaming text-to-speech over its HTTP API
//! (AssemblyAI-TTS-1.1), played through the system's audio player.

use crate::llm::snippet;
use crate::stt::assemblyai_api_key;
use anyhow::{bail, Context, Result};
use serde_json::{json, Value};
use std::time::Duration;

#[derive(Debug, Clone)]
pub struct TtsConfig {
    pub url: String,
    pub api_key: String,
    pub model: String,
    /// A voice's library slug or ID; the language's default voice when unset.
    pub voice: Option<String>,
}

impl TtsConfig {
    pub const DEFAULT_URL: &'static str = "https://tts.us.assemblyai.com/v1/speech";
    pub const DEFAULT_MODEL: &'static str = "assemblyai-tts-1-1";
    /// The API's limit on one request's text, in Unicode code points.
    const MAX_CHARS: usize = 5000;

    pub fn from_env() -> Self {
        Self {
            url: std::env::var("CUA_TTS_URL").unwrap_or_else(|_| Self::DEFAULT_URL.to_string()),
            api_key: assemblyai_api_key(),
            model: std::env::var("CUA_TTS_MODEL").unwrap_or_else(|_| Self::DEFAULT_MODEL.to_string()),
            voice: std::env::var("CUA_TTS_VOICE").ok().filter(|v| !v.trim().is_empty()),
        }
    }

    fn body(&self, text: &str) -> Value {
        let text: String = text.chars().take(Self::MAX_CHARS).collect();
        // A whole WAV file in one piece: a sentence is short, and a file is
        // what the system players take.
        let mut body = json!({"text": text, "model_id": self.model, "container": "wav", "stream": false});
        if let Some(voice) = &self.voice {
            body["voice_id"] = json!(voice);
        }
        body
    }
}

/// The speech service with one HTTP connection kept open across utterances.
pub struct Tts {
    pub config: TtsConfig,
    client: reqwest::Client,
}

impl Tts {
    pub fn new(config: TtsConfig) -> Result<Self> {
        Ok(Self { config, client: reqwest::Client::builder().timeout(Duration::from_secs(30)).build()? })
    }

    /// The text as a WAV file.
    pub async fn synthesize(&self, text: &str) -> Result<Vec<u8>> {
        if self.config.api_key.is_empty() {
            bail!("ASSEMBLYAI_API_KEY is not set");
        }
        let response = self
            .client
            .post(&self.config.url)
            .header("Authorization", &self.config.api_key)
            .json(&self.config.body(text))
            .send()
            .await
            .context("text-to-speech request failed")?;
        let status = response.status();
        let bytes = response.bytes().await.context("reading the speech audio")?;
        if !status.is_success() {
            bail!("text-to-speech answered {status}: {}", snippet(&String::from_utf8_lossy(&bytes)));
        }
        Ok(bytes.to_vec())
    }

    /// Says the text aloud and returns once it has been said. If the speech
    /// service cannot be reached, a Mac falls back to its own `say`.
    pub async fn say(&self, text: &str) {
        if text.trim().is_empty() {
            return;
        }
        let spoken = match self.synthesize(text).await {
            Ok(wav) => play(&wav).await,
            Err(e) => Err(e),
        };
        if let Err(e) = spoken {
            eprintln!("🔇 could not speak with {}: {e:#}", self.config.model);
            if cfg!(target_os = "macos") {
                let _ = tokio::process::Command::new("say").arg(text).status().await;
            }
        }
    }
}

/// Plays a WAV file with the system's player and waits for it to finish.
async fn play(wav: &[u8]) -> Result<()> {
    let player = if cfg!(target_os = "macos") { "afplay" } else { "aplay" };
    let path = std::env::temp_dir().join(format!("cua-speech-{}-{}.wav", std::process::id(), wav.len()));
    tokio::fs::write(&path, wav).await?;
    let status = tokio::process::Command::new(player).arg(&path).stderr(std::process::Stdio::null()).status().await;
    let _ = tokio::fs::remove_file(&path).await;
    if !status.with_context(|| format!("running {player}"))?.success() {
        bail!("{player} could not play the audio");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(voice: Option<&str>) -> TtsConfig {
        TtsConfig {
            url: TtsConfig::DEFAULT_URL.into(),
            api_key: "k".into(),
            model: TtsConfig::DEFAULT_MODEL.into(),
            voice: voice.map(String::from),
        }
    }

    #[test]
    fn asks_for_a_whole_wav_from_tts_1_1() {
        let body = config(None).body("Done.");
        assert_eq!(body, json!({"text": "Done.", "model_id": "assemblyai-tts-1-1", "container": "wav", "stream": false}));
        assert_eq!(config(Some("aai-montgomery")).body("Done.")["voice_id"], "aai-montgomery");
    }

    #[test]
    fn long_text_is_cut_to_the_request_limit() {
        let body = config(None).body(&"é".repeat(6000));
        assert_eq!(body["text"].as_str().unwrap().chars().count(), 5000);
    }

    #[tokio::test]
    async fn a_missing_key_is_an_error_before_any_request() {
        let mut config = config(None);
        config.api_key.clear();
        let tts = Tts::new(config).unwrap();
        assert!(tts.synthesize("hi").await.unwrap_err().to_string().contains("ASSEMBLYAI_API_KEY"));
    }
}
