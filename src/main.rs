use anyhow::{bail, Context, Result};
use clap::{Parser, Subcommand};
use cua::agent::{run_task, AgentConfig, Answer, AskUser, Outcome};
use cua::llm::{Llm, LlmConfig};
use cua::stt::SttConfig;
use cua::tts::{Tts, TtsConfig};
use cua::voice::{self, VoiceOptions};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

#[derive(Parser)]
#[command(name = "cua", about = "Voice-driven computer-use agent: Qwen 3.8 27B (OpenRouter) + AssemblyAI realtime STT")]
struct Cli {
    /// Model slug on OpenRouter.
    #[arg(long, global = true, env = "CUA_MODEL", default_value = LlmConfig::DEFAULT_MODEL)]
    model: String,
    /// Reasoning effort: none, low, medium or high.
    #[arg(long, global = true, env = "CUA_REASONING", default_value = "none")]
    reasoning: String,
    /// Most actions the agent may take on one task. Defaults to 150 for
    /// `run` and `voice`, and 30 for the benchmark, whose scores use that limit.
    #[arg(long, global = true)]
    max_steps: Option<usize>,
    /// Directory for screenshots and trajectories.
    #[arg(long, global = true)]
    out: Option<PathBuf>,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Do one task given as text.
    Run { task: Vec<String> },
    /// Listen to the microphone and do what is said.
    Voice {
        /// Only act on turns that start with this word, e.g. "computer".
        #[arg(long)]
        wake_word: Option<String>,
        /// Speak the outcome aloud.
        #[arg(long)]
        speak: bool,
        /// Stream this WAV file instead of the microphone.
        #[arg(long)]
        wav: Option<PathBuf>,
    },
    /// Transcribe a WAV file through the realtime API and print the turns.
    Transcribe { wav: PathBuf },
    /// Serve a fake AssemblyAI streaming endpoint that "hears" one sentence.
    #[command(hide = true)]
    MockStt {
        #[arg(long, default_value_t = 18999)]
        port: u16,
        /// The transcript every session reports.
        transcript: Vec<String>,
    },
    /// Show what the model would do first on a saved screenshot, without acting.
    #[command(hide = true)]
    Plan {
        image: PathBuf,
        /// Which platform's prompt to use: linux or macos.
        #[arg(long, default_value = "macos")]
        platform: String,
        task: Vec<String>,
    },
    /// Save a screenshot, to check screen-capture permission.
    Screenshot { path: PathBuf },
    /// Check keys, permissions and the model connection.
    Doctor,
    /// Measure click accuracy on a grounding set (see evals/grounding).
    Ground {
        /// A manifest of click targets (see evals/grounding).
        #[arg(long, default_value = "evals/grounding/suite.jsonl")]
        set: PathBuf,
        #[arg(long, default_value_t = 8)]
        jobs: usize,
        /// Only the first N items.
        #[arg(long)]
        limit: Option<usize>,
        /// Which platform's prompt to use: linux or macos.
        #[arg(long, default_value = "linux")]
        platform: String,
        /// Long edge the screenshot is scaled to before the model sees it; 0 picks it from the screen size.
        #[arg(long, default_value_t = 0)]
        image_edge: u32,
    },
    /// Run the OSWorld-style benchmark (Linux).
    #[cfg(target_os = "linux")]
    Bench {
        /// Directory of task files.
        #[arg(long, default_value = "tasks")]
        tasks: PathBuf,
        /// Only tasks whose domain/id contains one of these (comma-separated).
        #[arg(long)]
        filter: Option<String>,
        /// Tasks to run at once.
        #[arg(long, default_value_t = 4)]
        jobs: usize,
        /// Runs per task; the score is the mean.
        #[arg(long, default_value_t = 1)]
        repeat: usize,
        /// Screen size, WIDTHxHEIGHT.
        #[arg(long, default_value = "1280x800")]
        screen: String,
    },
    /// Run one benchmark task (used by `bench`).
    #[cfg(target_os = "linux")]
    #[command(hide = true)]
    BenchOne {
        task: PathBuf,
        #[arg(long)]
        slot: u32,
        #[arg(long)]
        fixtures: PathBuf,
        #[arg(long, default_value = "1280x800")]
        screen: String,
        #[arg(long)]
        quiet: bool,
    },
}

