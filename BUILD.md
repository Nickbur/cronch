# Building Cronch from source

Cronch is pure Rust, so building it is the same on Windows and macOS: install
the Rust toolchain and a system linker, get the source, run one `cargo`
command. The result is a single executable, `cronch.exe` on Windows and
`cronch` on macOS, that runs the app with its icon in the system tray on
Windows and the menu bar on macOS.

Nothing needs configuring. SQLite is compiled in, so there is no database to
install, and the app keeps its data per user: the database `cronch.db` and, in
release builds, the log `cronch.log` (`%APPDATA%\burakov\Cronch\data` on
Windows, `~/Library/Application Support/net.burakov.Cronch` on macOS). The log
rotates at 1 MB and the previous file is kept as `cronch.log.1`.

Debug builds (`cargo run`, `npm run serve`) run as a separate app, Cronch-Dev.
It has its own data folder (`%APPDATA%\burakov\Cronch-Dev\data` on Windows,
`~/Library/Application Support/net.burakov.Cronch-Dev` on macOS), its own
single-instance lock and logs printed to the terminal, and launch at login is
never turned on automatically. A debug build can therefore run next to an
installed Cronch without touching its rules or login item.

The first build compiles the whole dependency tree (GPUI, Tokio and the rest),
so it is slow. Later builds only recompile what changed.

---

## Get the source (both platforms)

Clone the repository:

```bash
git clone https://github.com/Nickbur/cronch.git
cd cronch
```

Or download the source archive, unzip it, and `cd` into the folder that
contains `Cargo.toml`.

---

## Development commands (optional)

`package.json` lists the everyday commands. It is only a command list; the
project itself is pure Rust, and plain `cargo` commands build it without
Node.js. The npm commands need Node.js 24.16 or newer (`engines` in
`package.json`, enforced by `.npmrc`) and a one-time `npm install`, which
installs Prettier, Vitest and Husky:

```bash
npm install              # once per clone; also activates the Git hooks
npm run serve            # build and run the app (cargo run)
npm run fix              # Prettier, cargo fmt, cargo clippy --fix
npm run build            # the full check, listed below
npm run re-install-deps  # clean rebuild (cargo clean && cargo build)
npm run license-check    # regenerate THIRD-PARTY-NOTICES (cargo-about)
```

`npm run build` runs these steps in order and stops at the first failure:

1. `prettier --check .`
2. `node scripts/unslop-check.mjs`, the copy check
3. `cargo fmt --all --check`
4. `cargo clippy --all-targets -- -D warnings`
5. `cargo deny check licenses bans sources`, the dependency policy in `deny.toml`
6. `vitest run`, the tests of the build scripts (copy check, coverage check, release manifests)
7. `cargo llvm-cov`, every Rust test with coverage, then `node scripts/coverage-check.mjs`: the build fails below 80%
   of the lines or regions of all the code, or below 90% of the scheduling engine (`scheduler.rs`, `executor.rs`,
   `model.rs`, `storage.rs`), the rule form (`ui/editor.rs`, `ui/format.rs`, `ui/state.rs`) or `window_frame.rs`
8. `cargo build --release`

Steps 5, 7 and `license-check` need cargo tools, installed once:

```bash
cargo install cargo-deny --locked
cargo install cargo-llvm-cov --locked
rustup component add llvm-tools-preview
cargo install cargo-about --locked --features cli
```

The window has tests of its own (`src/ui/window_tests/`): GPUI's test platform opens the real window off screen over a
database of its own, with the scheduler running, and they press its buttons where they are drawn.

`deny.toml` allows only permissive licences (plus MPL-2.0 for crates used
unmodified): a dependency under any other licence fails the build. After a
dependency change, run `npm run license-check` and commit the new
`THIRD-PARTY-NOTICES`: it holds the licence texts of every crate compiled
into Cronch, ships in every package and is linked from Settings. `about.toml`
must accept the same licences as `deny.toml`.

The copy check fails the build on characters people don't type on a keyboard
(em dashes, curly quotes, emoji) in the source, `README.md`, `BUILD.md` and
`Cargo.toml`, and on marker words in the text users read. Fix the lines it
reports.

The Git hooks in `.husky/` reject accidental files, run `rustfmt` and Prettier
on staged files, and enforce Conventional Commit messages. `npm install`
activates them, because the `prepare` script runs Husky.

---

