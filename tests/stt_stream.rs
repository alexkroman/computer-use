//! The streaming client against a local server that speaks AssemblyAI's v3
//! protocol. (The cloud sandbox this is developed in cannot open outbound
//! WebSockets, so the real service is exercised on the Mac.)

use cua::stt::{stream, SttConfig, SttEvent};
use futures_util::{SinkExt, StreamExt};
use std::sync::{Arc, Mutex};
use tokio::net::TcpListener;
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::handshake::server::{Request, Response};
use tokio_tungstenite::tungstenite::Message;

#[derive(Default, Debug)]
struct Seen {
    path_and_query: String,
    authorization: String,
    frame_sizes: Vec<usize>,
    audio_bytes: usize,
    terminated: bool,
}

/// Serves one session: `Begin`, a partial turn once audio arrives, the final
/// turn after a second of audio, and `Termination` on `Terminate`.
async fn serve_one(listener: TcpListener, seen: Arc<Mutex<Seen>>, transcript: &'static str) {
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
                    let done = serde_json::json!({"type": "Turn", "turn_order": 0, "end_of_turn": true, "turn_is_formatted": true, "end_of_turn_confidence": 0.93, "transcript": transcript});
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

#[tokio::test]
async fn streams_audio_and_reports_turns() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let seen = Arc::new(Mutex::new(Seen::default()));
    let server = tokio::spawn(serve_one(listener, seen.clone(), "Open the calculator."));

    let config = SttConfig {
        url: format!("ws://127.0.0.1:{port}/v3/ws"),
        api_key: "test-key".into(),
        model: SttConfig::DEFAULT_MODEL.into(),
        sample_rate: 16_000,
    };
    let (audio_tx, audio_rx) = mpsc::channel(64);
    let (event_tx, mut event_rx) = mpsc::channel(64);
    let client = tokio::spawn(stream(config, audio_rx, event_tx));

    // Two seconds of audio in awkward 37 ms chunks, as a microphone might deliver it.
    tokio::spawn(async move {
        for _ in 0..54 {
            audio_tx.send(vec![100i16; 592]).await.unwrap();
        }
    });

    let mut events = Vec::new();
    while let Some(event) = event_rx.recv().await {
        events.push(event);
    }
    client.await.unwrap().unwrap();
    server.await.unwrap();

    assert_eq!(
        events,
        vec![
            SttEvent::Begin,
            SttEvent::Partial("open the".into()),
            SttEvent::Final("Open the calculator.".into()),
            SttEvent::Closed(None),
        ]
    );
    let seen = seen.lock().unwrap();
    assert_eq!(seen.authorization, "test-key", "the key goes in Authorization with no Bearer prefix");
    assert_eq!(
        seen.path_and_query,
        "/v3/ws?sample_rate=16000&encoding=pcm_s16le&speech_model=assemblyai-stt-3-7-realtime-agent"
    );
    assert!(seen.terminated, "the client must send Terminate when the audio ends");
    // Frames are re-chunked to 100 ms (3200 bytes); only the tail may be shorter.
    let (last, full) = seen.frame_sizes.split_last().unwrap();
    assert!(full.iter().all(|size| *size == 3200), "{:?}", seen.frame_sizes);
    assert!(*last <= 3200);
    // Nothing is dropped except a tail shorter than half a frame.
    assert!(54 * 592 * 2 - seen.audio_bytes < 1600, "{} bytes arrived", seen.audio_bytes);
}

#[tokio::test]
async fn a_refused_connection_is_an_error_that_names_the_cause() {
    let config = SttConfig {
        url: "ws://127.0.0.1:1/v3/ws".into(),
        api_key: "k".into(),
        model: SttConfig::DEFAULT_MODEL.into(),
        sample_rate: 16_000,
    };
    let (_audio_tx, audio_rx) = mpsc::channel(1);
    let (event_tx, _event_rx) = mpsc::channel(1);
    let error = stream(config, audio_rx, event_tx).await.unwrap_err().to_string();
    assert!(error.contains("could not open the AssemblyAI streaming connection"), "{error}");
}
