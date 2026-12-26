//! Native Win32 STA host window coordinating Core Audio events, the adaptive taskbar tray icon,
//! and the WinUI 3 `DesktopAcrylic` `fluent-tray` context menu.

use crate::audio::{
    AudioController, SyncOutcome, WM_AUDIO_CAPTURE_CHANGED, WM_AUDIO_DEVICE_ACTIVE,
    WM_AUDIO_RENDER_CHANGED,
};
use crate::autostart;
use crate::config::AppConfig;
use crate::tray::{TrayIcon, WM_AUDIOSYNC_TRAY, monitor_dpi, system_taskbar_light_theme};
use fluent_tray::{ContextMenu, Menu, MenuItem, ShowOptions, Theme};
use std::cell::{Cell, RefCell};
use std::mem::size_of;
use std::rc::Rc;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTOPRIMARY, MONITORINFO,
    MonitorFromPoint, MonitorFromRect,
};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{GetCurrentProcess, SetProcessWorkingSetSize};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Shell::{NIN_SELECT, ShellExecuteW};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GA_ROOT, GWLP_USERDATA,
    GetAncestor, GetClassNameW, GetCursorPos, GetForegroundWindow, GetMessageW, GetWindowLongPtrW,
    KillTimer, MSG, PostMessageW, PostQuitMessage, RegisterClassExW, RegisterWindowMessageW,
    SW_SHOWNORMAL, SetTimer, SetWindowLongPtrW, TranslateMessage, WM_APP, WM_CONTEXTMENU,
    WM_DESTROY, WM_DPICHANGED, WM_MBUTTONUP, WM_NCCREATE, WM_SETTINGCHANGE, WM_TIMER, WNDCLASSEXW,
    WS_POPUP, WindowFromPoint,
};
use windows_core::{PCWSTR, w};

pub const HOST_CLASS_NAME: PCWSTR = w!("AudioSyncHostClass");
pub const WAKE_MESSAGE_NAME: PCWSTR = w!("AudioSyncWakeSingleInstance");

const NIN_KEYSELECT: u32 = NIN_SELECT | 1;
const WM_TRAY_ACTION: u32 = WM_APP + 30;
const TIMER_DEBOUNCE: usize = 1;
const TIMER_RETRY: usize = 2;
const TIMER_MENU_IDLE: usize = 3;
const MENU_IDLE: Duration = Duration::from_secs(3);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(usize)]
enum MenuAction {
    ToggleEnabled = 0,
    ToggleSyncComms = 1,
    ToggleAutostart = 2,
    SyncNow = 3,
    OpenSoundSettings = 4,
    Exit = 5,
}

impl MenuAction {
    fn from_usize(v: usize) -> Option<Self> {
        match v {
            0 => Some(Self::ToggleEnabled),
            1 => Some(Self::ToggleSyncComms),
            2 => Some(Self::ToggleAutostart),
            3 => Some(Self::SyncNow),
            4 => Some(Self::OpenSoundSettings),
            5 => Some(Self::Exit),
            _ => None,
        }
    }
}

thread_local! {
    /// Kept outside `HostState` and wrapped in `Rc` so Win32 callbacks fired during
    /// `show`/`hide`/`drop` never alias `&mut HostState`.
    static HOST_MENU: RefCell<Option<Rc<ContextMenu<MenuAction>>>> = const { RefCell::new(None) };
    static MENU_RELEASE_AT: Cell<Option<Instant>> = const { Cell::new(None) };
}

fn schedule_menu_release(owner: HWND) {
    MENU_RELEASE_AT.set(Some(Instant::now() + MENU_IDLE));
    let ms = MENU_IDLE.as_millis() as u32;
    unsafe { SetTimer(Some(owner), TIMER_MENU_IDLE, ms, None) };
}

fn cancel_menu_release(owner: HWND) {
    if MENU_RELEASE_AT.take().is_some() {
        unsafe {
            let _ = KillTimer(Some(owner), TIMER_MENU_IDLE);
        }
    }
}

