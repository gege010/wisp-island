//! Volume, sound outputs and the microphone, through Core Audio. Volume and
//! device changes arrive as COM callbacks, so nothing is polled.

use std::sync::{Arc, Mutex};

use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Foundation::BOOL;
use windows::Win32::Media::Audio::Endpoints::*;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::StructuredStorage::{PropVariantToStringAlloc, PropVariantToUInt32};
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::PropertiesSystem::PROPERTYKEY;
use windows::core::{PCWSTR, implement};

use super::util::post;
use crate::island::model::{AudioOut, DeviceKind};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Level {
    pub pct: u8,
    pub muted: bool,
}

pub struct Shared {
    pub volume: Mutex<Option<Level>>,
    pub hwnd: usize,
    pub msg_volume: u32,
    pub msg_devices: u32,
}

#[implement(IAudioEndpointVolumeCallback)]
struct VolumeEvents(Arc<Shared>);

impl IAudioEndpointVolumeCallback_Impl for VolumeEvents_Impl {
    fn OnNotify(&self, data: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> windows::core::Result<()> {
        if let Some(d) = unsafe { data.as_ref() } {
            if let Ok(mut v) = self.0.volume.lock() {
                *v = Some(Level { pct: (d.fMasterVolume * 100.0).round() as u8, muted: d.bMuted.as_bool() });
            }
            post(self.0.hwnd as _, self.0.msg_volume, 0, 0);
        }
        Ok(())
    }
}

#[implement(IMMNotificationClient)]
struct DeviceEvents(Arc<Shared>);

impl IMMNotificationClient_Impl for DeviceEvents_Impl {
    fn OnDeviceStateChanged(&self, _: &PCWSTR, _: DEVICE_STATE) -> windows::core::Result<()> {
        post(self.0.hwnd as _, self.0.msg_devices, 0, 0);
        Ok(())
    }
    fn OnDeviceAdded(&self, _: &PCWSTR) -> windows::core::Result<()> {
        post(self.0.hwnd as _, self.0.msg_devices, 0, 0);
        Ok(())
    }
    fn OnDeviceRemoved(&self, _: &PCWSTR) -> windows::core::Result<()> {
        post(self.0.hwnd as _, self.0.msg_devices, 0, 0);
        Ok(())
    }
    fn OnDefaultDeviceChanged(&self, flow: EDataFlow, role: ERole, _: &PCWSTR) -> windows::core::Result<()> {
        if flow == eRender && role == eMultimedia {
            post(self.0.hwnd as _, self.0.msg_devices, 1, 0);
        }
        Ok(())
    }
    fn OnPropertyValueChanged(&self, _: &PCWSTR, _: &PROPERTYKEY) -> windows::core::Result<()> {
        Ok(())
    }
}

pub struct Audio {
    pub shared: Arc<Shared>,
    enumerator: Option<IMMDeviceEnumerator>,
    endpoint: Option<IAudioEndpointVolume>,
    volume_cb: Option<IAudioEndpointVolumeCallback>,
    device_cb: Option<IMMNotificationClient>,
}

impl Audio {
    /// Must be called on a thread with COM initialised (the UI thread).
    pub fn start(hwnd: usize, msg_volume: u32, msg_devices: u32) -> Self {
        let shared = Arc::new(Shared { volume: Mutex::new(None), hwnd, msg_volume, msg_devices });
        let mut a = Self { shared, enumerator: None, endpoint: None, volume_cb: None, device_cb: None };
        unsafe {
            a.enumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok();
            if let Some(e) = &a.enumerator {
                let cb: IMMNotificationClient = DeviceEvents(a.shared.clone()).into();
                if e.RegisterEndpointNotificationCallback(&cb).is_ok() {
                    a.device_cb = Some(cb);
                }
            }
        }
        a.bind_default();
        a
    }

