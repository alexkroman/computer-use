# cua — talk to your computer

A computer-use agent in Rust. You say what you want; it looks at the screen and
works the mouse and keyboard until it is done.

- **Brain:** `qwen/qwen3.8-27b` through [OpenRouter](https://openrouter.ai),
  served by CoreWeave.
- **Ears:** AssemblyAI's realtime speech-to-text, model
  `assemblyai-stt-3-7-realtime-agent` (AssemblyAI-STT-3.7-Realtime-Agent).
- **Voice:** AssemblyAI text-to-speech, model `assemblyai-tts-1-1`
  (AssemblyAI-TTS-1.1).
- **Hands:** macOS (CoreGraphics events) for the demo, X11 for the benchmark.
  The mouse and keyboard go through the same `enigo` code on both.

It is a command-line tool. There is no Mac app: the terminal you run it from
is what macOS grants the permissions to.

## What has been checked, and where

| Claim                                                   | Checked how                                                                     |
| ------------------------------------------------------- | ------------------------------------------------------------------------------- |
| The agent completes tasks                               | 174 tasks on Linux (X11); see [The benchmark](#the-benchmark)                   |
| Clicks land where the model points                      | 1,162 click targets on Linux screenshots; see [Click accuracy](#click-accuracy) |
| Mouse, keyboard and screenshots work on a Mac           | `tests/mac_input.rs`, on GitHub's macOS runner in CI and by hand on a real Mac  |
| Speech-to-text protocol                                 | `tests/stt_stream.rs` against a local server speaking the v3 protocol           |
| Text-to-speech returns audio                            | A live request from Linux; playing it through `afplay` is untested here         |
| Microphone in, spoken questions and answers, end to end | On a Mac only, by hand                                                          |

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
- `--speak` says the outcome aloud, in AssemblyAI's voice (`CUA_TTS_VOICE`
  picks one). If the speech service cannot be reached it falls back to the
  Mac's own `say`.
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

A step takes about 3.1 seconds: 1.7 s waiting for the screen to settle, 1.1 s
for the model, 0.3 s performing the action (measured over a full benchmark
run; each run's `trajectory.json` records where every step's time went).

Things that turned out to matter:

- **Provider.** The same model is served by many hosts on OpenRouter, and they
  differ. Cerebras, the default route, reads the screen correctly but returns
  wrong positions (6 of 30 clicks on target at every image size). Of the
  others, CoreWeave was the fastest that also clicked accurately: 1.65 s a
  call, against 2.6 s for Wafer and Nebius and 4.9 s for Modal, all at 15 of
  16 clicks. The agent uses CoreWeave only, with no fallback, and retries for
  about half a minute if it is briefly unavailable (`CUA_PROVIDERS`).
- **Coordinates.** The model points on a 1000×1000 grid whatever the image
  size, so one mapping serves a 1280×800 test screen and a Retina Mac.
- **Resolution.** At 1280 px wide it misread small text ("482.75" as
  "462.75"), so screenshots are enlarged to at least 2880 px on the long edge.
  Larger screens go to the model at their own size, up to 3840 px: halving a
  4K screenshot to 1920 dropped click accuracy on small targets from 87% to
  74%, and on real application windows 2880 px lifted icon clicks from 69% to
  80%.
- **History.** The model sees the last three screenshots. Only the newest is
  full size; the two before it are shrunk to about 1.06 million pixels (the
  budget the UI-TARS SDK uses). Full-size history doubled the tokens and
  the model's time for no gain (17 of 20 runs passed on the tasks that fail
  most, against 16 of 20 with small history), and three screenshots did as
  well as five on the long tasks (40 of 46 against 39 of 46) with 15% fewer
  tokens. `CUA_HISTORY_IMAGES` and `CUA_HISTORY_PIXELS` change it.
- **Waiting for the screen.** After an action the agent takes screenshots
  until two in a row match. A screen that has not reacted yet also looks
  settled, so it waits longer when little or nothing has changed since
  before the action (0.5 s and 0.9 s) and not at all after a large change.
- **Not waiting for the model.** The model is asked about the first
  screenshot after an action, 120 ms in, while that wait goes on. If the
  settled screen is pixel-for-pixel the same, which it was on 61% of steps,
  the answer is already on its way; otherwise the call is dropped and made
  again with the settled screen. That took a step from 3.9 s to 3.2 s.
  `CUA_EARLY_CALL=0` turns it off.
- **Enlarging the screenshot.** Scaling 1080p up to 2880 px took half a
  second a step with the `image` crate; a SIMD resize does it in 30 ms, with
  the same click accuracy (328 and 330 of 380 real-window targets).
- **Loops.** Most failed tasks did not go wrong; they repeated one action
  until the steps ran out. Three things break that. Repeated turns are
  collapsed to one copy, because a transcript that shows the same click
  several times makes the model click again. Once it has repeated itself
  twice, the next call runs at a higher temperature: at temperature 0 the
  same input gives the same answer, and a loop makes every input the same.
  And a click repeated after it did nothing is aimed again by a separate
  call that sees only the enlarged surroundings, since the usual cause is a
  small control missed by a few pixels (it put a radio button 12 px too
  low, saw that it had missed, and sent the same coordinates twelve more
  times). Showing that close-up beside the screenshot instead made things
  worse: the model took it for the screen at another scale.
- **Its own console.** The terminal running `cua` shows the model's thoughts
  ("the display shows 391"), and a model checking its work could read its own
  claims back. On a Mac the console's visible area is painted grey in every
  screenshot (`CUA_SHOW_OWN_WINDOW=1` to turn off). Grey, not cut out: it
  still covers what is behind it, so a click there would land in the terminal.
- **Chaining actions.** Every model call costs seconds, so a click may carry
  keyboard actions in `next` (click a field, type, press Return): a TextEdit
  task went from 12 calls and 148 s to 4 calls and 48 s. Clicks are never
  chained: told it could, the model planned later clicks from the keypad
  layout instead of pointing at them and missed, while one click per call hit
  every time. A chained action is skipped if the spot it acts on has changed
  since the model looked (a dialog over it). `CUA_MAX_ACTIONS=1` turns
  chaining off.
- **Switching windows.** `switch_window` brings an open window to the front
  by part of its title (`wmctrl` on Linux, System Events on a Mac), instead
  of `open_app`, which can start a second copy. It made no measurable
  difference to the score (61 of 64 multi-app runs against 60 of 63) and
  worked every time it was used. The Mac side has not been run on a Mac.
- **Running scripts.** With `CUA_CODE=on` the model also gets `run_code`: a
  shell script whose output comes back as text. It is **off by default**,
  because a script can do anything your account can; `CUA_CODE=ask` shows
  each script and waits for a yes. On the long tasks it changed nothing
  (41 of 46 with it, 41 of 46 without), and where the model used it, it
  sometimes did the task by script rather than in the application.
- **Tried and removed.** A notebook the model could write to and always see:
  it wrote to it in at most 4 of 45 runs, and the score was no better (34 and
  37 of 46 against 41). Its Thought lines are kept for the whole task
  already. Three ideas from the agents at the top of the OSWorld leaderboard,
  each measured on the long and impossible tasks, twice each: a list of the
  task's end states that the model checks before finishing (58 of 68, the
  same as without it), notes on each application's pitfalls (52 against 55 in
  a run that shared the machine with other work, so weak evidence, but no
  sign of a gain), and refusing an action taken for the fifth time on an
  unchanged screen (it fired in one run of 68, which failed anyway). A check
  that the label under a click matched what the model said it was clicking
  needed an OCR dependency and was dropped with it.
