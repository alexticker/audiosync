#![windows_subsystem = "windows"]

mod audio;
mod autostart;
mod config;
mod host;
mod tray;

use windows::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, LPARAM, WPARAM};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, PostMessageW, RegisterWindowMessageW};
use windows_core::w;

fn main() -> std::process::ExitCode {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }

    // Optional one-shot sync CLI mode (`audiosync --sync-once`).
    if std::env::args().any(|a| a == "--sync-once") {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
        let cfg = config::AppConfig::load();
        if let Ok(ctrl) = audio::AudioController::new(None) {
            let _ = ctrl.sync_from_default_render(cfg.sync_communications);
        }
        unsafe {
            CoUninitialize();
        }
        return std::process::ExitCode::SUCCESS;
    }

    // Single-instance guard: relaunching wakes the existing instance and pops up its Fluent menu.
    let mutex = unsafe { CreateMutexW(None, false, w!("Local\\AudioSyncSingleInstanceMutex")).ok() };
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        if let Some(handle) = mutex {
            unsafe {
                let _ = CloseHandle(handle);
            }
        }
        let msg_wake = unsafe { RegisterWindowMessageW(host::WAKE_MESSAGE_NAME) };
        unsafe {
            if let Ok(existing) = FindWindowW(host::HOST_CLASS_NAME, None) {
                let _ = PostMessageW(Some(existing), msg_wake, WPARAM(0), LPARAM(0));
            }
        }
        return std::process::ExitCode::SUCCESS;
    }

    host::run();

    if let Some(handle) = mutex {
        unsafe {
            let _ = CloseHandle(handle);
        }
    }
    std::process::ExitCode::SUCCESS
}