// KillTimer does not remove already queued WM_TIMER messages. Respect the latest close.
fn menu_release_delay_ms(now: Instant) -> Option<u32> {
    let remaining = MENU_RELEASE_AT.get()?.saturating_duration_since(now);
    Some(remaining.as_nanos().div_ceil(1_000_000) as u32)
}

fn release_idle_menu(owner: HWND) {
    let Some(ms) = menu_release_delay_ms(Instant::now()) else {
        return;
    };
    if ms > 0 {
        unsafe { SetTimer(Some(owner), TIMER_MENU_IDLE, ms, None) };
        return;
    }
    cancel_menu_release(owner);
    let menu = HOST_MENU.with(|slot| slot.borrow_mut().take_if(|menu| !menu.is_visible()));
    if let Some(menu) = menu {
        // Destroy the window and its graphics resources before trimming resident pages.
        drop(menu);
        unsafe {
            let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
        }
    }
}

fn show_context_menu(owner: HWND, pt: POINT, items: &[MenuItem<MenuAction>], from_overflow: bool) {
    cancel_menu_release(owner);
    let mut menu = HOST_MENU.with(|slot| slot.borrow().clone());
    if menu.is_none() {
        let owner_raw = owner.0 as isize;
        match ContextMenu::<MenuAction>::builder()
            .owner_hwnd(owner_raw)
            .on_dismiss(move || schedule_menu_release(owner))
            .on_select(move |action| {
                schedule_menu_release(owner);
                unsafe {
                    let _ = PostMessageW(
                        Some(owner),
                        WM_TRAY_ACTION,
                        WPARAM(action as usize),
                        LPARAM(0),
                    );
                }
            })
            .build()
        {
            Ok(built) => {
                let rc = Rc::new(built);
                HOST_MENU.with(|slot| *slot.borrow_mut() = Some(rc.clone()));
                menu = Some(rc);
            }
            Err(_) => return,
        }
    }
    if let Some(menu) = menu {
        let opts = if from_overflow {
            ShowOptions::overflow_tray()
        } else {
            ShowOptions::taskbar()
        }
        .theme(Theme::System);
        menu.show((pt.x, pt.y), items, opts);
    }
}

struct HostState {
    hwnd: HWND,
    cfg: AppConfig,
    audio: Option<AudioController>,
    tray: TrayIcon,
    msg_wake: u32,
    is_syncing: bool,
    retry_armed: bool,
}

