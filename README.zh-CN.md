<p align="center">
  <img src="assets/audiosync.png" width="96" height="96" alt="AudioSync" />
</p>

<h1 align="center">AudioSync</h1>

<p align="center">
  切换 Windows 默认扬声器时，自动将默认麦克风切到同一设备。
</p>

<p align="center">
  <a href="README.md">English</a> · <strong>简体中文</strong>
</p>

<p align="center">
  <a href="https://github.com/alexticker/audiosync/releases/latest">下载</a> ·
  <a href="https://github.com/alexticker/audiosync/releases/latest/download/audiosync-x64.exe">Windows x64</a> ·
  <a href="https://github.com/alexticker/audiosync/releases/latest/download/audiosync-arm64.exe">Windows ARM64</a>
</p>

---

- 切换默认输出设备时，自动匹配同一硬件的活跃麦克风；切到无麦克风设备（如显示器）时保持当前麦克风不变。
- 可选同步默认通话设备，避免语音软件串设备。
- 托盘菜单支持开关自动匹配、同步通话设备、开机启动、立即匹配与声音设置（中键快速启停，悬停查看当前设备）。
- 配置文件位于 `%APPDATA%\AudioSync\config.json`。

## 构建

需要 Windows、Rust 1.88+（MSVC）与 Windows SDK：

```powershell
cargo build -p audiosync --release --locked
cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
```

编译产物位于 `target\release\audiosync.exe`。

## 许可证

[MIT](LICENSE)
