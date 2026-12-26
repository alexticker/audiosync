//! Windows Core Audio endpoint discovery, change notifications, and default device switching.
//!
//! Uses `IMMDeviceEnumerator` + `IMMNotificationClient` (zero polling) and `IPolicyConfig`
//! to automatically keep the default capture (microphone) and default communications endpoints
//! aligned with the user's selected playback (speaker) hardware adapter.

use std::ffi::c_void;
use windows::Win32::Devices::FunctionDiscovery::{
    PKEY_Device_FriendlyName, PKEY_DeviceInterface_FriendlyName,
};
use windows::Win32::Foundation::{HWND, LPARAM, PROPERTYKEY, WPARAM};
use windows::Win32::Media::Audio::{
    DEVICE_STATE, DEVICE_STATE_ACTIVE, EDataFlow, ERole, IMMDevice, IMMDeviceEnumerator,
    IMMNotificationClient, IMMNotificationClient_Impl, MMDeviceEnumerator, eCapture,
    eCommunications, eConsole, eMultimedia, eRender,
};
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance, STGM_READ};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};
use windows_core::{GUID, HRESULT, HSTRING, IUnknown, IUnknown_Vtbl, PCWSTR, Result, implement};

pub const WM_AUDIO_RENDER_CHANGED: u32 = WM_APP + 20;
pub const WM_AUDIO_CAPTURE_CHANGED: u32 = WM_APP + 21;
pub const WM_AUDIO_DEVICE_ACTIVE: u32 = WM_APP + 22;

const CLSID_POLICY_CONFIG_CLIENT: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);