    /// (Re)attaches the volume callback to the current default output.
    pub fn bind_default(&mut self) {
        unsafe {
            if let (Some(ep), Some(cb)) = (&self.endpoint, &self.volume_cb) {
                let _ = ep.UnregisterControlChangeNotify(cb);
            }
            self.endpoint = None;
            let Some(e) = &self.enumerator else { return };
            let Ok(dev) = e.GetDefaultAudioEndpoint(eRender, eMultimedia) else { return };
            let Ok(ep) = dev.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) else { return };
            let cb: IAudioEndpointVolumeCallback = VolumeEvents(self.shared.clone()).into();
            if ep.RegisterControlChangeNotify(&cb).is_ok() {
                self.volume_cb = Some(cb);
            }
            self.endpoint = Some(ep);
        }
    }

    pub fn take_volume(&self) -> Option<Level> {
        self.shared.volume.lock().ok()?.take()
    }

    /// Level (0 to 100) and mute of the current output.
    pub fn volume(&self) -> Option<(u8, bool)> {
        let ep = self.endpoint.as_ref()?;
        unsafe { Some(((ep.GetMasterVolumeLevelScalar().ok()? * 100.0).round() as u8, ep.GetMute().ok()?.as_bool())) }
    }

    /// Sets the level, 0 to 1, and unmutes when it is not zero.
    pub fn set_volume(&self, to: f32) {
        let Some(ep) = self.endpoint.as_ref() else { return };
        unsafe {
            let _ = ep.SetMasterVolumeLevelScalar(to.clamp(0.0, 1.0), std::ptr::null());
            if to > 0.0 && ep.GetMute().is_ok_and(|m| m.as_bool()) {
                let _ = ep.SetMute(BOOL::from(false), std::ptr::null());
            }
        }
    }

    pub fn outputs(&self) -> Vec<AudioOut> {
        let mut out = Vec::new();
        unsafe {
            let Some(e) = &self.enumerator else { return out };
            let default_id = e.GetDefaultAudioEndpoint(eRender, eMultimedia).ok().and_then(|d| d.GetId().ok()).map(|p| take_pwstr(p)).unwrap_or_default();
            let Ok(list) = e.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) else { return out };
            let n = list.GetCount().unwrap_or(0);
            for i in 0..n.min(12) {
                let Ok(dev) = list.Item(i) else { continue };
                let id = dev.GetId().map(|p| take_pwstr(p)).unwrap_or_default();
                let (name, kind) = describe(&dev);
                out.push(AudioOut { default: id == default_id, id, name, kind: Some(kind) });
            }
        }
        out.sort_by_key(|o| !o.default);
        out
    }

    pub fn default_output(&self) -> Option<(String, DeviceKind)> {
        unsafe {
            let dev = self.enumerator.as_ref()?.GetDefaultAudioEndpoint(eRender, eMultimedia).ok()?;
            Some(describe(&dev))
        }
    }

    /// The microphones Windows hands out: the default one, and the one for
    /// calls, which can be another device.
    fn mics(&self) -> Vec<IMMDevice> {
        let Some(en) = self.enumerator.as_ref() else { return Vec::new() };
        [eConsole, eCommunications].into_iter().filter_map(|role| unsafe { en.GetDefaultAudioEndpoint(eCapture, role).ok() }).collect()
    }

    /// The full name of the default microphone, or nothing without one.
    pub fn mic_name(&self) -> String {
        let Some(dev) = self.mics().into_iter().next() else { return String::new() };
        full_name(&dev)
    }

    pub fn mic_muted(&self) -> Option<bool> {
        unsafe {
            let ep = self.mics().first()?.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None).ok()?;
            Some(ep.GetMute().ok()?.as_bool())
        }
    }

    /// Mutes or opens every microphone in use, so no call keeps listening.
    pub fn toggle_mic(&self) -> Option<bool> {
        let now = !self.mic_muted()?;
        for dev in self.mics() {
            unsafe {
                if let Ok(ep) = dev.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) {
                    ep.SetMute(BOOL::from(now), std::ptr::null()).ok()?;
                }
            }
        }
        Some(now)
    }
}

