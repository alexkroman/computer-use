//! The streaming client against a local server that speaks AssemblyAI's v3
//! protocol. (The cloud sandbox this is developed in cannot open outbound
//! WebSockets, so the real service is exercised on the Mac.)

use cua::stt::{stream, SttConfig, SttEvent};
use cua::stt_mock::{serve_one, Seen};
use std::sync::{Arc, Mutex};
use tokio::net::TcpListener;
use tokio::sync::mpsc;

#[tokio::test]
async fn streams_audio_and_reports_turns() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let seen = Arc::new(Mutex::new(Seen::default()));
    let server = tokio::spawn(serve_one(listener, seen.clone(), "Open the calculator.".to_string()));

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