## Windows

### 1. Install the C++ build tools (the linker)

Rust on Windows uses the MSVC toolchain, which needs Microsoft's linker and the
Windows SDK. Install the Visual Studio 2022 Build Tools with the "Desktop
development with C++" workload. Download them from
<https://visualstudio.microsoft.com/downloads/> (under "Tools for Visual
Studio", "Build Tools for Visual Studio 2022"), or install from a terminal:

```powershell
winget install --id Microsoft.VisualStudio.2022.BuildTools -e
```

In the installer, tick "Desktop development with C++" and install. That
provides `link.exe`, the MSVC compiler and the Windows SDK. If Visual Studio
2022 with the C++ workload is already installed, skip this step.

### 2. Install Rust

Run rustup (`rustup-init.exe`) from <https://rustup.rs>, or:

```powershell
winget install --id Rustlang.Rustup -e
```

Accept the defaults (the `stable-msvc` toolchain). Cronch uses the Rust 2024
edition and the GPUI Kit 0.13 UI stack, so it needs Rust 1.100 or newer.
rustup installs the latest stable, which is enough.

Close and reopen your terminal, then check the install:

```powershell
rustc --version
cargo --version
```

### 3. Build

From the project folder (the one with `Cargo.toml`), build the optimized
release version:

```powershell
cargo build --release
```

To build and run in one step while trying it out:

```powershell
cargo run --release
```

### 4. Run it

The compiled binary is at:

```
target\release\cronch.exe
```

Double-click it in File Explorer, or run it from the terminal:

```powershell
.\target\release\cronch.exe
```

A window opens and the Cronch icon (a green loop arrow) appears in the system
tray, bottom right near the clock. You may need to click the ^ arrow to see
hidden icons. Closing the window hides Cronch to the tray, and you quit it from
the tray menu. Starting it again while it runs brings the window back.

### Windows notes

- An unsigned app that runs commands on a schedule and starts at login looks a
    lot like malware to Windows. SmartScreen may show "Windows protected your
    PC": click "More info", then "Run anyway". To avoid the warning on machines
    you distribute to, sign the binary with a code-signing certificate.
- On first run, a release build turns on launch at login (a registry entry
    under `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`). Turn it off in
    Settings inside the app. A debug build does not turn it on by itself.
- `cargo build` without `--release` compiles faster, produces
    `target\debug\cronch.exe` and prints logs to the console, which helps when
    something misbehaves. It runs as Cronch-Dev (see above). A release build has
    no console; its log is `%APPDATA%\burakov\Cronch\data\cronch.log`.

---

## macOS

The same steps, with Apple's toolchain instead of MSVC.

### 1. Install the Xcode Command Line Tools (the linker)

They provide `clang` and the system linker Rust needs:

```bash
xcode-select --install
```

Click through the prompt. The full Xcode app is not needed.

### 2. Install Rust

Install rustup from <https://rustup.rs>:

```bash
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
```

Choose the default installation, then load it into the current shell and check
the install:

```bash
source "$HOME/.cargo/env"
rustc --version
cargo --version
```

As on Windows, Rust 1.100 or newer is required (2024 edition, GPUI Kit
stack). The latest stable works.

### 3. Build

From the project folder:

```bash
cargo build --release
```

Or build and run at once:

```bash
cargo run --release
```

### 4. Run it

The compiled binary is at:

```
target/release/cronch
```

Run it from the terminal:

```bash
./target/release/cronch
```

The window opens and the Cronch icon (a green loop arrow) appears in the menu
bar at the top right. Closing the window hides Cronch, and you quit it from the
menu bar icon. Running the binary again, or clicking its Dock icon, while it
runs brings the window back.

### macOS notes

- A binary you build and run locally from the terminal is not quarantined, so
    Gatekeeper does not block it. Quarantine applies to apps downloaded from the
    internet, which show "cannot be opened because the developer cannot be
    verified". Clear that with right-click, then "Open", or with
    `xattr -dr com.apple.quarantine <path>`. To ship to other Macs without
    friction, sign and notarize the app.
- On first run, a release build installs a LaunchAgent so Cronch starts at
    login. Turn it off in Settings inside the app. A debug build does not turn
    it on by itself.
- A release build writes its log to
    `~/Library/Application Support/net.burakov.Cronch/cronch.log`.