#[windows_core::interface("f8679f50-850a-41cf-9c72-430f290290c8")]
unsafe trait IPolicyConfig: IUnknown {
    unsafe fn get_mix_format(&self, device_id: PCWSTR, format: *mut *mut c_void) -> HRESULT;
    unsafe fn get_device_format(
        &self,
        device_id: PCWSTR,
        default: i32,
        format: *mut *mut c_void,
    ) -> HRESULT;
    unsafe fn reset_device_format(&self, device_id: PCWSTR) -> HRESULT;
    unsafe fn set_device_format(
        &self,
        device_id: PCWSTR,
        endpoint_format: *const c_void,
        mix_format: *const c_void,
    ) -> HRESULT;
    unsafe fn get_processing_period(
        &self,
        device_id: PCWSTR,
        default: i32,
        default_period: *mut i64,
        min_period: *mut i64,
    ) -> HRESULT;
    unsafe fn set_processing_period(&self, device_id: PCWSTR, period: *const i64) -> HRESULT;
    unsafe fn get_share_mode(&self, device_id: PCWSTR, mode: *mut c_void) -> HRESULT;
    unsafe fn set_share_mode(&self, device_id: PCWSTR, mode: *const c_void) -> HRESULT;
    unsafe fn get_property_value(
        &self,
        device_id: PCWSTR,
        fx_store: i32,
        key: *const PROPERTYKEY,
        pv: *mut PROPVARIANT,
    ) -> HRESULT;
    unsafe fn set_property_value(
        &self,
        device_id: PCWSTR,
        fx_store: i32,
        key: *const PROPERTYKEY,
        pv: *const PROPVARIANT,
    ) -> HRESULT;
    unsafe fn set_default_endpoint(&self, device_id: PCWSTR, role: ERole) -> HRESULT;
    unsafe fn set_endpoint_visibility(&self, device_id: PCWSTR, visible: i32) -> HRESULT;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioEndpoint {
    pub id: String,
    pub friendly_name: String,
    pub adapter_name: String,
}

impl AudioEndpoint {
    pub fn display_label(&self) -> &str {
        if !self.adapter_name.is_empty() {
            &self.adapter_name
        } else {
            &self.friendly_name
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioStatus {
    pub render_label: String,
    pub capture_label: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SyncOutcome {
    Synced { adapter: String, changed: bool },
    NoMatchingMic { render_adapter: String },
    NoDefaultRender,
}

#[implement(IMMNotificationClient)]
struct EndpointNotifyClient {
    host_hwnd: isize,
}

impl IMMNotificationClient_Impl for EndpointNotifyClient_Impl {
    fn OnDeviceStateChanged(&self, _device_id: &PCWSTR, new_state: DEVICE_STATE) -> Result<()> {
        if new_state == DEVICE_STATE_ACTIVE && self.host_hwnd != 0 {
            unsafe {
                let _ = PostMessageW(
                    Some(HWND(self.host_hwnd as *mut _)),
                    WM_AUDIO_DEVICE_ACTIVE,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        }
        Ok(())
    }

    fn OnDeviceAdded(&self, _device_id: &PCWSTR) -> Result<()> {
        Ok(())
    }

    fn OnDeviceRemoved(&self, _device_id: &PCWSTR) -> Result<()> {
        Ok(())
    }

    fn OnDefaultDeviceChanged(
        &self,
        flow: EDataFlow,
        role: ERole,
        _default_device_id: &PCWSTR,
    ) -> Result<()> {
        if self.host_hwnd == 0 {
            return Ok(());
        }
        let hwnd = HWND(self.host_hwnd as *mut _);
        if flow == eRender && role == eConsole {
            unsafe {
                let _ = PostMessageW(Some(hwnd), WM_AUDIO_RENDER_CHANGED, WPARAM(0), LPARAM(0));
            }
        } else if flow == eCapture && role == eConsole {
            unsafe {
                let _ = PostMessageW(Some(hwnd), WM_AUDIO_CAPTURE_CHANGED, WPARAM(0), LPARAM(0));
            }
        }
        Ok(())
    }

    fn OnPropertyValueChanged(&self, _device_id: &PCWSTR, _key: &PROPERTYKEY) -> Result<()> {
        Ok(())
    }
}

pub struct AudioController {
    enumerator: IMMDeviceEnumerator,
    policy: IPolicyConfig,
    client: Option<IMMNotificationClient>,
}

impl AudioController {
    pub fn new(host_hwnd: Option<HWND>) -> Result<Self> {
        let enumerator: IMMDeviceEnumerator =
            unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)? };
        let policy: IPolicyConfig =
            unsafe { CoCreateInstance(&CLSID_POLICY_CONFIG_CLIENT, None, CLSCTX_ALL)? };

        let client = if let Some(hwnd) = host_hwnd {
            let c: IMMNotificationClient = EndpointNotifyClient {
                host_hwnd: hwnd.0 as isize,
            }
            .into();
            unsafe { enumerator.RegisterEndpointNotificationCallback(&c)? };
            Some(c)
        } else {
            None
        };

        Ok(Self {
            enumerator,
            policy,
            client,
        })
    }

    pub fn get_default_endpoint(&self, flow: EDataFlow, role: ERole) -> Option<AudioEndpoint> {
        let dev = unsafe { self.enumerator.GetDefaultAudioEndpoint(flow, role).ok()? };
        read_endpoint_info(&dev)
    }

    pub fn list_active_endpoints(&self, flow: EDataFlow) -> Vec<AudioEndpoint> {
        let Ok(col) = (unsafe { self.enumerator.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE) })
        else {
            return Vec::new();
        };
        let count = unsafe { col.GetCount().unwrap_or(0) };
        let mut out = Vec::with_capacity(count as usize);
        for i in 0..count {
            if let Ok(dev) = unsafe { col.Item(i) }
                && let Some(info) = read_endpoint_info(&dev)
            {
                out.push(info);
            }
        }
        out
    }

    pub fn set_default_endpoint(&self, device_id: &str, role: ERole) -> Result<()> {
        let wide = HSTRING::from(device_id);
        unsafe { self.policy.set_default_endpoint(PCWSTR(wide.as_ptr()), role) }.ok()
    }

    pub fn current_status(&self) -> AudioStatus {
        let render_label = self
            .get_default_endpoint(eRender, eConsole)
            .map(|e| e.display_label().to_owned())
            .unwrap_or_else(|| "无".to_owned());
        let capture_label = self
            .get_default_endpoint(eCapture, eConsole)
            .map(|e| e.display_label().to_owned())
            .unwrap_or_else(|| "无".to_owned());
        AudioStatus {
            render_label,
            capture_label,
        }
    }

    /// Synchronizes the default capture endpoint (and optionally default communications endpoints)
    /// to match the current default playback endpoint's hardware adapter name.
    pub fn sync_from_default_render(&self, sync_communications: bool) -> SyncOutcome {
        let Some(render) = self.get_default_endpoint(eRender, eConsole) else {
            return SyncOutcome::NoDefaultRender;
        };

        let mut changed = false;

        if sync_communications {
            let render_comm = self.get_default_endpoint(eRender, eCommunications);
            let same_comm = render_comm
                .as_ref()
                .is_some_and(|c| c.id.eq_ignore_ascii_case(&render.id));
            if !same_comm && self.set_default_endpoint(&render.id, eCommunications).is_ok() {
                changed = true;
            }
        }

        let active_captures = self.list_active_endpoints(eCapture);
        let Some(matched_mic) = find_matching_capture(&render, &active_captures) else {
            return SyncOutcome::NoMatchingMic {
                render_adapter: render.display_label().to_owned(),
            };
        };

        let cur_mic_console = self.get_default_endpoint(eCapture, eConsole);
        let same_console = cur_mic_console
            .as_ref()
            .is_some_and(|c| c.id.eq_ignore_ascii_case(&matched_mic.id));
        if !same_console {
            let ok1 = self.set_default_endpoint(&matched_mic.id, eConsole).is_ok();
            let ok2 = self
                .set_default_endpoint(&matched_mic.id, eMultimedia)
                .is_ok();
            if ok1 || ok2 {
                changed = true;
            }
        }

        if sync_communications {
            let cur_mic_comm = self.get_default_endpoint(eCapture, eCommunications);
            let same_comm = cur_mic_comm
                .as_ref()
                .is_some_and(|c| c.id.eq_ignore_ascii_case(&matched_mic.id));
            if !same_comm
                && self
                    .set_default_endpoint(&matched_mic.id, eCommunications)
                    .is_ok()
            {
                changed = true;
            }
        }

        SyncOutcome::Synced {
            adapter: matched_mic.display_label().to_owned(),
            changed,
        }
    }
}

impl Drop for AudioController {
    fn drop(&mut self) {
        if let Some(client) = self.client.take() {
            unsafe {
                let _ = self.enumerator.UnregisterEndpointNotificationCallback(&client);
            }
        }
    }
}

fn read_endpoint_info(dev: &IMMDevice) -> Option<AudioEndpoint> {
    let raw_id = unsafe { dev.GetId().ok()? };
    let id = unsafe { raw_id.to_string().unwrap_or_default() };
    unsafe { windows::Win32::System::Com::CoTaskMemFree(Some(raw_id.0 as *const c_void)) };
    if id.is_empty() {
        return None;
    }

    let (friendly_name, adapter_prop) = match unsafe { dev.OpenPropertyStore(STGM_READ) } {
        Ok(store) => {
            let friendly = unsafe {
                store
                    .GetValue(&PKEY_Device_FriendlyName)
                    .ok()
                    .map(|pv| pv.to_string())
                    .unwrap_or_default()
            };
            let adapter = unsafe {
                store
                    .GetValue(&PKEY_DeviceInterface_FriendlyName)
                    .ok()
                    .map(|pv| pv.to_string())
                    .unwrap_or_default()
            };
            (friendly, adapter)
        }
        Err(_) => (String::new(), String::new()),
    };

    let adapter_name = extract_adapter_name(&adapter_prop, &friendly_name);
    Some(AudioEndpoint {
        id,
        friendly_name,
        adapter_name,
    })
}

pub fn extract_adapter_name(adapter_prop: &str, friendly_name: &str) -> String {
    let trimmed = adapter_prop.trim();
    if !trimmed.is_empty() {
        return trimmed.to_owned();
    }
    if let (Some(open), Some(close)) = (friendly_name.rfind('('), friendly_name.rfind(')'))
        && close > open + 1
    {
        return friendly_name[open + 1..close].trim().to_owned();
    }
    friendly_name.trim().to_owned()
}

pub fn find_matching_capture<'a>(
    render: &AudioEndpoint,
    captures: &'a [AudioEndpoint],
) -> Option<&'a AudioEndpoint> {
    let target = render.adapter_name.trim();
    if target.is_empty() {
        return None;
    }
    captures
        .iter()
        .find(|cap| cap.adapter_name.trim().eq_ignore_ascii_case(target))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ep(id: &str, friendly: &str, adapter: &str) -> AudioEndpoint {
        AudioEndpoint {
            id: id.into(),
            friendly_name: friendly.into(),
            adapter_name: adapter.into(),
        }
    }

    #[test]
    fn extract_adapter_prefers_property_then_parentheses() {
        assert_eq!(
            extract_adapter_name("EDIFIER Halo Soundbar", "扬声器 (EDIFIER Halo Soundbar)"),
            "EDIFIER Halo Soundbar"
        );
        assert_eq!(
            extract_adapter_name("", "麦克风 (Razer Barracuda X 2.4)"),
            "Razer Barracuda X 2.4"
        );
        assert_eq!(extract_adapter_name("  ", "USB Audio"), "USB Audio");
    }

    #[test]
    fn find_matching_capture_matches_case_insensitively() {
        let caps = vec![
            ep("1", "麦克风 (Razer Barracuda X 2.4)", "Razer Barracuda X 2.4"),
            ep("2", "麦克风 (EDIFIER Halo Soundbar)", "EDIFIER Halo Soundbar"),
        ];
        let edifier_spk = ep("10", "扬声器 (EDIFIER Halo Soundbar)", "edifier halo soundbar");
        assert_eq!(
            find_matching_capture(&edifier_spk, &caps).map(|e| e.id.as_str()),
            Some("2")
        );

        let monitor_spk = ep("11", "P275MV (NVIDIA High Definition Audio)", "NVIDIA High Definition Audio");
        assert!(find_matching_capture(&monitor_spk, &caps).is_none());
    }
}
