<p align="center">
  <img src="assets/icon.png" width="88" height="88" alt="Cronch">
</p>

<h1 align="center">Cronch</h1>

<p align="center">
  A desktop task scheduler that lives in the system tray on Windows and the menu bar on macOS.<br>
  It runs your commands on an interval, a cron expression or once, and keeps the output of every run.
</p>

<p align="center">
  <img src="https://img.shields.io/badge/platform-Windows%20%7C%20macOS-15191B?style=flat-square" alt="Windows and macOS">
  <img src="https://img.shields.io/badge/license-MIT%20%7C%20Apache--2.0-08705C?style=flat-square" alt="MIT or Apache-2.0">
</p>

<p align="center">
  <img src="docs/screenshots/rules-dark.png" width="900" alt="Cronch: the rules list on the left, the selected rule with its command, schedule and last run on the right">
</p>

A rule is a name, a command and a schedule. Cronch starts with the computer, sits in the tray (the menu bar on a Mac) and
runs your rules from there. It is free and open source, and it has no account and no cloud.

## Why I made it

Every computer can schedule things. Windows has Task Scheduler, macOS has launchd, Unix has cron. They are reliable, and
they are built for administrators: an XML task, a plist file, a line in a crontab. None of them shows at a glance what is
scheduled, what ran last night and why it failed.

I kept wanting to run a small script every morning or a backup every night, and scheduling it took more effort than writing
it. So I built the tool I wanted: one window with my rules, the next and last run of each, and the output of every run.

## What it does

- Runs any command in a shell it finds on your computer: Command Prompt, Windows PowerShell, PowerShell 7, Git Bash or WSL
  on Windows; zsh, bash, sh or fish on macOS. A rule can also use a custom shell or start a program directly, with no shell.
- Schedules a rule every N seconds, minutes, hours or days, on a standard cron expression (5 fields, or 6 with seconds) or
  once at a set time.
- Catches up after sleep: if a run was due while the computer slept or Cronch was closed, it runs once when Cronch is back,
  however many times it was missed. Per rule, you can skip missed runs instead.
- Handles overlap per rule: skip the new run, queue it, or run both.
- Stops a run that takes longer than its timeout, together with the processes it started.
- Gives each rule its own environment variables and working directory, on top of your login environment, so a command finds
  the same tools it finds in your terminal.
- Runs a rule by hand with Run now, without touching its schedule.
- Keeps run history for as many days as you set, or forever.
- Notifies you when a rule starts failing and when it works again, after every run, or never, as each rule says. A red dot
  on its icon in the tray or menu bar shows that a rule is failing.
- Exports every rule to a JSON file and imports it on another computer. An import never overwrites a rule: one that already
  exists comes in as a copy.
- Starts at login, hides to the tray or menu bar when you close the window, and runs as a single instance.

### Run output

<p align="center">
  <img src="docs/screenshots/runs-dark.png" width="900" alt="The Runs tab of a rule: a list of runs and the stderr of a failed one">
</p>

The Runs tab lists the last 200 runs of a rule. Pick one to see its stdout and stderr, exit code, duration and what started
it: the schedule, a catch-up or you. The window shows the first 64 KB of a stream; Copy takes the whole of it.

### History across rules

<p align="center">
  <img src="docs/screenshots/history-dark.png" width="900" alt="History: runs from every rule, newest first, with the output of the selected run">
</p>

History lists the runs of every rule, newest first. When something broke overnight, you start from the failure and open its
rule from there.

### The rule editor

<p align="center">
  <img src="docs/screenshots/editor-dark.png" width="900" alt="The rule editor: name, command, schedule type, cron expression and shell">
</p>

The shell list shows only the shells found on your computer. Timeout, environment variables, working directory, catch-up
and overlap sit under Advanced.

### Light theme

<p align="center">
  <img src="docs/screenshots/rules-light-macos.png" width="820" alt="Cronch on macOS in the light theme">
</p>

Cronch follows the system theme, and Settings can pin it to light or dark. This shot is from a Mac; the ones above are from
Windows.

## How it runs

Cronch is a desktop app, not a system service: rules run while it is running. That is why it starts at login and why closing
the window only hides it. Quit it from its icon's menu in the tray or menu bar, or from Settings.