- Notifications come from `Cronch.app` only. A binary run from the terminal
    shows none, and its log says so. To try them, make the app as described in
    "Packages and releases".
- `cargo build` produces a Unix executable, not a double-clickable `.app`
    bundle. That is enough to run Cronch. For a `.app` or `.dmg`, see
    "Packages and releases" below.

---

## Run the tests (optional)

To check the build:

```bash
cargo test
```

All tests should pass. They include end-to-end tests that run scheduled
commands and record the results, and the window's off-screen tests. One area
on its own: `cargo test scheduler::` or `cargo test ui::window_tests::rules`.

## Packages and releases

`cargo build --release` gives you a runnable binary, which is enough to use
Cronch yourself. The installers people download are made with
[cargo-packager](https://github.com/crabnebula-dev/cargo-packager) 0.11.8,
configured in `[package.metadata.packager]` of `Cargo.toml`:

```bash
cargo install cargo-packager --version 0.11.8 --locked
cargo build --release
cargo packager --release --formats nsis      # Windows
cargo packager --release --formats app,dmg   # macOS
```

The packages land in `target/packages`. Build first: packaging only wraps the
binary that is already there, so it never replaces one that was signed. Every
package, and the portable ZIP, carries `THIRD-PARTY-NOTICES` next to the
binary (`resources` in `Cargo.toml`).

- **Windows:** a per-user installer, made from `packaging/windows/installer.nsi`
    (cargo-packager's template with Cronch's changes, each marked `Cronch:`).
    It installs into `%LOCALAPPDATA%\Programs\Cronch` without administrator
    rights, asks a running Cronch to quit with `cronch --quit` and waits for
    its process to end before it replaces files, and its uninstaller removes
    the launch-at-login entry and the notification registration. Microsoft's
    C++ runtime is inside the program (`.cargo/config.toml`), so Cronch starts
    on a Windows that has none. A new cargo-packager version means comparing
    its template with this one.
- **macOS:** `Cronch.app` and a `.dmg`, signed with a Developer ID Application
    certificate and notarized. Packaging for macOS needs that certificate,
    `APPLE_CERTIFICATE` and `APPLE_CERTIFICATE_PASSWORD`, plus an App Store
    Connect API key for notarization (`APPLE_API_KEY`, `APPLE_API_ISSUER`,
    `APPLE_API_KEY_PATH`). cargo-packager notarizes the app but only signs the
    `.dmg`, and Gatekeeper rejects a signed disk image that isn't notarized, so
    notarize and staple the `.dmg` afterwards:
    `xcrun notarytool submit <dmg> --key "$APPLE_API_KEY_PATH" --key-id "$APPLE_API_KEY" --issuer "$APPLE_API_ISSUER" --wait`,
    then `xcrun stapler staple <dmg>`. The release workflow does both.

### Releases

Releases are built by GitHub Actions, not on a developer machine:

1. Set the version in `Cargo.toml` (and `package.json`), commit, and push a tag
    `vX.Y.Z` with the same number.
2. `release.yml` builds the Windows installer and a portable ZIP, a signed and
    notarized disk image for Apple Silicon and one for Intel, and update
    archives signed with Cronch's update key. `scripts/release.mjs` adds
    `latest.json` for the in-app updater and `SHA256SUMS.txt`. Everything goes
    into a draft GitHub release.
3. Publishing the draft runs `packages.yml`, which puts the version into the
    Scoop bucket, the Homebrew tap and winget.

Windows signing goes through [SignPath](https://signpath.org) (free for open
source): every signing request waits for an approval in SignPath. Without its
token the Windows installer is released unsigned. The secrets live in the
repository's `release` environment.

`ci.yml` runs `npm run build` on Windows and macOS for every push and pull
request.

---

## Troubleshooting

- On Windows, `error: linker 'link.exe' not found` means the C++ build tools
    are missing, or the C++ workload was not selected. Redo the Windows section,
    step 1, and make sure "Desktop development with C++" is ticked.
- On Windows, linker errors from Git Bash or MSYS usually come from Git Bash's
    own `/usr/bin/link.exe`, which can shadow MSVC's linker. Build from
    PowerShell or the Developer Command Prompt instead.
- On macOS, `xcrun: error: invalid active developer path` means the Command
    Line Tools are not installed. Run `xcode-select --install`.
- A first build that looks stuck is not. Compiling the GUI stack from scratch is
    slow, and later builds are incremental.
