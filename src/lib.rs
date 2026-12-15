//! Voice-driven computer-use agent, plus the benchmark it is tuned on.

pub mod action;
pub mod agent;
pub mod audio;
#[cfg(target_os = "linux")]
pub mod bench;
pub mod computer;
pub mod keys;
pub mod llm;
pub mod stt;
pub mod voice;