impl HostState {
    fn tray_dpi(&self) -> u32 {
        let hmon = unsafe {
            if let Some(rc) = self.tray.icon_rect() {
                MonitorFromRect(&rc, MONITOR_DEFAULTTONEAREST)
            } else {
                MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY)
            }
        };
        monitor_dpi(hmon)
    }

    fn tooltip(&self) -> String {
        let state_label = if self.cfg.enabled { "已启用" } else { "已禁用" };
        if let Some(audio) = &self.audio {
            let st = audio.current_status();
            format!(
                "AudioSync · {state_label}\n输出: {}\n输入: {}",
                truncate(&st.render_label, 28),
                truncate(&st.capture_label, 28)
            )
        } else {
            format!("AudioSync · {state_label}")
        }
    }

    fn update_tray(&mut self) {
        let dpi = self.tray_dpi();
        let tip = self.tooltip();
        self.tray
            .update(self.cfg.enabled, system_taskbar_light_theme(), dpi, &tip);
    }

    fn schedule_sync(&self) {
        unsafe {
            let _ = KillTimer(Some(self.hwnd), TIMER_DEBOUNCE);
            SetTimer(Some(self.hwnd), TIMER_DEBOUNCE, 180, None);
        }
    }

    fn run_sync(&mut self, allow_retry: bool) {
        if self.is_syncing {
            return;
        }
        self.is_syncing = true;
        let outcome = self
            .audio
            .as_ref()
            .map(|a| a.sync_from_default_render(self.cfg.sync_communications));
        self.is_syncing = false;

        match outcome {
            Some(SyncOutcome::NoMatchingMic { .. }) if allow_retry => {
                self.retry_armed = true;
                unsafe {
                    let _ = KillTimer(Some(self.hwnd), TIMER_RETRY);
                    SetTimer(Some(self.hwnd), TIMER_RETRY, 1000, None);
                }
            }
            _ => {
                self.retry_armed = false;
                unsafe {
                    let _ = KillTimer(Some(self.hwnd), TIMER_RETRY);
                }
            }
        }
        self.update_tray();
    }

    fn detect_from_overflow(&self, pt: POINT) -> bool {
        let pt_hwnd = unsafe { WindowFromPoint(pt) };
        if is_overflow_window(pt_hwnd) {
            return true;
        }
        if is_taskbar_window(pt_hwnd) {
            return false;
        }
        let fg = unsafe { GetForegroundWindow() };
        if is_overflow_window(fg) {
            return true;
        }
        let Some(rc) = self.tray.icon_rect() else {
            return false;
        };
        let hmon = unsafe { MonitorFromRect(&rc, MONITOR_DEFAULTTONEAREST) };
        let mut mi = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if unsafe { GetMonitorInfoW(hmon, &mut mi).as_bool() } {
            let work = mi.rcWork;
            rc.bottom < work.bottom - 4
                && rc.top > work.top + 4
                && rc.right < work.right - 4
                && rc.left > work.left + 4
        } else {
            false
        }
    }

    fn build_menu(&self) -> Menu<MenuAction> {
        let autostart_on = autostart::is_enabled();

        Menu::new()
            .with(MenuItem::toggle(MenuAction::ToggleEnabled, "自动匹配麦克风", self.cfg.enabled))
            .with(MenuItem::toggle(
                MenuAction::ToggleSyncComms,
                "同步通话设备",
                self.cfg.sync_communications,
            ))
            .with(MenuItem::toggle(MenuAction::ToggleAutostart, "开机启动", autostart_on))
            .with_separator()
            .with(MenuItem::action(MenuAction::SyncNow, "立即匹配"))
            .with(MenuItem::action(MenuAction::OpenSoundSettings, "声音设置…"))
            .with_separator()
            .with(MenuItem::action(MenuAction::Exit, "退出"))
    }

    fn handle_menu_action(&mut self, action: MenuAction) {
        match action {
            MenuAction::ToggleEnabled => {
                self.cfg.enabled = !self.cfg.enabled;
                self.cfg.save();
                if self.cfg.enabled {
                    self.run_sync(true);
                } else {
                    self.update_tray();
                }
            }
            MenuAction::ToggleSyncComms => {
                self.cfg.sync_communications = !self.cfg.sync_communications;
                self.cfg.save();
                if self.cfg.enabled {
                    self.run_sync(false);
                }
            }
            MenuAction::ToggleAutostart => {
                let next = !autostart::is_enabled();
                let _ = autostart::set_enabled(next);
            }
            MenuAction::SyncNow => {
                self.run_sync(false);
            }
            MenuAction::OpenSoundSettings => unsafe {
                let _ = ShellExecuteW(
                    None,
                    w!("open"),
                    w!("ms-settings:sound"),
                    PCWSTR::null(),
                    PCWSTR::null(),
                    SW_SHOWNORMAL,
                );
            },
            MenuAction::Exit => unsafe {
                PostQuitMessage(0);
            },
        }
    }
}

