use crate::win::com::ComGuard;
use crate::win::icons::get_icon_for_path;
use crate::win::windows::get_process_exe_path;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use windows::core::{GUID, HRESULT, Interface, PCWSTR};
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{
    eCommunications, eConsole, eMultimedia, eRender, AudioSessionStateActive,
    AudioSessionStateExpired, IAudioSessionControl2, IAudioSessionManager2, IMMDevice,
    IMMDeviceEnumerator, ISimpleAudioVolume, MMDeviceEnumerator, DEVICE_STATE_ACTIVE, ERole,
};
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_ALL, STGM_READ};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioDevice {
    pub id: String,
    pub name: String,
    pub is_default: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppAudioSession {
    pub pid: u32,
    pub name: String,
    pub exe_path: String,
    pub volume: f32,
    pub muted: bool,
    pub icon_data_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioState {
    pub master_volume: f32,
    pub master_muted: bool,
    pub default_device_id: String,
    pub default_device_name: String,
    pub devices: Vec<AudioDevice>,
    pub sessions: Vec<AppAudioSession>,
}

fn empty_audio_state() -> AudioState {
    AudioState {
        master_volume: 0.0,
        master_muted: true,
        default_device_id: String::new(),
        default_device_name: "Sem dispositivo de áudio".to_string(),
        devices: Vec::new(),
        sessions: Vec::new(),
    }
}

fn device_id_string(dev: &IMMDevice) -> String {
    unsafe {
        if let Ok(pwstr) = dev.GetId() {
            let s = pwstr.to_string().unwrap_or_default();
            CoTaskMemFree(Some(pwstr.0 as *const _));
            return s;
        }
    }
    String::new()
}

fn device_friendly_name(dev: &IMMDevice) -> String {
    unsafe {
        if let Ok(store) = dev.OpenPropertyStore(STGM_READ) {
            if let Ok(val) = store.GetValue(&PKEY_Device_FriendlyName) {
                let s = val.to_string();
                if !s.is_empty() {
                    return s;
                }
            }
        }
    }
    "Dispositivo de Áudio".to_string()
}

fn friendly_name_from_exe(exe_path: &str, fallback: &str) -> String {
    if !fallback.trim().is_empty() && !fallback.contains('@') {
        return fallback.trim().to_string();
    }
    if let Some(stem) = Path::new(exe_path).file_stem().and_then(|s| s.to_str()) {
        let mut chars = stem.chars();
        if let Some(first) = chars.next() {
            return format!("{}{}", first.to_uppercase(), chars.as_str());
        }
    }
    "Aplicativo".to_string()
}

pub fn get_audio_state() -> Result<AudioState, String> {
    let _com = ComGuard::init_sta();
    unsafe {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).map_err(|e| e.to_string())?;

        // Return clean empty state when no audio output device is connected
        let Ok(default_dev) = enumerator.GetDefaultAudioEndpoint(eRender, eConsole) else {
            return Ok(empty_audio_state());
        };

        let default_device_id = device_id_string(&default_dev);
        let default_device_name = device_friendly_name(&default_dev);

        let endpoint_vol: IAudioEndpointVolume = default_dev
            .Activate(CLSCTX_ALL, None)
            .map_err(|e| e.to_string())?;
        let master_volume = endpoint_vol.GetMasterVolumeLevelScalar().unwrap_or(0.5);
        let master_muted = endpoint_vol
            .GetMute()
            .map(|b| b.as_bool())
            .unwrap_or(false);

        let mut devices = Vec::new();
        if let Ok(collection) = enumerator.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) {
            let count = collection.GetCount().unwrap_or(0);
            for i in 0..count {
                if let Ok(dev) = collection.Item(i) {
                    let id = device_id_string(&dev);
                    let name = device_friendly_name(&dev);
                    let is_default = id == default_device_id;
                    devices.push(AudioDevice {
                        id,
                        name,
                        is_default,
                    });
                }
            }
        }

        // Deduplicate sessions by PID, skipping Expired sessions and preferring Active sessions
        let mut session_map: HashMap<u32, (bool, AppAudioSession)> = HashMap::new();
        if let Ok(mgr) = default_dev.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) {
            if let Ok(sess_enum) = mgr.GetSessionEnumerator() {
                let count = sess_enum.GetCount().unwrap_or(0);
                for i in 0..count {
                    let Ok(ctrl) = sess_enum.GetSession(i) else {
                        continue;
                    };
                    if let Ok(state) = ctrl.GetState() {
                        if state == AudioSessionStateExpired {
                            continue;
                        }
                    }
                    let is_active_sess = ctrl
                        .GetState()
                        .map(|s| s == AudioSessionStateActive)
                        .unwrap_or(false);

                    let Ok(ctrl2) = ctrl.cast::<IAudioSessionControl2>() else {
                        continue;
                    };
                    if ctrl2.IsSystemSoundsSession() == windows::Win32::Foundation::S_OK {
                        continue;
                    }
                    let pid = ctrl2.GetProcessId().unwrap_or(0);
                    if pid == 0 || pid == std::process::id() {
                        continue;
                    }
                    let Ok(simple_vol) = ctrl.cast::<ISimpleAudioVolume>() else {
                        continue;
                    };
                    let volume = simple_vol.GetMasterVolume().unwrap_or(1.0);
                    let muted = simple_vol
                        .GetMute()
                        .map(|b| b.as_bool())
                        .unwrap_or(false);

                    let raw_name = ctrl
                        .GetDisplayName()
                        .ok()
                        .map(|p| {
                            let s = p.to_string().unwrap_or_default();
                            CoTaskMemFree(Some(p.0 as *const _));
                            s
                        })
                        .unwrap_or_default();

                    let exe_path = get_process_exe_path(pid);
                    if exe_path.is_empty() && raw_name.is_empty() {
                        continue;
                    }
                    let name = friendly_name_from_exe(&exe_path, &raw_name);
                    let icon_data_url = get_icon_for_path(&exe_path);

                    let should_replace = session_map
                        .get(&pid)
                        .map(|(was_active, _)| is_active_sess && !*was_active)
                        .unwrap_or(true);

                    if should_replace {
                        session_map.insert(
                            pid,
                            (
                                is_active_sess,
                                AppAudioSession {
                                    pid,
                                    name,
                                    exe_path,
                                    volume,
                                    muted,
                                    icon_data_url,
                                },
                            ),
                        );
                    }
                }
            }
        }

        let mut sessions: Vec<AppAudioSession> =
            session_map.into_values().map(|(_, s)| s).collect();
        sessions.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));

        Ok(AudioState {
            master_volume,
            master_muted,
            default_device_id,
            default_device_name,
            devices,
            sessions,
        })
    }
}