fn llm_from(cli: &Cli) -> Result<Llm> {
    let mut config = LlmConfig::from_env();
    config.model = cli.model.clone();
    config.reasoning = cli.reasoning.clone();
    Llm::new(config)
}

/// Step limit for a task someone asked for in person: room for long jobs,
/// since they can stop it at any time.
const INTERACTIVE_MAX_STEPS: usize = 150;
/// Step limit for benchmark tasks; the recorded scores were measured with it.
#[cfg(target_os = "linux")]
const BENCH_MAX_STEPS: usize = 30;

fn agent_config(cli: &Cli) -> AgentConfig {
    AgentConfig { max_steps: cli.max_steps.unwrap_or(INTERACTIVE_MAX_STEPS), run_dir: cli.out.clone(), ..AgentConfig::default() }
}

/// Asks the agent's questions on the terminal; an empty line or end of
/// input means no answer.
struct Terminal;

impl AskUser for Terminal {
    fn ask(&mut self, _question: &str, secret: bool) -> Answer {
        Box::pin(async move {
            eprint!("   your answer{} (empty to stop): ", if secret { ", not shown as you type" } else { "" });
            let line = tokio::task::spawn_blocking(move || {
                // Turn off terminal echo for a password or code.
                let stty = |arg: &str| {
                    let _ = std::process::Command::new("stty").arg(arg).stdin(std::process::Stdio::inherit()).status();
                };
                if secret {
                    stty("-echo");
                }
                let mut line = String::new();
                let read = std::io::stdin().read_line(&mut line).ok().map(|_| line);
                if secret {
                    stty("echo");
                    eprintln!();
                }
                read
            })
            .await
            .ok()
            .flatten()?;
            let line = line.trim().to_string();
            (!line.is_empty()).then_some(line)
        })
    }
}

/// Ctrl-C cancels the running task; a second one exits.
fn cancel_on_ctrl_c() -> Arc<AtomicBool> {
    let cancel = Arc::new(AtomicBool::new(false));
    let flag = cancel.clone();
    tokio::spawn(async move {
        loop {
            if tokio::signal::ctrl_c().await.is_err() {
                return;
            }
            if flag.swap(true, Ordering::Relaxed) {
                std::process::exit(130);
            }
            eprintln!("\nStopping after this step (Ctrl-C again to quit now).");
        }
    });
    cancel
}