pub fn run() {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }

    let hinst = unsafe { GetModuleHandleW(None).expect("GetModuleHandleW failed") };
    let wc = WNDCLASSEXW {
        cbSize: size_of::<WNDCLASSEXW>() as u32,
        lpfnWndProc: Some(host_wnd_proc),
        hInstance: hinst.into(),
        lpszClassName: HOST_CLASS_NAME,
        ..Default::default()
    };
    unsafe {
        let _ = RegisterClassExW(&wc);
    }

    let hwnd = unsafe {
        CreateWindowExW(
            Default::default(),
            HOST_CLASS_NAME,
            w!("AudioSync"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(hinst.into()),
            None,
        )
        .expect("Failed to create AudioSync host window")
    };

    let cfg = AppConfig::load();
    let audio = AudioController::new(Some(hwnd)).ok();
    let dpi = unsafe { GetDpiForWindow(hwnd) }.max(96);
    let msg_wake = unsafe { RegisterWindowMessageW(WAKE_MESSAGE_NAME) };

    let initial_tip = if cfg.enabled {
        "AudioSync · 已启用"
    } else {
        "AudioSync · 已禁用"
    };
    let tray = TrayIcon::new(
        hwnd,
        cfg.enabled,
        system_taskbar_light_theme(),
        dpi,
        initial_tip,
    );

    let mut state = Box::new(HostState {
        hwnd,
        cfg,
        audio,
        tray,
        msg_wake,
        is_syncing: false,
        retry_armed: false,
    });

    if state.cfg.enabled {
        state.run_sync(true);
    } else {
        state.update_tray();
    }

    let state_ptr = Box::into_raw(state);
    unsafe {
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, state_ptr as isize);
    }

    let mut msg = MSG::default();
    unsafe {
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }

    // Release fluent-tray menu before CoUninitialize tears down COM STA.
    cancel_menu_release(hwnd);
    let menu = HOST_MENU.with(|slot| slot.borrow_mut().take());
    drop(menu);

    unsafe {
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
        let boxed = Box::from_raw(state_ptr);
        drop(boxed);
        let _ = DestroyWindow(hwnd);
        CoUninitialize();
    }
}

