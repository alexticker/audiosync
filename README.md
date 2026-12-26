<p align="center">
  <img src="assets/audiosync.png" width="96" height="96" alt="AudioSync" />
</p>

<h1 align="center">AudioSync</h1>

<p align="center">
  原生 Windows 11 扬声器与麦克风自动联动托盘工具，基于 Rust 与 <code>fluent-tray</code> 构建。
</p>

---

## 主要功能

- **零轮询自动联动**：通过 Windows Core Audio `IMMNotificationClient` 监听默认输出设备切换，自动匹配同名硬件的麦克风并切换默认输入设备（支持无线耳机/声霸延迟唤醒二次重试）。
- **同步默认通讯设备**：可选在切换默认输出/输入时一并同步「默认通讯设备」，避免语音软件串设备。
- **原生 WinUI 3 亚克力托盘菜单**：基于 [`fluent-tray`](crates/fluent-tray)（`DesktopAcrylic` + `ThemeShadow`），完美适配 Windows 11 任务栏与 `^` 溢出托盘、系统深浅色与强调色，支持：
  - 实时显示当前输出 / 输入设备
  - **启用 / 禁用**自动联动（中键托盘图标亦可快速切换）
  - **同步默认通讯设备**开关
  - **开机启动**开关（`HKCU\...\Run`）
  - 一键立即同步 & 打开 Windows 声音设置
- **自适应高清图标**：内置 Fluent 2 彩色应用图标与 4× 超采样自适应单色任务栏托盘图标（自动跟随系统任务栏深浅色、DPI 以及启用/禁用状态）。

## 从源码构建

需要 Windows、Rust 1.88+（MSVC 工具链）与 Windows SDK：

```powershell
cargo build -p audiosync --release --locked
cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
```

编译产物位于 `target\release\audiosync.exe`。

## 配置文件

设置自动保存至 `%APPDATA%\AudioSync\config.json`。

## 许可证

[MIT](LICENSE)
