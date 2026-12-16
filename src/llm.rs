//! OpenRouter chat-completions client.

use anyhow::{anyhow, bail, Result};
use serde_json::{json, Value};
use std::time::Duration;

#[derive(Debug, Clone)]
pub struct LlmConfig {
    pub base_url: String,
    pub api_key: String,
    pub model: String,
    /// Provider slugs to try in order. Empty lets OpenRouter choose.
    pub providers: Vec<String>,
    /// Provider slugs never to use.
    pub ignore_providers: Vec<String>,
    /// "none", "low", "medium", "high".
    pub reasoning: String,
    pub max_tokens: u32,
    pub temperature: f32,
}

impl LlmConfig {
    pub const DEFAULT_MODEL: &'static str = "qwen/qwen3.8-27b";
    /// The one host used. On 16 real-window clicks at 2880 px it scored 15
    /// at 1.7 s a call; Wafer and Nebius scored the same at 2.6 s and Modal
    /// at 4.9 s, while Reka scored 11 and PrimeIntellect 3. Over nine tasks
    /// it answered in 2.4 s a step against Modal's 4.2 s. Other hosts are
    /// never fallen back to; list more in `CUA_PROVIDERS` to allow them.
    pub const DEFAULT_PROVIDERS: &'static str = "coreweave";
    /// Cerebras returns wrong coordinates for this model on every prompt
    /// style tried (0/7 on the probe), so it is never used.
    pub const DEFAULT_IGNORE: &'static str = "cerebras";