pub fn set_master_volume(volume: f32) -> Result<(), String> {
    let _com = ComGuard::init_sta();
    let clamped = volume.clamp(0.0, 1.0);
    unsafe {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).map_err(|e| e.to_string())?;
        let dev = enumerator
            .GetDefaultAudioEndpoint(eRender, eConsole)
            .map_err(|e| e.to_string())?;
        let endpoint_vol: IAudioEndpointVolume =
            dev.Activate(CLSCTX_ALL, None).map_err(|e| e.to_string())?;
        endpoint_vol
            .SetMasterVolumeLevelScalar(clamped, std::ptr::null())
            .map_err(|e| e.to_string())?;
        if clamped > 0.001 {
            let _ = endpoint_vol.SetMute(false, std::ptr::null());
        }
    }
    Ok(())
}

pub fn set_master_mute(muted: bool) -> Result<(), String> {
    let _com = ComGuard::init_sta();
    unsafe {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).map_err(|e| e.to_string())?;
        let dev = enumerator
            .GetDefaultAudioEndpoint(eRender, eConsole)
            .map_err(|e| e.to_string())?;
        let endpoint_vol: IAudioEndpointVolume =
            dev.Activate(CLSCTX_ALL, None).map_err(|e| e.to_string())?;
        endpoint_vol
            .SetMute(muted, std::ptr::null())
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

pub fn set_app_volume(target_pid: u32, volume: f32) -> Result<(), String> {
    let _com = ComGuard::init_sta();
    let clamped = volume.clamp(0.0, 1.0);
    unsafe {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).map_err(|e| e.to_string())?;
        let dev = enumerator
            .GetDefaultAudioEndpoint(eRender, eConsole)
            .map_err(|e| e.to_string())?;
        let mgr: IAudioSessionManager2 =
            dev.Activate(CLSCTX_ALL, None).map_err(|e| e.to_string())?;
        let sess_enum = mgr.GetSessionEnumerator().map_err(|e| e.to_string())?;
        let count = sess_enum.GetCount().unwrap_or(0);
        for i in 0..count {
            if let Ok(ctrl) = sess_enum.GetSession(i) {
                if let Ok(ctrl2) = ctrl.cast::<IAudioSessionControl2>() {
                    if ctrl2.GetProcessId().unwrap_or(0) == target_pid {
                        if let Ok(sv) = ctrl.cast::<ISimpleAudioVolume>() {
                            let _ = sv.SetMasterVolume(clamped, std::ptr::null());
                            if clamped > 0.001 {
                                let _ = sv.SetMute(false, std::ptr::null());
                            }
                        }
                    }
                }
            }
        }
    }
    Ok(())
}

