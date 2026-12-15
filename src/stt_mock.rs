//! A stand-in for AssemblyAI's v3 streaming endpoint, for tests and for
//! trying the voice loop where the real service cannot be reached.

use futures_util::{SinkExt, StreamExt};
use std::sync::{Arc, Mutex};
use tokio::net::TcpListener;
use tokio_tungstenite::tungstenite::handshake::server::{Request, Response};
use tokio_tungstenite::tungstenite::Message;

/// What the server observed from the client.
#[derive(Default, Debug)]
pub struct Seen {
    pub path_and_query: String,
    pub authorization: String,
    pub frame_sizes: Vec<usize>,
    pub audio_bytes: usize,
    pub terminated: bool,
}

/// Serves one session: `Begin`, a partial turn once audio arrives, the final
/// turn after a second of audio, and `Termination` on `Terminate`.
pub async fn serve_one(listener: TcpListener, seen: Arc<Mutex<Seen>>, transcript: String) {
    let (tcp, _) = listener.accept().await.unwrap();
    let record = seen.clone();
    let callback = move |request: &Request, response: Response| {
        let mut s = record.lock().unwrap();
        s.path_and_query = request.uri().path_and_query().map(|p| p.to_string()).unwrap_or_default();
        s.authorization = request
            .headers()
            .get("Authorization")
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default()
            .to_string();
        Ok(response)
    };
    let mut socket = tokio_tungstenite::accept_hdr_async(tcp, callback).await.unwrap();
    socket.send(Message::Text(r#"{"type":"Begin","id":"session-1","expires_at":1893456000}"#.into())).await.unwrap();
    let (mut sent_partial, mut sent_final) = (false, false);
    while let Some(Ok(message)) = socket.next().await {
        match message {
            Message::Binary(bytes) => {
                let total = {
                    let mut s = seen.lock().unwrap();
                    s.frame_sizes.push(bytes.len());
                    s.audio_bytes += bytes.len();
                    s.audio_bytes
                };
                if !sent_partial {
                    sent_partial = true;
                    let first_words: Vec<&str> = transcript.split(' ').take(2).collect();
                    let partial = serde_json::json!({"type": "Turn", "turn_order": 0, "end_of_turn": false, "turn_is_formatted": false, "transcript": first_words.join(" ").to_lowercase()});
                    socket.send(Message::Text(partial.to_string().into())).await.unwrap();
                }
                // One second of 16 kHz 16-bit audio.
                if !sent_final && total >= 32_000 {
                    sent_final = true;
                    let done = serde_json::json!({"type": "Turn", "turn_order": 0, "end_of_turn": true, "turn_is_formatted": true, "end_of_turn_confidence": 0.93, "transcript": transcript.as_str()});
                    socket.send(Message::Text(done.to_string().into())).await.unwrap();
                }
            }
            Message::Text(text) if text.as_str().contains("Terminate") => {
                seen.lock().unwrap().terminated = true;
                socket
                    .send(Message::Text(r#"{"type":"Termination","audio_duration_seconds":2,"session_duration_seconds":2}"#.into()))
                    .await
                    .unwrap();
                let _ = socket.close(None).await;
                break;
            }
            _ => {}
        }
    }
}

