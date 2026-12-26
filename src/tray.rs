use std::mem::size_of;
use windows::Win32::Foundation::{HINSTANCE, HWND, RECT};
use windows::Win32::Graphics::Gdi::HMONITOR;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, GetSystemMetricsForDpi, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NIM_SETVERSION,
    NOTIFYICON_VERSION_4, NOTIFYICONDATAW, NOTIFYICONIDENTIFIER, Shell_NotifyIconGetRect,
    Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyIcon, HICON, IDI_APPLICATION, IMAGE_ICON, LR_DEFAULTCOLOR, LoadIconW, LoadImageW,
    RegisterWindowMessageW, SM_CXSMICON, WM_APP,
};
use windows_core::{PCWSTR, w};

pub const WM_AUDIOSYNC_TRAY: u32 = WM_APP + 1;
const TRAY_UID: u32 = 0x4153_594E; // "ASYN"

// Resource IDs embedded by build.rs:
// 1 = Full-color app icon (exe / Start Menu / Explorer)
// 2 = Monochrome tray icon: enabled, dark ink (for light taskbar)
// 3 = Monochrome tray icon: enabled, light ink (for dark taskbar)
// 4 = Monochrome tray icon: disabled, dark ink (for light taskbar)
// 5 = Monochrome tray icon: disabled, light ink (for dark taskbar)
const RES_TRAY_ENABLED_LIGHT: u16 = 2;
const RES_TRAY_ENABLED_DARK: u16 = 3;
const RES_TRAY_DISABLED_LIGHT: u16 = 4;
const RES_TRAY_DISABLED_DARK: u16 = 5;

pub struct TrayIcon {
    hwnd: HWND,
    instance: HINSTANCE,
    current_icon: Option<(HICON, bool)>,
    last_enabled: bool,
    last_light: bool,
    last_dpi: u32,
    pub msg_taskbar_created: u32,
}

impl TrayIcon {
    pub fn new(hwnd: HWND, enabled: bool, taskbar_light: bool, dpi: u32, tooltip: &str) -> Self {
        let msg_taskbar_created = unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) };
        let instance: HINSTANCE = unsafe { GetModuleHandleW(None) }
            .map(Into::into)
            .unwrap_or_default();

        let mut tray = Self {
            hwnd,
            instance,
            current_icon: None,
            last_enabled: enabled,
            last_light: taskbar_light,
            last_dpi: dpi,
            msg_taskbar_created,
        };
        tray.add(enabled, taskbar_light, dpi, tooltip);
        tray
    }

    pub fn add(&mut self, enabled: bool, taskbar_light: bool, dpi: u32, tooltip: &str) {
        let icon = load_tray_icon(self.instance, enabled, taskbar_light, dpi);
        let mut nid = self.base_nid();
        nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP;
        nid.uCallbackMessage = WM_AUDIOSYNC_TRAY;
        if let Some((h, _)) = icon {
            nid.hIcon = h;
        }
        write_tip(&mut nid.szTip, tooltip);

        unsafe {
            let _ = Shell_NotifyIconW(NIM_ADD, &nid);
            nid.Anonymous.uVersion = NOTIFYICON_VERSION_4;
            let _ = Shell_NotifyIconW(NIM_SETVERSION, &nid);
        }

        self.replace_icon(icon);
        self.last_enabled = enabled;
        self.last_light = taskbar_light;
        self.last_dpi = dpi;
    }

    pub fn update(&mut self, enabled: bool, taskbar_light: bool, dpi: u32, tooltip: &str) {
        let need_icon = enabled != self.last_enabled
            || taskbar_light != self.last_light
            || dpi != self.last_dpi
            || self.current_icon.is_none();

        let mut nid = self.base_nid();
        nid.uFlags = NIF_TIP | NIF_SHOWTIP;
        write_tip(&mut nid.szTip, tooltip);

        if need_icon
            && let Some((h, owned)) = load_tray_icon(self.instance, enabled, taskbar_light, dpi)
        {
            nid.uFlags |= NIF_ICON;
            nid.hIcon = h;
            unsafe {
                let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
            }
            self.replace_icon(Some((h, owned)));
            self.last_enabled = enabled;
            self.last_light = taskbar_light;
            self.last_dpi = dpi;
            return;
        }

        unsafe {
            let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
        }
    }

    pub fn icon_rect(&self) -> Option<RECT> {
        let id = NOTIFYICONIDENTIFIER {
            cbSize: size_of::<NOTIFYICONIDENTIFIER>() as u32,
            hWnd: self.hwnd,
            uID: TRAY_UID,
            guidItem: Default::default(),
        };
        unsafe { Shell_NotifyIconGetRect(&id).ok() }
    }

    fn base_nid(&self) -> NOTIFYICONDATAW {
        NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: TRAY_UID,
            ..Default::default()
        }
    }

    fn replace_icon(&mut self, next: Option<(HICON, bool)>) {
        if let Some((old, owned)) = self.current_icon.take()
            && owned
            && !old.is_invalid()
        {
            unsafe {
                let _ = DestroyIcon(old);
            }
        }
        self.current_icon = next;
    }
}

impl Drop for TrayIcon {
    fn drop(&mut self) {
        let nid = self.base_nid();
        unsafe {
            let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
        }
        self.replace_icon(None);
    }
}

fn load_tray_icon(
    instance: HINSTANCE,
    enabled: bool,
    taskbar_light: bool,
    dpi: u32,
) -> Option<(HICON, bool)> {
    let res_id = match (enabled, taskbar_light) {
        (true, true) => RES_TRAY_ENABLED_LIGHT,
        (true, false) => RES_TRAY_ENABLED_DARK,
        (false, true) => RES_TRAY_DISABLED_LIGHT,
        (false, false) => RES_TRAY_DISABLED_DARK,
    };
    let side = unsafe { GetSystemMetricsForDpi(SM_CXSMICON, dpi.max(96)) }.clamp(16, 64);
    let res = PCWSTR(res_id as usize as *const u16);

    if let Ok(h) = unsafe { LoadImageW(Some(instance), res, IMAGE_ICON, side, side, LR_DEFAULTCOLOR) }
    {
        return Some((HICON(h.0), true));
    }

    let shared = unsafe { LoadIconW(Some(instance), res) }
        .or_else(|_| unsafe { LoadIconW(None, IDI_APPLICATION) })
        .ok()?;
    Some((shared, false))
}

fn write_tip(dst: &mut [u16; 128], text: &str) {
    dst.fill(0);
    for (i, u) in text.encode_utf16().take(127).enumerate() {
        dst[i] = u;
    }
}

pub fn monitor_dpi(hmon: HMONITOR) -> u32 {
    let mut dx = 96u32;
    let mut dy = 96u32;
    if unsafe { GetDpiForMonitor(hmon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy) }.is_ok() && dx >= 96 {
        dx
    } else {
        96
    }
}

pub fn system_taskbar_light_theme() -> bool {
    let mut val: u32 = 0;
    let mut size: u32 = size_of::<u32>() as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("SystemUsesLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut val as *mut u32 as *mut _),
            Some(&mut size),
        )
    };
    status.is_ok() && val != 0
}