- **Runaway replies.** Asked to type a long script, the model sometimes
  repeats one phrase until the reply hits its length limit, with no action in
  it. Shown that reply back whole, it carried on from where it stopped. Such a
  reply is now cut to its first 300 characters in the history, the model is
  told what happened, and the next call runs at a higher temperature.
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
leaderboard. All 174 tasks were written for this suite. They cover LibreOffice
Calc, Writer and Impress, Chromium on a local site, GIMP, VLC, VS Code, a
terminal and file manager, a text editor, and work that crosses several of
these. 23 of them (`long-*`) carry several requirements each, all checked, and
22 (`infeasible-*`) cannot be done and pass only when the agent says so.

Four are open-ended rather than clerical:

- **Draw a clock in GIMP** (`gimp/draw-clock`, `draw-clock-ten-past-ten`). The
  checker reads the saved image: a closed ring, two hands of different length
  leaving one centre, and the time they show. Two hands within 15° of each
  other read as one, so it cannot check times such as five past one.
- **Play 2048 in the browser** (`chrome/play-2048-to-64`, `-to-256`). The local
  site serves the original game (Gabriele Cirulli's, MIT; see
  `tasks/fixtures/site/2048/`) with one added script that reports the score
  and highest tile to the local server after each move. A game is one move a
  step, so these tasks set their own step limit (`max_steps` in the task
  file: 100 and 250) instead of the run's.

```bash
scripts/setup-linux.sh        # Ubuntu 24.04: desktop apps and tools
```