#[cfg(target_os = "linux")]
fn parse_screen(text: &str) -> Result<(u32, u32)> {
    let (w, h) = text.split_once('x').context("screen must look like 1280x800")?;
    Ok((w.parse()?, h.parse()?))
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    match &cli.command {
        Command::Run { task } => {
            let task = task.join(" ");
            if task.trim().is_empty() {
                bail!("give a task, e.g. cua run \"open the calculator\"");
            }
            let llm = llm_from(&cli)?;
            let mut computer = cua::computer::local()?;
            let cancel = cancel_on_ctrl_c();
            let result = run_task(&llm, computer.as_mut(), &task, &agent_config(&cli), &cancel, &mut Terminal).await;
            println!("{:?} in {} steps, {:.1}s", result.outcome, result.steps, result.seconds);
            if !matches!(result.outcome, Outcome::Done { .. }) {
                std::process::exit(1);
            }
        }
        Command::Voice { wake_word, speak, wav } => {
            let stt = SttConfig::from_env();
            if stt.api_key.is_empty() && stt.url == SttConfig::DEFAULT_URL {
                bail!("set ASSEMBLYAI_API_KEY to use voice control");
            }
            let llm = llm_from(&cli)?;
            let mut computer = cua::computer::local()?;
            let audio = match wav {
                Some(path) => cua::audio::wav_source(path, true)?,
                None => cua::audio::microphone()?,
            };
            let options = VoiceOptions {
                wake_word: wake_word.clone(),
                speak: *speak,
                tts: std::sync::Arc::new(Tts::new(TtsConfig::from_env())?),
                max_commands: wav.as_ref().map(|_| 1),
            };
            voice::run(&llm, computer.as_mut(), stt, audio, &agent_config(&cli), options).await?;
        }
        Command::Transcribe { wav } => {
            let stt = SttConfig::from_env();
            let audio = cua::audio::wav_source(wav, true)?;
            let (tx, mut rx) = tokio::sync::mpsc::channel(64);
            let session = tokio::spawn(cua::stt::stream(stt, audio, tx));
            while let Some(event) = rx.recv().await {
                match event {
                    cua::stt::SttEvent::Final(text) => println!("{text}"),
                    cua::stt::SttEvent::Closed(Some(reason)) => eprintln!("session ended: {reason}"),
                    _ => {}
                }
            }
            session.await??;
        }
        Command::MockStt { port, transcript } => {
            let transcript = transcript.join(" ");
            eprintln!("mock streaming STT on ws://127.0.0.1:{port}/v3/ws, transcript {transcript:?}");
            loop {
                let listener = tokio::net::TcpListener::bind(("127.0.0.1", *port)).await?;
                cua::stt_mock::serve_one(listener, Default::default(), transcript.clone()).await;
            }
        }
        Command::Screenshot { path } => {
            let mut computer = cua::computer::local()?;
            let shot = computer.screenshot()?;
            let size = computer.size()?;
            shot.save(path)?;
            println!("{}x{} pixels, screen is {}x{} points → {}", shot.width(), shot.height(), size.0, size.1, path.display());
        }
        Command::Doctor => doctor(&cli).await?,
        Command::Plan { image, platform, task } => {
            let shot = image::open(image).with_context(|| format!("reading {}", image.display()))?.to_rgb8();
            let decision = cua::agent::first_action(&llm_from(&cli)?, &shot, platform, &task.join(" "), 0).await?;
            println!("Thought: {}", decision.thought);
            println!("1. {:?}", decision.action);
            for (i, (_, action)) in decision.more.iter().enumerate() {
                println!("{}. {action:?}", i + 2);
            }
        }
        Command::Ground { set, jobs, limit, platform, image_edge } => {
            let options = cua::ground::Options {
                jobs: *jobs,
                limit: *limit,
                platform: platform.clone(),
                image_edge: *image_edge,
                out: cli.out.as_ref().map(|dir| dir.join("grounding.json")),
            };
            cua::ground::run(&llm_from(&cli)?, set, &options).await?;
        }
        #[cfg(target_os = "linux")]
        Command::Bench { tasks, filter, jobs, repeat, screen } => {
            bench_all(&cli, tasks, filter.as_deref(), *jobs, *repeat, screen).await?;
        }
        #[cfg(target_os = "linux")]
        Command::BenchOne { task, slot, fixtures, screen, quiet } => {
            let task = cua::bench::load_task(task)?;
            let options = cua::bench::OneOptions {
                slot: *slot,
                out_dir: cli.out.clone().context("--out is required")?,
                fixtures: fixtures.clone(),
                max_steps: cli.max_steps.unwrap_or(BENCH_MAX_STEPS),
                screen: parse_screen(screen)?,
                verbose: !*quiet,
            };
            std::fs::create_dir_all(&options.out_dir)?;
            let result = cua::bench::run_one(&llm_from(&cli)?, &task, &options).await;
            println!("{}", serde_json::to_string(&result)?);
        }
    }
    Ok(())
}

/// Moves the pointer a little and back, to prove input events are accepted.
fn pointer_round_trip(computer: &mut dyn cua::computer::Computer) -> Result<String> {
    let start = computer.cursor().context("could not read the pointer position")?;
    let (width, height) = computer.size()?;
    let target = ((start.0 + 40).min(width as i32 - 2).max(1), (start.1 + 40).min(height as i32 - 2).max(1));
    let target = if target == start { (start.0 - 40, start.1 - 40) } else { target };
    computer.mouse_move(target.0, target.1)?;
    std::thread::sleep(std::time::Duration::from_millis(150));
    let moved = computer.cursor().context("could not read the pointer position")?;
    computer.mouse_move(start.0, start.1)?;
    if (moved.0 - target.0).abs() > 2 || (moved.1 - target.1).abs() > 2 {
        anyhow::bail!("asked the pointer to go to {target:?} but it is at {moved:?}: input events are not getting through");
    }
    Ok(format!("moved to {target:?} and back to {start:?}"))
}

