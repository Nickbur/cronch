<p align="center">
  <img src="assets/icon.png" width="88" height="88" alt="Cronch">
</p>

<h1 align="center">Cronch</h1>

<p align="center">
  <strong>Your computer, on schedule.</strong><br>
  A quiet desktop scheduler for Windows and macOS. Run backups, clean-ups and scripts on time — and see exactly what happened.
</p>

<p align="center">
  <img src="https://img.shields.io/badge/platform-Windows%20%7C%20macOS-1B1E23?style=flat-square" alt="Windows and macOS">
  <img src="https://img.shields.io/badge/license-MIT%20%7C%20Apache--2.0-B8860B?style=flat-square" alt="MIT or Apache-2.0">
</p>

<p align="center">
  <img src="docs/screenshots/rules-dark.png" width="900" alt="Cronch rules list and rule inspector">
</p>

<p align="center"><sub>Rules, schedules and run history in one window. No browser, no account.</sub></p>

## Why Cronch

Every computer can schedule things. Windows has Task Scheduler, macOS has launchd, and Unix has cron. They are reliable, and they are built for servers.

Cronch is built for the computer on your desk.

- A short list of jobs you can read at a glance.
- A schedule you choose with buttons, not YAML.
- A history with the output, exit code and duration of every run.
- A tray icon, so the window is there when you need it and gone when you don't.

No account. No cloud. No dashboard to check. Cronch is free and open source, under MIT or Apache-2.0.

## A closer look

### Every run leaves a trail

<p align="center"><img src="docs/screenshots/runs-dark.png" width="900" alt="Run history with stdout and stderr for a failed run"></p>

The Runs tab keeps the last 200 runs for a rule. Pick one to see its output, exit code, duration and what triggered it. Long output is clipped on screen, but **Copy** keeps the whole thing.

### One history for every rule

<p align="center"><img src="docs/screenshots/history-dark.png" width="900" alt="Global history across all rules"></p>

When something breaks at 2 a.m., you don't have to remember which rule it was. History lists runs from every rule, newest first, with the same output view.

### Adding a rule takes a minute

<p align="center"><img src="docs/screenshots/editor-dark.png" width="900" alt="Rule editor with schedule, shell and options"></p>

Give it a name and a command, choose a shell, pick a schedule. Timeout, environment, working directory, catch-up and overlap are there when you need them — and out of the way when you don't.

### Light or dark, your call

<p align="center"><img src="docs/screenshots/rules-light.png" width="820" alt="Cronch in light mode"></p>

Cronch follows your system theme by default. You can pin light or dark in Settings.

## What it does

- **Any command** — PowerShell, Command Prompt, bash, zsh, WSL, Git Bash, or a program run directly.
- **Any schedule that fits** — every N seconds, minutes, hours or days; a standard cron expression; or one specific future time.
- **Catch-up** — if the computer was asleep or off when a job was due, run it once when Cronch is back (or skip it).
- **Overlap control** — skip, queue or run in parallel when the previous run is still going.
- **Timeouts** — stop a stuck job after a limit you set.
- **Environment and working directory** — per-rule `KEY=VALUE` variables and a folder to run in.
- **Run now** — fire a rule by hand without changing its schedule.
- **Readable history** — status, exit code, duration, trigger, stdout and stderr, with a retention period you choose.
- **Import and export** — every rule as a JSON file.
- **Tray-first** — close to the tray, launch at login, one instance.
- **Light, dark or system theme** — plus a searchable rules list.

## How it works

1. **Add a rule.** A name, a command, and the shell to run it in.
2. **Choose when.** Every few minutes, on a cron expression, or once at a specific time.
3. **Leave it.** Cronch starts with your computer, runs in the tray, and records every run.

If a job was due while the computer was asleep, catch-up runs it once when Cronch is running again. If Cronch is quit, jobs don't run — it is a desktop app, not a system service, and that is on purpose.

## Private by default

- Rules, settings and history live in a single SQLite database in your user data folder.
- No account, no cloud, no telemetry, no analytics.
- The only network traffic is what your own commands make.
- Cronch runs commands with your user permissions and does not ask for administrator rights. Only add commands you trust.

## Install

The install guide and downloads live at **[docs.burakov.net/cronch](https://docs.burakov.net/cronch)**. Binary releases are published there as they ship.

Prefer to build it yourself? See [BUILD.md](BUILD.md). You need **Rust 1.100 or newer**:

```bash
git clone https://github.com/Nickbur/cronch.git
cd cronch
cargo build --release
```

> Windows may show a SmartScreen warning for unsigned builds, and macOS may block the first launch of an unsigned app. That is expected until the binaries are signed and notarized; the install guide walks through it. An app that runs commands and starts at login looks a lot like malware to an operating system, so this is not a sign that something is wrong.

## FAQ

**Does Cronch need to be running?**

Yes. It lives in the system tray and starts at login so your schedules keep running. Closing the window hides it; quit from the tray menu or Settings.

**Can I use cron expressions?**

Yes — standard 5-field expressions, or 6 fields with a leading seconds field.

**What happens if my computer is asleep?**

The next time Cronch is running, catch-up runs the missed job once (if enabled). Without catch-up, the occurrence is skipped.

**Where is my data?**

`%APPDATA%\burakov\Cronch\data` on Windows, `~/Library/Application Support/net.burakov.Cronch` on macOS.

**Is there a Linux version?**

Not currently. Cronch targets Windows and macOS.

**Can it run headless or as a service?**

No. Cronch is a tray app by design.

## Under the hood

Cronch is a native Rust application — no Electron, no bundled browser.

- UI: [GPUI Kit](https://crates.io/crates/gpui-kit) 0.13 (GPUI Component)
- Storage: SQLite via `rusqlite`
- Scheduling: `croner` + `chrono`
- Tray: `tray-icon`
- Autostart: `auto-launch`
- Async runtime: Tokio

The engine runs on its own thread, writes every run to SQLite, and the UI refreshes once a second. The whole app compiles to a single executable of about 13 MB.

## Contributing

Issues and pull requests are welcome. Before sending a change, run:

```bash
cargo fmt --all --check
cargo clippy --all-targets -- -D warnings
cargo test
```

`npm run build` runs those plus a release build. See [BUILD.md](BUILD.md) for the toolchain and packaging notes.

## License

Cronch is dual-licensed under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option.

<p align="center">
  <sub>Made by <a href="https://burakov.net">burakov</a> · <a href="https://docs.burakov.net/cronch">User guide</a> · <a href="https://github.com/Nickbur/cronch/issues">Issues</a></sub>
</p>
