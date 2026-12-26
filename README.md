<p align="center">
  <img src="assets/audiosync.png" width="96" height="96" alt="AudioSync" />
</p>

<h1 align="center">AudioSync</h1>

<p align="center">
  Keep your default Windows microphone matched to the speaker you select.
</p>

<p align="center">
  <strong>English</strong> · <a href="README.zh-CN.md">简体中文</a>
</p>

<p align="center">
  <a href="https://github.com/alexticker/audiosync/releases/latest">Download</a> ·
  <a href="https://github.com/alexticker/audiosync/releases/latest/download/audiosync-x64.exe">Windows x64</a> ·
  <a href="https://github.com/alexticker/audiosync/releases/latest/download/audiosync-arm64.exe">Windows ARM64</a>
</p>

---

- Switches the default microphone automatically when you select a speaker on the same hardware device; leaves the microphone unchanged for output-only devices (such as monitors).
- Optionally syncs Default Communications devices so voice apps stay in sync too.
- System tray menu for toggling sync, communications sync, launch at sign-in, manual match, and Sound Settings (middle-click to toggle, hover to inspect active devices).
- Config is stored at `%APPDATA%\AudioSync\config.json`.

## Build

Requires Windows, Rust 1.88+ (MSVC), and the Windows SDK:

```powershell
cargo build -p audiosync --release --locked
cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
```

Output binary: `target\release\audiosync.exe`.

## License

[MIT](LICENSE)