/// Records a moment of audio. Without Microphone permission macOS does not
/// fail: it hands over digital silence, so `voice` would wait forever for
/// speech. Even a quiet room never reads exactly zero on a working mic.
#[cfg(target_os = "macos")]
async fn microphone_check() -> Result<String> {
    let mut rx = cua::audio::microphone()?;
    let (mut samples, mut peak) = (0usize, 0i32);
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_millis(1500);
    while let Ok(Some(chunk)) = tokio::time::timeout_at(deadline, rx.recv()).await {
        samples += chunk.len();
        peak = chunk.iter().fold(peak, |p, s| p.max((*s as i32).abs()));
    }
    if samples == 0 {
        bail!("no audio arrived in 1.5 s");
    }
    if peak == 0 {
        bail!("only digital silence: allow this terminal in System Settings › Privacy & Security › Microphone, then restart it");
    }
    Ok(format!("{:.1}s of audio, peak level {:.0}%", samples as f64 / 16_000.0, peak as f64 * 100.0 / i16::MAX as f64))
}

async fn doctor(cli: &Cli) -> Result<()> {
    let mut ok = true;
    let mut check = |name: &str, result: Result<String>| match result {
        Ok(detail) => println!("✔ {name}: {detail}"),
        Err(e) => {
            ok = false;
            println!("✘ {name}: {e:#}");
        }
    };
    let computer = cua::computer::local();
    match computer {
        Ok(mut computer) => {
            check("screen size", computer.size().map(|(w, h)| format!("{w}x{h} points")));
            check("screenshot", computer.screenshot().map(|s| format!("{}x{} pixels", s.width(), s.height())));
            #[cfg(target_os = "macos")]
            check(
                "screen recording permission",
                if cua::computer::macos::screen_recording_allowed() || cua::computer::macos::request_screen_recording() {
                    Ok("granted".into())
                } else {
                    Err(anyhow::anyhow!("not granted, so screenshots show only the wallpaper. Allow this terminal in System Settings › Privacy & Security › Screen & System Audio Recording, then restart it."))
                },
            );
            #[cfg(target_os = "macos")]
            check(
                "accessibility permission",
                if cua::computer::macos::accessibility_allowed(true) {
                    Ok("granted".into())
                } else {
                    Err(anyhow::anyhow!("not granted, so mouse and keyboard events are silently dropped. Allow this terminal in System Settings › Privacy & Security › Accessibility, then restart it."))
                },
            );
            check("pointer control", pointer_round_trip(computer.as_mut()));
        }
        Err(e) => check("input control", Err(e)),
    }
    let llm = llm_from(cli)?;
    let reply = llm.complete(&[serde_json::json!({"role": "user", "content": "Reply with the single word: ready"})]).await;
    check(&format!("model {}", llm.config.model), reply.map(|c| format!("answered {:?} via {}", c.content.trim(), c.provider)));
    #[cfg(target_os = "macos")]
    check("microphone", microphone_check().await);
    let stt = SttConfig::from_env();
    check(
        "AssemblyAI key",
        if stt.api_key.is_empty() {
            Err(anyhow::anyhow!("ASSEMBLYAI_API_KEY is not set"))
        } else {
            Ok(format!("set, model {}", stt.model))
        },
    );
    let tts = Tts::new(TtsConfig::from_env())?;
    check(
        "text-to-speech",
        tts.synthesize("Ready.").await.map(|wav| format!("{} answered with {} KB of audio", tts.config.model, wav.len() / 1024)),
    );
    if !ok {
        std::process::exit(1);
    }
    Ok(())
}