unsafe extern "system" fn host_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_NCCREATE {
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    if msg == WM_TIMER && wparam.0 == TIMER_MENU_IDLE {
        release_idle_menu(hwnd);
        return LRESULT(0);
    }
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut HostState };
    if ptr.is_null() {
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    let app = unsafe { &mut *ptr };

    if msg == app.tray.msg_taskbar_created && app.tray.msg_taskbar_created != 0 {
        let dpi = app.tray_dpi();
        let tip = app.tooltip();
        app.tray
            .add(app.cfg.enabled, system_taskbar_light_theme(), dpi, &tip);
        return LRESULT(0);
    }

    if msg == app.msg_wake && app.msg_wake != 0 {
        if app.cfg.enabled {
            app.run_sync(false);
        }
        let pt = app
            .tray
            .icon_rect()
            .map(|r| POINT {
                x: (r.left + r.right) / 2,
                y: (r.top + r.bottom) / 2,
            })
            .unwrap_or_else(cursor_point);
        let from_overflow = app.detect_from_overflow(pt);
        let items = app.build_menu();
        let _ = app;
        show_context_menu(hwnd, pt, &items, from_overflow);
        return LRESULT(0);
    }

    match msg {
        WM_AUDIOSYNC_TRAY => {
            let event = (lparam.0 & 0xFFFF) as u32;
            match event {
                WM_CONTEXTMENU | NIN_SELECT | NIN_KEYSELECT => {
                    let wp_pt = POINT {
                        x: (wparam.0 as u32 & 0xFFFF) as i16 as i32,
                        y: ((wparam.0 as u32 >> 16) & 0xFFFF) as i16 as i32,
                    };
                    let pt = if wp_pt.x != 0 || wp_pt.y != 0 {
                        wp_pt
                    } else {
                        cursor_point()
                    };
                    let from_overflow = app.detect_from_overflow(pt);
                    let items = app.build_menu();
                    let _ = app;
                    show_context_menu(hwnd, pt, &items, from_overflow);
                }
                WM_MBUTTONUP => {
                    app.handle_menu_action(MenuAction::ToggleEnabled);
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_TRAY_ACTION => {
            if let Some(action) = MenuAction::from_usize(wparam.0) {
                app.handle_menu_action(action);
            }
            LRESULT(0)
        }
        WM_AUDIO_RENDER_CHANGED | WM_AUDIO_DEVICE_ACTIVE => {
            if app.cfg.enabled && !app.is_syncing {
                app.schedule_sync();
            } else {
                app.update_tray();
            }
            LRESULT(0)
        }
        WM_AUDIO_CAPTURE_CHANGED => {
            app.update_tray();
            LRESULT(0)
        }
        WM_TIMER => {
            if wparam.0 == TIMER_DEBOUNCE {
                unsafe {
                    let _ = KillTimer(Some(hwnd), TIMER_DEBOUNCE);
                }
                if app.cfg.enabled {
                    app.run_sync(true);
                }
            } else if wparam.0 == TIMER_RETRY {
                unsafe {
                    let _ = KillTimer(Some(hwnd), TIMER_RETRY);
                }
                if app.retry_armed && app.cfg.enabled {
                    app.retry_armed = false;
                    app.run_sync(false);
                }
            }
            LRESULT(0)
        }
        WM_SETTINGCHANGE | WM_DPICHANGED => {
            app.update_tray();
            LRESULT(0)
        }
        WM_DESTROY => {
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

fn cursor_point() -> POINT {
    let mut pt = POINT::default();
    let _ = unsafe { GetCursorPos(&mut pt) };
    pt
}

fn root_hwnd(hwnd: HWND) -> HWND {
    if hwnd.0.is_null() {
        return hwnd;
    }
    let root = unsafe { GetAncestor(hwnd, GA_ROOT) };
    if root.0.is_null() { hwnd } else { root }
}

fn window_class_name(hwnd: HWND) -> Option<String> {
    if hwnd.0.is_null() {
        return None;
    }
    let root = root_hwnd(hwnd);
    let mut buf = [0u16; 128];
    let n = unsafe { GetClassNameW(root, &mut buf) };
    if n <= 0 {
        return None;
    }
    Some(String::from_utf16_lossy(&buf[..n as usize]))
}

fn is_overflow_window(hwnd: HWND) -> bool {
    window_class_name(hwnd).as_deref().is_some_and(|cls| {
        cls == "TopLevelWindowForOverflowXamlIsland" || cls == "NotifyIconOverflowWindow"
    })
}

fn is_taskbar_window(hwnd: HWND) -> bool {
    window_class_name(hwnd)
        .as_deref()
        .is_some_and(|cls| cls == "Shell_TrayWnd" || cls == "Shell_SecondaryTrayWnd")
}

fn truncate(s: &str, max_chars: usize) -> String {
    let mut chars = s.chars();
    let head: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{head}…")
    } else {
        head
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_release_follows_the_latest_close() {
        let start = Instant::now();
        let first_tick = start + MENU_IDLE;
        MENU_RELEASE_AT.set(Some(first_tick));
        assert_eq!(menu_release_delay_ms(start), Some(3000));

        // Reopening cancels the timer. A second close starts a fresh grace period.
        MENU_RELEASE_AT.set(None);
        assert_eq!(menu_release_delay_ms(first_tick), None);
        let next_tick = first_tick + Duration::from_secs(1);
        MENU_RELEASE_AT.set(Some(next_tick));
        assert_eq!(menu_release_delay_ms(first_tick), Some(1000));
        assert_eq!(
            menu_release_delay_ms(next_tick - Duration::from_micros(1)),
            Some(1)
        );
        assert_eq!(menu_release_delay_ms(next_tick), Some(0));
        MENU_RELEASE_AT.set(None);
    }

    #[test]
    fn truncate_handles_unicode_cleanly() {
        assert_eq!(truncate("EDIFIER Halo", 20), "EDIFIER Halo");
        assert_eq!(truncate("漫步者无线蓝牙桌面音箱", 5), "漫步者无线…");
    }

    #[test]
    fn menu_action_roundtrips() {
        for raw in 0..=5 {
            let act = MenuAction::from_usize(raw).expect("valid action");
            assert_eq!(act as usize, raw);
        }
        assert!(MenuAction::from_usize(99).is_none());
    }
}
