# cua — talk to your computer

A computer-use agent in Rust. You say what you want; it looks at the screen and
works the mouse and keyboard until it is done.

- **Brain:** `qwen/qwen3.8-27b` through [OpenRouter](https://openrouter.ai).
- **Ears:** AssemblyAI's realtime API, model `assemblyai-stt-3-7-realtime-agent`
  (AssemblyAI-STT-3.7-Realtime-Agent).
- **Hands:** macOS (CoreGraphics events) for the demo, X11 for the benchmark.

## Run it on a Mac

Needs Rust ([rustup.rs](https://rustup.rs)) and the Xcode Command Line Tools
(`xcode-select --install`).

```bash
git clone https://github.com/alexkroman/computer-use && cd computer-use
```

```bash
cargo build --release
```

```bash
export OPENROUTER_API_KEY=...        # openrouter.ai/keys
export ASSEMBLYAI_API_KEY=...        # assemblyai.com/dashboard
```

macOS asks for three permissions for the terminal app you run this from
(System Settings › Privacy & Security). Grant them, then **quit and reopen the
terminal**:

| Permission                      | Why                        |
| ------------------------------- | -------------------------- |
| Accessibility                   | move the mouse, press keys |
| Screen & System Audio Recording | take screenshots           |
| Microphone                      | hear you                   |

Check everything at once:

```bash
./target/release/cua doctor
```

`doctor` also moves the pointer a little and back to prove input events get
through. For the full check of the Mac backend, run the desktop-control test:
it opens a probe window, drives it with real clicks, drags, scrolls, typing
and key combinations, and checks what the window received and that a
screenshot shows it at the right scale. Keep your hands off the mouse and
keyboard for the half minute it takes.

```bash
cargo test --test mac_input -- --ignored --nocapture
```

It prints one PASS or FAIL line per check and leaves the probe's event log, a
screenshot and `report.txt` in `target/mac-probe/`. It needs the Xcode
command line tools (`swiftc`).

Then talk to it:

```bash
./target/release/cua voice
```

Say a task ("Open Safari and search for flights to Lisbon", "Make a new note
that says call the dentist"). It starts when you stop speaking.

- **Stop a task:** say "stop", press Ctrl-C, or throw the pointer into the
  top-left corner of the screen.
- `--wake-word computer` only acts on sentences that start with "computer", so
  it ignores the rest of the room.
- `--speak` says the outcome aloud.
- **When it needs you** (a password, a code, which of two contacts) it asks
  aloud and takes your next sentence as the answer. In `cua run` it asks on
  the terminal; passwords and codes are not shown as you type. The model never
  sees them either: it types a placeholder (`{{secret_1}}`) that becomes the
  real answer only as it is typed, so they stay out of the model provider,
  the terminal and the run log.
- `--out runs/NAME` keeps every screenshot, a copy with each click marked and
  numbered (`step_NN_actions.png`), and the full trajectory.
- No microphone handy? `./target/release/cua run "open the calculator and compute 17 times 23"`.

It controls the real mouse and keyboard and can do anything you can do from
them, so watch it, and keep your hands off the trackpad while it works.

## How it works

Each step: take a screenshot → send it to the model with the task and the
recent history → the model replies with one action (click, type, key, scroll,
drag, open an app, ask the user, or finish), optionally followed by keyboard
actions → perform them → wait for the screen to settle.

Things that turned out to matter:

- **Provider.** OpenRouter's default route for this model is Cerebras, where
  click coordinates come back wrong (0 of 7 targets hit on a pointing probe,
  on every prompt style). The same model on twelve other providers hit 7 of 7.
  The agent pins `modal,coreweave,nebius` and never uses Cerebras
  (`CUA_PROVIDERS`, `CUA_IGNORE_PROVIDERS`).
- **Coordinates.** The model points on a 1000×1000 grid whatever the image
  size, so one mapping serves a 1280×800 test screen and a Retina Mac.
- **Resolution.** At 1280 px wide it misread small text ("482.75" as
  "462.75"), so screenshots are enlarged to at least 2880 px on the long edge. Larger
  screens go to the model at their own size, up to 3840 px: halving a 4K
  screenshot to 1920 dropped click accuracy on small targets from 87% to 74%,
  and on real application windows 2880 px lifted icon clicks from 69% to 80%.
- **Its own console.** The terminal running `cua` shows the model's thoughts
  ("the display shows 391"), and a model checking its work could read its own
  claims back. On a Mac the console's visible area is painted grey in every
  screenshot (`CUA_SHOW_OWN_WINDOW=1` to turn off). Grey, not cut out: it
  still covers what is behind it, so a click there would land in the terminal.
- **Chaining actions.** Every model call costs seconds, so a click may carry
  keyboard actions in `next` (click a field, type, press Return): a TextEdit
  task went from 12 calls and 148 s to 4 calls and 48 s. Clicks are never
  chained: told it could, the model planned later clicks from the keypad
  layout instead of pointing at them and hit 8 for 1 and 6 for 7, while one
  click per call hit every time. Repeated `<tool_call>` tags did not work at
  all: the model stops after one call on every provider; an array inside the
  call, with an example, did. A chained action is skipped if the spot it acts
  on has changed since the model looked (a dialog over it); the check is local
  because a video call elsewhere on screen changed 21% of the pixels.
  `CUA_MAX_ACTIONS=1` turns chaining off.
- **Knowing when to quit.** Told only "say so if a task is impossible", it
  spent every step trying to force impossible tasks through (once by
  installing Bluetooth packages as root). It is now told to judge feasibility
  early and never to install software or change system configuration to do it.

## The benchmark

`cua bench` is a fast, local stand-in for
[OSWorld-Verified](https://os-world.github.io). It keeps OSWorld's task shape
— an instruction, `config` steps that prepare the machine, and an `evaluator`
that inspects the machine's final state rather than believing the agent —
including infeasible tasks, which pass only when the agent declines them. Where
OSWorld restores a VM snapshot per task, this starts a fresh Xvfb display and
an empty home directory, run as an unprivileged user, so a task takes seconds
to set up.

It is **not** OSWorld, and scores here are not comparable with the OSWorld
leaderboard. All 170 tasks were written for this suite. They cover LibreOffice
Calc, Writer and Impress, Chromium on a local site, GIMP, VLC, VS Code, a
terminal and file manager, a text editor, and work that crosses several of
these. 23 of them (`long-*`) carry several requirements each, all checked.

```bash
scripts/setup-linux.sh        # Ubuntu 24.04: desktop apps and tools
```

```bash
cargo build && ./target/debug/cua bench --jobs 6 --screen 1920x1080
```

```bash
./target/debug/cua --max-steps 50 bench --filter long- --repeat 3
```

Each run leaves screenshots, the trajectory and the sandbox's home directory
under `runs/`. Tasks live in `tasks/<domain>/<id>.json`; they are generated by
`tasks/fixtures/generate_tasks.py` — edit a task there and re-run it
(`python3 -P generate_tasks.py`, from `tasks/fixtures`).

## Click accuracy

`cua ground` measures one thing: given a screenshot and an instruction, does
the model's click land inside the target? It uses the same prompt and image
scaling as the agent.

```bash
./target/debug/cua ground                      # evals/grounding/suite.jsonl
```

The set has two parts, both made here:

- **Mock screens** (`generate.cjs`, 782 items): look-alikes of an IDE, a
  spreadsheet, an image editor and others, rendered by Chromium so every
  target's box is exact. One slice is at 1920x1080 and 1280x720, one at 2.5K
  to 4K with small controls. Rebuild the images with
  `npm ci && node generate.cjs` in `evals/grounding`.
- **Real windows** (`capture_real.py`, `build_real.py`, 380 items): LibreOffice,
  GIMP, the file manager and others with their menus and dialogs open, target
  boxes read from the applications' accessibility data. The screenshots are
  in the repository.

Some items ask for a control that is not on the screen; the right answer is
to decline.

## How the evals relate to public benchmarks

`evals/reference/profile.py` reads the task and annotation files of OSWorld,
OSWorld-G, ScreenSpot-v2, ScreenSpot-Pro, macOSWorld and WindowsAgentArena
(cloned separately; none of it is stored here) and records their shape:
which apps, how long the instructions are, how small the targets are, what
kind of evidence a task is judged on. `check_alignment.py` compares this
suite with that profile. **No public benchmark item is run**: they shape the
suite, they are not the suite.

What that does and does not establish: the suite now has a similar mix of
apps, checkers, target sizes and instruction styles. It does not establish
that scores move together. That needs several models with published scores
run on this suite, which has not been done, and the short tasks here are
easier than OSWorld's (see the numbers below).

Latest results with `qwen/qwen3.8-27b` (single runs unless noted):

| What                                                        |                                                                                                                  Result |
| ----------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------: |
| Original 96 short tasks, two passes                         |                                                                                                       188 / 192 (97.9%) |
| 34 new single-app tasks (Impress, GIMP, VLC, VS Code)       |                                                                                                         32 / 34 (94.1%) |
| 27 cross-app tasks                                          |                                                                                                          27 / 27 (100%) |
| 23 long tasks                                               | 16 done correctly (one was marked wrong by a checker, since fixed), 1 failed, 6 not scored (API credit ran out mid-run) |
| Click accuracy, mock screens at 1080p and 720p              |                                                                                                                   94.7% |
| Click accuracy, mock screens at 2.5K to 4K, full-size image |                                                                                                                   86.5% |
| Click accuracy, real windows                                |                                                                         83.4% (icons 69%, declining absent targets 46%) |

The short tasks are close to saturated, so they catch regressions but cannot
rank strong agents; the long tier and the click-accuracy set are where there
is room to move.

## Tests

```bash
cargo test
```

Unit tests cover action parsing, key names, coordinate mapping, audio
resampling, the evaluators and the realtime protocol. `tests/stt_stream.rs`
runs the streaming client against a local server that speaks AssemblyAI's v3
protocol (`src/stt_mock.rs`).

## Working on it

```bash
scripts/install-hooks.sh
```

turns on the pre-commit hook: before each commit it runs `scripts/lint.sh --fix`,
which formats and lints everything (rustfmt and clippy; ruff for Python; shfmt
and shellcheck for shell; swift-format for the Mac probe; prettier for
Markdown, YAML, JavaScript and CSS) and puts the formatters' changes into the
commit. A tool that is not installed is skipped. `scripts/lint.sh` on its own
only checks, which is what CI runs.

## Configuration

| Variable               | Default                                 |
| ---------------------- | --------------------------------------- |
| `OPENROUTER_API_KEY`   | required                                |
| `ASSEMBLYAI_API_KEY`   | required for `voice`                    |
| `CUA_MODEL`            | `qwen/qwen3.8-27b`                      |
| `CUA_PROVIDERS`        | `modal,coreweave,nebius`                |
| `CUA_IGNORE_PROVIDERS` | `cerebras`                              |
| `CUA_REASONING`        | `none` (`low`, `medium`, `high`)        |
| `CUA_IMAGE_EDGE`       | `0`: screen size, between 2880 and 3840 |
| `CUA_HISTORY_IMAGES`   | `3`                                     |
| `CUA_STT_MODEL`        | `assemblyai-stt-3-7-realtime-agent`     |
| `CUA_STT_URL`          | `wss://streaming.assemblyai.com/v3/ws`  |