A run more than 5 minutes late counts as missed. With catch-up on, a rule runs once to make up for it; with catch-up off,
the missed time is recorded as skipped and a one-time rule expires.

## What it doesn't do

Cronch doesn't run headless or as a Windows service. If you need jobs to run with nobody logged in, the operating system's
scheduler is the right tool. Linux is not supported.

## Your data

- Cronch has no account, no telemetry and no analytics. It goes online only to ask GitHub for a newer version, and only
  after you press Check now or switch on the daily check. All other traffic is what your commands send.
- An update installs only when you press the button, and only after the download was checked against Cronch's signing key.
- Commands run with your user permissions. Cronch never asks for administrator rights. Add only commands you trust.
- Rules, settings and run history live in one SQLite database in your user data folder: `%APPDATA%\burakov\Cronch\data` on
  Windows, `~/Library/Application Support/net.burakov.Cronch` on macOS.
- `cronch.log` in the same folder is rotated at 1 MB. Each run's own output is in the Runs tab and in History.

## Install

Each release on the [Releases page](https://github.com/Nickbur/cronch/releases) has:

- `Cronch-win-x64.exe`, an installer that puts Cronch into `%LOCALAPPDATA%\Programs\Cronch` for your account, without
  administrator rights. Uninstall it from Settings > Apps like any other app.
- `Cronch-win-x64-portable.zip`, the same files without an installer.
- `Cronch-mac-arm64.dmg` for Apple Silicon and `Cronch-mac-x64.dmg` for Intel Macs, signed and notarized.
- `SHA256SUMS.txt` with the checksum of every file.

Package managers get each release too:

```bash
winget install burakov.Cronch
scoop bucket add burakov https://github.com/Nickbur/scoop-bucket && scoop install cronch
brew install --cask nickbur/tap/cronch
```

Until the first release is published, build Cronch yourself: the commands are under [Development](#development).

Windows may show "Windows protected your PC" for an installer that isn't signed: click "More info", then "Run anyway". The
checksum tells you that the file is the one published here. The
[troubleshooting page](https://docs.burakov.net/cronch/troubleshooting) has the steps.

## Development

Cronch is a native Rust application: [GPUI Kit](https://crates.io/crates/gpui-kit) 0.13 for the interface, SQLite through
`rusqlite` for storage, `croner` and `chrono` for schedules, `tray-icon` for the icon in the tray and menu bar,
`auto-launch` for login items and Tokio for running commands. The scheduling engine runs on its own thread and writes every
run to SQLite; the window reads it back once a second. It needs Rust 1.100 or newer; [BUILD.md](BUILD.md) has the toolchain
and the packaging.

```bash
git clone https://github.com/Nickbur/cronch.git
cd cronch
cargo run --release
```

Issues and pull requests are welcome; [CONTRIBUTING.md](CONTRIBUTING.md) says how, and [SECURITY.md](SECURITY.md) how to
report a security issue. Before you send a change, run `npm install` once and then `npm run build`: it checks the
formatting, the wording, Clippy's warnings and the licenses of the dependencies, runs the tests, and builds a release
binary. A debug build (`cargo run`) is a separate app, Cronch-Dev, with its own data folder, so it never touches an
installed Cronch.

## Code signing policy

Free code signing provided by [SignPath.io](https://about.signpath.io), certificate by
[SignPath Foundation](https://signpath.org).

- Committers and reviewers: [Mykola Burakov](https://github.com/Nickbur)
- Approvers: [Mykola Burakov](https://github.com/Nickbur)

SignPath signs the Windows program `cronch.exe` and its installer `Cronch-win-x64.exe`, built from the source code of
this repository by [`release.yml`](.github/workflows/release.yml) on GitHub's servers. I approve each signing request by
hand. A release signed this way says so on its release page.

Privacy: Cronch has no telemetry. What it sends over the network, and when, is listed under [Your data](#your-data).

## License

Cronch is dual-licensed under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option.

Every package carries [`THIRD-PARTY-NOTICES`](THIRD-PARTY-NOTICES): the Rust crates compiled into Cronch. About links to it.

<p align="center">
  <sub>Made by <a href="https://burakov.net">burakov</a> / <a href="https://docs.burakov.net/cronch">User guide</a> / <a href="https://github.com/Nickbur/cronch/issues">Issues</a></sub>
</p>
