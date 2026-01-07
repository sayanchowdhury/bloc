# bloc

bloc is a terminal-first pomodoro logger built in Rust. I designed it to feel simple, fast, and focused, the way I like my CLI tools: minimal screens, clear prompts, and zero fluff.

## Features

- Interactive pomodoro timer with 25/45/custom durations.
- Quick log capture after a session.
- `log-last` command to log a finished slot you forgot to start.
- Optional Taskwarrior annotations for referenced tasks.
- Daily view, full log editor, and markdown export.

## Install

Build from source:

```sh
cargo build --release
```

Binary location:

```sh
./target/release/bloc
```

## Usage

Launch the interactive menu:

```sh
./target/release/bloc
```

Log a completed slot without running the timer:

```sh
./target/release/bloc log-last
```

## Logging format

When the editor opens, you can link Taskwarrior tasks using bullet points:

```
- [123] fix auth flow
- task:456 review PR
- #789 update docs
```

Lines starting with `#` are ignored.

## Edit logs

The log editor format is:

```
[HH:MM] [DURATIONm] [TASK_ID] Task description
```

Notes:
- `DURATIONm` and `TASK_ID` are optional.
- Separate entries with `---` on its own line.

## Data files

- `pomodoro_log.json` stores all logs locally.
- `pomodoro_log.md` is created by the export command.

## Taskwarrior integration

If `task` is on your PATH, bloc will annotate tasks found in your log with a timestamped pomodoro note.

## Build and run (debug)

```sh
cargo build
./target/debug/bloc
```
