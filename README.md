<p align="center">
  <img src="assets/audiosync.png" width="96" height="96" alt="AudioSync" />
</p>

<h1 align="center">AudioSync</h1>

<p align="center">
  Automatically switches your default Windows microphone to match the speaker you pick.
</p>

<p align="center">
  <strong>English</strong> · <a href="README.zh-CN.md">简体中文</a>
</p>

<p align="center">
  <a href="#how-it-works">How It Works</a> ·
  <a href="#features">Features</a> ·
  <a href="#build">Build</a>
</p>

---

## How It Works

Windows keeps playback (speaker) and recording (microphone) defaults independent: switching from a wireless headset to a soundbar with a built-in mic leaves the microphone stuck on the headset.

AudioSync listens to Windows Core Audio endpoint change notifications in the background with zero polling:

- When you switch your default output device, AudioSync looks for an active microphone on the same hardware adapter and sets it as the default input device.
- When you switch to an output-only device (such as a monitor or S/PDIF output), your current microphone is left untouched.
- If a wireless or USB device brings its microphone online slightly after its speaker, AudioSync retries once automatically.

## Features

- **Automatic speaker-to-mic sync** — Switches the default microphone whenever you change speakers from Windows Settings or the Quick Settings volume flyout.
- **Communications device sync** — Optionally keeps Windows' Default Communications playback and recording devices aligned as well, preventing voice apps from routing to the previous device.
- **Native Windows 11 system tray** — Adaptive monochrome tray icon (Light/Dark taskbar, per-monitor DPI, enabled/disabled state) with a native Windows 11 acrylic context menu for toggling sync, communications sync, and launch at sign-in. Middle-click the tray icon to quickly enable or disable sync; hover to see the current output and input devices.
- **Lightweight & standalone** — Single-file Rust executable with low memory usage and no background polling.

Settings are saved automatically to `%APPDATA%\AudioSync\config.json`.

## Build

Requires Windows, Rust 1.88+ (MSVC toolchain), Visual Studio C++ Build Tools, and the Windows SDK:

```powershell
cargo build -p audiosync --release --locked
cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
```

The executable is written to `target\release\audiosync.exe`.

## License

[MIT](LICENSE)
