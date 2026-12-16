//! Voice-driven computer-use agent, plus the benchmark it is tuned on.

pub mod action;
pub mod agent;
pub mod audio;
#[cfg(target_os = "linux")]
pub mod bench;
pub mod computer;
pub mod ground;
pub mod keys;
pub mod llm;
pub mod marks;
pub mod stt;
pub mod stt_mock;
pub mod tts;
pub mod voice;
