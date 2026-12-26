<p align="center">
  <img src="assets/audiosync.png" width="96" height="96" alt="AudioSync" />
</p>

<h1 align="center">AudioSync</h1>

<p align="center">
  Windows 11 扬声器与麦克风自动同步小工具：切换扬声器时，自动把默认麦克风切到同一设备。
</p>

<p align="center">
  <a href="README.md">English</a> · <strong>简体中文</strong>
</p>

<p align="center">
  <a href="#工作原理">工作原理</a> ·
  <a href="#功能">功能</a> ·
  <a href="#从源码构建">构建</a>
</p>

---

## 工作原理

Windows 的默认播放设备（扬声器）和默认录制设备（麦克风）是分开切换的——例如从无线耳机切到带麦克风的声霸时，麦克风往往还停留在耳机上。

AudioSync 在后台监听 Windows Core Audio 的设备切换事件（无需轮询）：

- 切换默认输出设备时，自动查找同一硬件设备下的活跃麦克风，并将其设为默认输入设备。
- 如果切到只有扬声器、没有麦克风的设备（例如显示器音箱或光纤输出），则保持当前麦克风不变。
- 对无线耳机或 USB 音频设备麦克风晚于扬声器就绪的情况，会自动延迟复查一次。

## 功能

- **扬声器与麦克风自动联动**：在系统设置或右下角快捷面板切换输出设备时，自动同步同名硬件的麦克风。
- **同步默认通讯设备**：可选一并同步「默认通讯设备」，避免微信、QQ、Discord、Teams 等语音软件串到旧设备。
- **原生 Windows 11 托盘体验**：自适应任务栏深浅色、高分屏 DPI 与启停状态的单色托盘图标；点击呼出原生亚克力托盘菜单，支持开关自动同步、同步通讯设备与开机启动；中键托盘图标可快速启停，悬停即可查看当前输出与输入设备。
- **轻量单文件**：纯 Rust 原生编译，常驻占用低。

配置文件保存在 `%APPDATA%\AudioSync\config.json`。

## 从源码构建

需要 Windows、Rust 1.88+（MSVC 工具链）、Visual Studio C++ 构建工具和 Windows SDK：

```powershell
cargo build -p audiosync --release --locked
cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
```

编译产物位于 `target\release\audiosync.exe`。

## 许可证

[MIT](LICENSE)