impl Drop for Audio {
    fn drop(&mut self) {
        unsafe {
            if let (Some(ep), Some(cb)) = (&self.endpoint, &self.volume_cb) {
                let _ = ep.UnregisterControlChangeNotify(cb);
            }
            if let (Some(e), Some(cb)) = (&self.enumerator, &self.device_cb) {
                let _ = e.UnregisterEndpointNotificationCallback(cb);
            }
        }
    }
}

unsafe fn take_pwstr(p: windows::core::PWSTR) -> String {
    let s = unsafe { p.to_string().unwrap_or_default() };
    unsafe { CoTaskMemFree(Some(p.0 as *const _)) };
    s
}

fn full_name(dev: &IMMDevice) -> String {
    unsafe {
        dev.OpenPropertyStore(STGM_READ)
            .and_then(|s| s.GetValue(&PKEY_Device_FriendlyName))
            .and_then(|v| PropVariantToStringAlloc(&v))
            .map(|p| take_pwstr(p))
            .unwrap_or_default()
    }
}

fn describe(dev: &IMMDevice) -> (String, DeviceKind) {
    unsafe {
        let Ok(store) = dev.OpenPropertyStore(STGM_READ) else { return ("Audio".into(), DeviceKind::Speaker) };
        let name = store
            .GetValue(&PKEY_Device_FriendlyName)
            .ok()
            .and_then(|v| PropVariantToStringAlloc(&v).ok())
            .map(|p| take_pwstr(p))
            .unwrap_or_else(|| "Audio".into());
        let form = store.GetValue(&PKEY_AudioEndpoint_FormFactor).ok().and_then(|v| PropVariantToUInt32(&v).ok()).unwrap_or(0);
        let lower = name.to_lowercase();
        let kind = if lower.contains("bluetooth") || lower.contains("buds") || lower.contains("airpods") || lower.contains("hands-free") {
            DeviceKind::Bluetooth
        } else {
            match form {
                3 | 5 => DeviceKind::Headphones,
                9 => DeviceKind::Display,
                _ => DeviceKind::Speaker,
            }
        };
        // "Speakers (Realtek(R) Audio)" reads better as "Speakers".
        let short = match name.find(" (") {
            Some(i) if i > 2 => name[..i].to_string(),
            _ => name.clone(),
        };
        (short, kind)
    }
}

/// Makes `id` the default output for every role. Uses the IPolicyConfig
/// interface that Windows' own sound settings use; it has no public header,
/// so the call goes through its vtable by position.
pub fn set_default_output(id: &str) -> bool {
    use windows_sys::Win32::System::Com::{CLSCTX_ALL as SYS_CLSCTX_ALL, CoCreateInstance as SysCoCreate};
    const CLSID_POLICY_CONFIG: windows_sys::core::GUID = windows_sys::core::GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);
    const IID_POLICY_CONFIG: windows_sys::core::GUID = windows_sys::core::GUID::from_u128(0xf8679f50_850a_41cf_9c72_430f290290c8);
    type SetDefault = unsafe extern "system" fn(*mut core::ffi::c_void, *const u16, u32) -> i32;
    type Release = unsafe extern "system" fn(*mut core::ffi::c_void) -> u32;
    let wid = super::util::wide(id);
    unsafe {
        let mut obj: *mut core::ffi::c_void = std::ptr::null_mut();
        if SysCoCreate(&CLSID_POLICY_CONFIG, std::ptr::null_mut(), SYS_CLSCTX_ALL, &IID_POLICY_CONFIG, &mut obj) < 0 || obj.is_null() {
            return false;
        }
        let vtbl = *(obj as *const *const usize);
        let set: SetDefault = std::mem::transmute(*vtbl.add(13));
        let release: Release = std::mem::transmute(*vtbl.add(2));
        let mut ok = true;
        for role in 0..3u32 {
            ok &= set(obj, wid.as_ptr(), role) >= 0;
        }
        release(obj);
        ok
    }
}