pub fn set_app_mute(target_pid: u32, muted: bool) -> Result<(), String> {
    let _com = ComGuard::init_sta();
    unsafe {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).map_err(|e| e.to_string())?;
        let dev = enumerator
            .GetDefaultAudioEndpoint(eRender, eConsole)
            .map_err(|e| e.to_string())?;
        let mgr: IAudioSessionManager2 =
            dev.Activate(CLSCTX_ALL, None).map_err(|e| e.to_string())?;
        let sess_enum = mgr.GetSessionEnumerator().map_err(|e| e.to_string())?;
        let count = sess_enum.GetCount().unwrap_or(0);
        for i in 0..count {
            if let Ok(ctrl) = sess_enum.GetSession(i) {
                if let Ok(ctrl2) = ctrl.cast::<IAudioSessionControl2>() {
                    if ctrl2.GetProcessId().unwrap_or(0) == target_pid {
                        if let Ok(sv) = ctrl.cast::<ISimpleAudioVolume>() {
                            let _ = sv.SetMute(muted, std::ptr::null());
                        }
                    }
                }
            }
        }
    }
    Ok(())
}

const CLSID_POLICY_CONFIG_CLIENT: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);
const IID_IPOLICY_CONFIG: GUID = GUID::from_u128(0xf8679f50_850a_41cf_9c72_430f290290c8);

#[repr(C)]
struct IPolicyConfigVtbl {
    query_interface: unsafe extern "system" fn(
        *mut std::ffi::c_void,
        *const GUID,
        *mut *mut std::ffi::c_void,
    ) -> HRESULT,
    add_ref: unsafe extern "system" fn(*mut std::ffi::c_void) -> u32,
    release: unsafe extern "system" fn(*mut std::ffi::c_void) -> u32,
    _pad: [*const std::ffi::c_void; 10],
    set_default_endpoint:
        unsafe extern "system" fn(*mut std::ffi::c_void, PCWSTR, ERole) -> HRESULT,
}

#[repr(C)]
struct IPolicyConfigRaw {
    vtbl: *const IPolicyConfigVtbl,
}

pub fn set_default_audio_device(device_id: &str) -> Result<(), String> {
    let _com = ComGuard::init_sta();
    let wide: Vec<u16> = OsStr::new(device_id)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    unsafe {
        let mut raw_ptr: *mut std::ffi::c_void = std::ptr::null_mut();

        let hr = windows::Win32::System::Com::CoCreateInstance::<_, windows::core::IUnknown>(
            &CLSID_POLICY_CONFIG_CLIENT,
            None,
            CLSCTX_ALL,
        )
        .and_then(|unk| {
            let q = unk.query(&IID_IPOLICY_CONFIG, &mut raw_ptr);
            q.ok()
        });

        if hr.is_err() || raw_ptr.is_null() {
            return Err("Falha ao inicializar PolicyConfig do Windows".to_string());
        }

        let policy = &*(raw_ptr as *const IPolicyConfigRaw);
        let vtbl = &*policy.vtbl;
        let r1 = (vtbl.set_default_endpoint)(raw_ptr, PCWSTR(wide.as_ptr()), eConsole);
        let r2 = (vtbl.set_default_endpoint)(raw_ptr, PCWSTR(wide.as_ptr()), eMultimedia);
        let r3 = (vtbl.set_default_endpoint)(raw_ptr, PCWSTR(wide.as_ptr()), eCommunications);
        let _ = (vtbl.release)(raw_ptr);

        if r1.is_err() && r2.is_err() && r3.is_err() {
            return Err("Falha ao trocar dispositivo de áudio padrão".to_string());
        }
    }

    Ok(())
}