    pub fn from_env() -> Self {
        let list = |name: &str, default: &str| -> Vec<String> {
            std::env::var(name)
                .unwrap_or_else(|_| default.to_string())
                .split(',')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect()
        };
        Self {
            base_url: std::env::var("OPENROUTER_BASE_URL").unwrap_or_else(|_| "https://openrouter.ai/api/v1".to_string()),
            // A sandbox proxy may inject the real key; any placeholder works there.
            api_key: std::env::var("OPENROUTER_API_KEY").unwrap_or_else(|_| "proxy-injected".to_string()),
            model: std::env::var("CUA_MODEL").unwrap_or_else(|_| Self::DEFAULT_MODEL.to_string()),
            providers: list("CUA_PROVIDERS", Self::DEFAULT_PROVIDERS),
            ignore_providers: list("CUA_IGNORE_PROVIDERS", Self::DEFAULT_IGNORE),
            reasoning: std::env::var("CUA_REASONING").unwrap_or_else(|_| "none".to_string()),
            max_tokens: 2048,
            temperature: 0.0,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Completion {
    pub content: String,
    pub reasoning: String,
    /// Tool calls the provider parsed out of the reply: (name, arguments).
    pub tool_calls: Vec<(String, Value)>,
    pub provider: String,
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
}

pub struct Llm {
    pub config: LlmConfig,
    client: reqwest::Client,
}

impl Llm {
    pub fn new(config: LlmConfig) -> Result<Self> {
        let client = reqwest::Client::builder().timeout(Duration::from_secs(180)).build()?;
        Ok(Self { config, client })
    }

    fn body(&self, messages: &[Value], temperature: f32) -> Value {
        let c = &self.config;
        let mut body = json!({
            "model": c.model,
            "messages": messages,
            "max_tokens": c.max_tokens,
            "temperature": temperature,
            "reasoning": {"effort": c.reasoning},
        });
        let mut provider = serde_json::Map::new();
        if !c.providers.is_empty() {
            provider.insert("order".into(), json!(c.providers));
            // Other hosts of the same model click in the wrong place, so a
            // busy list means a retry here, not a quiet reroute to one.
            provider.insert("allow_fallbacks".into(), json!(false));
        }
        if !c.ignore_providers.is_empty() {
            provider.insert("ignore".into(), json!(c.ignore_providers));
        }
        if !provider.is_empty() {
            body["provider"] = Value::Object(provider);
        }
        body
    }

    /// One chat completion, retried on transport errors, 429 and 5xx for
    /// about half a minute: with one host and no fallback, a brief outage or
    /// rate limit there would otherwise end the task.
    pub async fn complete(&self, messages: &[Value]) -> Result<Completion> {
        self.complete_at(messages, self.config.temperature).await
    }

    /// The same, at a temperature other than the configured one.
    pub async fn complete_at(&self, messages: &[Value], temperature: f32) -> Result<Completion> {
        let body = self.body(messages, temperature);
        let url = format!("{}/chat/completions", self.config.base_url.trim_end_matches('/'));
        let mut last = anyhow!("no attempt made");
        for attempt in 0..8u32 {
            if attempt > 0 {
                tokio::time::sleep(Duration::from_millis((700 * 2u64.pow(attempt - 1)).min(6000))).await;
            }
            let sent = self.client.post(&url).bearer_auth(&self.config.api_key).json(&body).send().await;
            let response = match sent {
                Ok(r) => r,
                Err(e) => {
                    last = anyhow!("request failed: {e}");
                    continue;
                }
            };
            let status = response.status();
            let text = response.text().await.unwrap_or_default();
            if status.as_u16() == 401 || status.as_u16() == 403 {
                bail!("OpenRouter refused the key ({status}): set OPENROUTER_API_KEY. {}", snippet(&text));
            }
            if !status.is_success() {
                last = anyhow!("OpenRouter {status}: {}", snippet(&text));
                // 404 is how OpenRouter says none of the listed hosts is
                // available right now.
                let transient = match status.as_u16() {
                    404 => !self.config.providers.is_empty(),
                    408 | 429 => true,
                    _ => false,
                };
                if status.is_client_error() && !transient {
                    return Err(last);
                }
                continue;
            }
            let value: Value = match serde_json::from_str(&text) {
                Ok(v) => v,
                Err(e) => {
                    last = anyhow!("unreadable reply ({e}): {}", snippet(&text));
                    continue;
                }
            };
            match parse_completion(&value) {
                Ok(c) if c.content.trim().is_empty() && c.tool_calls.is_empty() => {
                    last = anyhow!("empty reply from {}", c.provider);
                }
                Ok(c) => {
                    // CUA_DEBUG_REPLY=1 prints each raw reply, for prompt work.
                    if std::env::var("CUA_DEBUG_REPLY").is_ok_and(|v| v == "1") {
                        let finish = value.pointer("/choices/0/finish_reason").cloned().unwrap_or_default();
                        eprintln!("--- reply from {} (finish {finish}) ---\n{}\n---", c.provider, c.content);
                    }
                    return Ok(c);
                }
                Err(e) => last = e,
            }
        }
        Err(last)
    }
}

pub(crate) fn snippet(text: &str) -> String {
    text.chars().take(300).collect()
}

pub fn parse_completion(value: &Value) -> Result<Completion> {
    if let Some(err) = value.get("error") {
        bail!("OpenRouter error: {}", snippet(&err.to_string()));
    }
    let message = value.pointer("/choices/0/message").ok_or_else(|| anyhow!("reply has no choices"))?;
    let mut tool_calls = Vec::new();
    if let Some(calls) = message.get("tool_calls").and_then(Value::as_array) {
        for call in calls {
            let name = call.pointer("/function/name").and_then(Value::as_str).unwrap_or_default().to_string();
            let args = match call.pointer("/function/arguments") {
                Some(Value::String(s)) => serde_json::from_str(s).unwrap_or(Value::Null),
                Some(v) => v.clone(),
                None => Value::Null,
            };
            tool_calls.push((name, args));
        }
    }
    let text = |key: &str| message.get(key).and_then(Value::as_str).unwrap_or_default().to_string();
    Ok(Completion {
        content: text("content"),
        reasoning: text("reasoning"),
        tool_calls,
        provider: value.get("provider").and_then(Value::as_str).unwrap_or_default().to_string(),
        prompt_tokens: value.pointer("/usage/prompt_tokens").and_then(Value::as_u64).unwrap_or(0),
        completion_tokens: value.pointer("/usage/completion_tokens").and_then(Value::as_u64).unwrap_or(0),
    })
}