```bash
cargo build && ./target/debug/cua bench --jobs 5 --screen 1920x1080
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

## Results

Latest full run with `qwen/qwen3.8-27b` on CoreWeave, one attempt per task, a
1920×1080 screen, at most 40 steps, five tasks at a time: **163 of 170
(95.9%)**, 3.1 s a step. It predates the four open-ended tasks. Six of the
seven failures were long tasks (two in VS Code, two across apps, one each in
Impress and Calc); the seventh was an impossible task the agent kept trying.

Nine full runs on successive versions of the loop scored between 160 and 167,
and the tasks that fail differ from run to run: many of the long ones pass on
one attempt and fail on the next. Two runs of the long and impossible tasks
on the same build, an hour apart, passed 55 and 58 of 68. So a difference of
a few tasks between two single runs is noise; use `--repeat` on the tasks in
question before believing it, and run nothing else on the machine meanwhile.

The open-ended tasks, a few attempts each:

| Task                               | Passed  | What happened                                                                  |
| ---------------------------------- | ------- | ------------------------------------------------------------------------------ |
| Draw a clock showing three o'clock | 7 of 11 | Never draws with the mouse: it opens GIMP's Script-Fu console and types Scheme |
| Draw a clock showing ten past ten  | 0 of 7  | Same approach; it rarely finds a way to script a slanted line                  |
| 2048: reach a 64 tile (100 steps)  | 2 of 2  | 38 and 47 steps; reads the board and makes one reasoned move per look          |
| 2048: reach a 256 tile (250 steps) | 1 of 2  | 176 steps for the pass; the other run was at 128 when its steps ran out        |

On the clock, two things were tried on five attempts each and neither
helped: a prompt rule to draw with the mouse rather than a script (1 of 5 and
0 of 5, against 3 of 5 and 0 of 5 without it), and reasoning set to low (3 of
5 and 0 of 5, at 4.2 s a model call instead of 1.7 s). In 5 of those 40 runs
the model drew the right clock, one of them at ten past ten, and then saved
it from a script to the home folder instead of Pictures, a path it made up.

Click accuracy, measured before the move to CoreWeave: 94.7% on mock screens
at 1080p and 720p, 86.5% on mock screens at 2.5K to 4K, and 86% on real
windows (icons 80%).

Two other models have been tried through the same prompt.
`qwen/qwen4-35b-a3b`, the open Qwen4 nearest in size, hit 26 of the same 40
click targets on its best host (Alibaba; 21 on Modal, 10 on Makora) and
passed 6 of the ten-task sample. It writes its calls as
`<function=…><parameter=…>` tags, which the parser now reads, and several
hosts strip the call out of the reply altogether. Asked for that format
(`CUA_CALL_FORMAT=tags`) it hit 29 of 40; Qwen 3.8 scores 39 either way.
`xiaomi/mimo-v2.6-pro-ultraspeed` hit 1 of 40 real-window click targets
(Qwen: 39 of 40) and passed 2 of a ten-task sample (Qwen: 10 of 10). It does
not answer on the 0–1000 grid this prompt asks for, so that is a result
about this harness, not about the model in general.

The short tasks are close to saturated, so they catch regressions but cannot
rank strong agents; the long tier and the click-accuracy set are where there
is room to move.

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
easier than OSWorld's (see [Results](#results)).

## Tests

```bash
cargo test
```

Unit tests cover action parsing, key names, coordinate mapping, screenshot
scaling, audio resampling, the evaluators, the speech request and the
realtime protocol. `tests/stt_stream.rs` runs the streaming client against a
local server that speaks AssemblyAI's v3 protocol (`src/stt_mock.rs`).
`tests/mac_input.rs` is the Mac desktop-control test described above; it is
skipped unless asked for with `--ignored`.

CI (`.github/workflows/ci.yml`) runs on every pull request: the linters, the
Linux tests, and a macOS job that builds, runs the tests and then the
desktop-control test on the runner's real desktop, keeping its event log and
screenshots as the `mac-probe` artifact. Mac runners can take a long time to
become free, so that job is often the last to report.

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

Useful while changing the agent:

- `cua plan shot.png "task"` shows what the model would do first on a saved
  screenshot, without touching the machine.
- `CUA_DEBUG_REPLY=1` prints every raw model reply.
- `cua --out runs/NAME ...` keeps each step's screenshot, the actions marked
  on it, and `trajectory.json` with the model's thought, the action and where
  the step's time went.

## Configuration

| Variable               | Default                                           |
| ---------------------- | ------------------------------------------------- |
| `OPENROUTER_API_KEY`   | required                                          |
| `ASSEMBLYAI_API_KEY`   | required for `voice`                              |
| `CUA_MODEL`            | `qwen/qwen3.8-27b`                                |
| `CUA_PROVIDERS`        | `coreweave`; empty lets OpenRouter choose         |
| `CUA_IGNORE_PROVIDERS` | `cerebras`                                        |
| `CUA_REASONING`        | `none` (`low`, `medium`, `high`)                  |
| `CUA_IMAGE_EDGE`       | `0`: screen size, between 2880 and 3840           |
| `CUA_HISTORY_IMAGES`   | `3`                                               |
| `CUA_HISTORY_PIXELS`   | `1058400` for older screenshots; `0` keeps size   |
| `CUA_EARLY_CALL`       | `1`: ask the model before the screen has settled  |
| `CUA_MAX_ACTIONS`      | `5` actions per reply; `1` turns chaining off     |
| `CUA_CALL_FORMAT`      | unset: calls as JSON; `tags`: one tag a parameter |
| `CUA_CODE`             | unset: no scripts; `ask` or `on` (see above)      |
| `CUA_STT_MODEL`        | `assemblyai-stt-3-7-realtime-agent`               |
| `CUA_STT_URL`          | `wss://streaming.assemblyai.com/v3/ws`            |
| `CUA_TTS_MODEL`        | `assemblyai-tts-1-1`                              |
| `CUA_TTS_VOICE`        | the language's default voice                      |
| `CUA_TTS_URL`          | `https://tts.us.assemblyai.com/v1/speech`         |