#[cfg(target_os = "linux")]
async fn bench_all(cli: &Cli, tasks_dir: &std::path::Path, filter: Option<&str>, jobs: usize, repeat: usize, screen: &str) -> Result<()> {
    use cua::bench::{find_tasks, load_task, report, TaskResult};
    let fixtures = tasks_dir.join("fixtures");
    let mut queue = Vec::new();
    for path in find_tasks(tasks_dir)? {
        let task = load_task(&path)?;
        let name = format!("{}/{}", task.domain, task.id);
        let wanted = filter.is_none_or(|f| f.split(',').any(|part| name.contains(part.trim())));
        if wanted {
            for run in 0..repeat.max(1) {
                queue.push((path.clone(), name.clone(), run));
            }
        }
    }
    if queue.is_empty() {
        bail!("no tasks matched");
    }
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_secs();
    let out_root = cli.out.clone().unwrap_or_else(|| PathBuf::from("runs").join(format!("bench-{stamp}")));
    std::fs::create_dir_all(&out_root)?;
    let exe = std::env::current_exe()?;
    let total = queue.len();
    eprintln!("Running {total} task runs, {jobs} at a time, model {} → {}", cli.model, out_root.display());

    let queue = Arc::new(std::sync::Mutex::new(queue.into_iter().enumerate().collect::<Vec<_>>()));
    let started = std::time::Instant::now();
    let mut workers = Vec::new();
    for slot in 0..jobs.max(1) {
        let (queue, exe, out_root, fixtures) = (queue.clone(), exe.clone(), out_root.clone(), fixtures.clone());
        let (model, reasoning, max_steps, screen) =
            (cli.model.clone(), cli.reasoning.clone(), cli.max_steps.unwrap_or(BENCH_MAX_STEPS), screen.to_string());
        workers.push(tokio::spawn(async move {
            let mut results: Vec<TaskResult> = Vec::new();
            loop {
                let next = queue.lock().expect("queue lock").pop();
                let Some((index, (path, name, run))) = next else { break };
                let dir =
                    out_root.join(format!("{}{}", name.replace('/', "__"), if run > 0 { format!("__r{run}") } else { String::new() }));
                let output = tokio::process::Command::new(&exe)
                    .arg("bench-one")
                    .arg(&path)
                    .args(["--slot", &(slot as u32 * 50 + index as u32 % 50).to_string()])
                    .arg("--fixtures")
                    .arg(&fixtures)
                    .args(["--screen", &screen, "--model", &model, "--reasoning", &reasoning])
                    .args(["--max-steps", &max_steps.to_string()])
                    .arg("--out")
                    .arg(&dir)
                    .arg("--quiet")
                    .kill_on_drop(true)
                    .output()
                    .await;
                let result = output
                    .ok()
                    .and_then(|o| String::from_utf8(o.stdout).ok())
                    .and_then(|text| text.lines().rev().find_map(|l| serde_json::from_str::<TaskResult>(l).ok()));
                let result = result.unwrap_or_else(|| TaskResult {
                    id: name.rsplit('/').next().unwrap_or(&name).to_string(),
                    domain: name.split('/').next().unwrap_or("misc").to_string(),
                    score: 0.0,
                    outcome: "HarnessError".into(),
                    steps: 0,
                    seconds: 0.0,
                    detail: "the task process produced no result".into(),
                });
                eprintln!(
                    "{} {:<44} {:<10} {:>2} steps {:>5.1}s  {}",
                    if result.score >= 1.0 { "PASS" } else { "FAIL" },
                    name,
                    result.outcome.chars().take(10).collect::<String>(),
                    result.steps,
                    result.seconds,
                    if result.score >= 1.0 { String::new() } else { result.detail.chars().take(110).collect() }
                );
                results.push(result);
            }
            results
        }));
    }
    let mut results = Vec::new();
    for worker in workers {
        results.extend(worker.await?);
    }
    results.sort_by(|a, b| (&a.domain, &a.id).cmp(&(&b.domain, &b.id)));
    let table = report(&results);
    println!("\n{table}");
    println!("{} task runs in {:.0}s wall time", results.len(), started.elapsed().as_secs_f64());
    std::fs::write(out_root.join("results.json"), serde_json::to_string_pretty(&results)?)?;
    std::fs::write(out_root.join("report.md"), table)?;
    Ok(())
}
