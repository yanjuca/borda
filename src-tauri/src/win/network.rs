use crate::win::com::ComGuard;
use once_cell::sync::Lazy;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::ffi::OsStr;
use std::net::Ipv4Addr;
use std::os::windows::ffi::OsStrExt;
use std::time::Instant;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{ERROR_BUFFER_OVERFLOW, HANDLE, HWND, NO_ERROR};
use windows::Win32::NetworkManagement::IpHelper::{
    GetAdaptersAddresses, GetIfEntry2, GAA_FLAG_INCLUDE_GATEWAYS, IP_ADAPTER_ADDRESSES_LH,
    MIB_IF_ROW2,
};
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::NetworkManagement::WiFi::{
    dot11_BSS_type_infrastructure, wlan_connection_mode_profile, WlanCloseHandle, WlanConnect,
    WlanDisconnect, WlanEnumInterfaces, WlanFreeMemory, WlanGetAvailableNetworkList,
    WlanOpenHandle, WlanScan, WlanSetProfile, DOT11_SSID, WLAN_AVAILABLE_NETWORK_CONNECTED,
    WLAN_AVAILABLE_NETWORK_HAS_PROFILE, WLAN_AVAILABLE_NETWORK_LIST, WLAN_CONNECTION_PARAMETERS,
    WLAN_INTERFACE_INFO_LIST,
};
use windows::Win32::Networking::WinSock::{AF_INET, SOCKADDR_IN};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

const IF_TYPE_ETHERNET_CSMACD: u32 = 6;
const IF_TYPE_IEEE80211: u32 = 71;
const IF_TYPE_SOFTWARE_LOOPBACK: u32 = 24;
const MAX_PLAUSIBLE_SPEED_BPS: u64 = 1_000_000_000_000; // 1 Tbps cap (filters NDIS_LINK_SPEED_UNKNOWN = u64::MAX)

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NetworkState {
    pub connected: bool,
    pub connection_type: String,
    pub adapter_name: String,
    pub description: String,
    pub ipv4: String,
    pub link_speed_mbps: u64,
    pub rx_bytes_per_sec: u64,
    pub tx_bytes_per_sec: u64,
    pub total_rx_bytes: u64,
    pub total_tx_bytes: u64,
}

struct PrevTraffic {
    luid: u64,
    rx: u64,
    tx: u64,
    last_rx_rate: u64,
    last_tx_rate: u64,
    at: Instant,
}

static PREV_TRAFFIC: Lazy<Mutex<Option<PrevTraffic>>> = Lazy::new(|| Mutex::new(None));

pub fn get_network_state() -> NetworkState {
    unsafe {
        let mut buf_len: u32 = 16 * 1024;
        let mut buf = vec![0u8; buf_len as usize];

        let mut ret = GetAdaptersAddresses(
            AF_INET.0 as u32,
            GAA_FLAG_INCLUDE_GATEWAYS,
            None,
            Some(buf.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH),
            &mut buf_len,
        );

        if ret == ERROR_BUFFER_OVERFLOW.0 {
            buf.resize(buf_len as usize, 0);
            ret = GetAdaptersAddresses(
                AF_INET.0 as u32,
                GAA_FLAG_INCLUDE_GATEWAYS,
                None,
                Some(buf.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH),
                &mut buf_len,
            );
        }

        if ret != NO_ERROR.0 {
            return disconnected_state();
        }

        let mut best: Option<(i32, NetworkState, u64)> = None;
        let mut ptr = buf.as_ptr() as *const IP_ADAPTER_ADDRESSES_LH;

        while !ptr.is_null() {
            let adapter = &*ptr;
            ptr = adapter.Next;

            if adapter.OperStatus != IfOperStatusUp {
                continue;
            }
            if adapter.IfType == IF_TYPE_SOFTWARE_LOOPBACK {
                continue;
            }

            let adapter_name = adapter.FriendlyName.to_string().unwrap_or_default();
            let description = adapter.Description.to_string().unwrap_or_default();
            let desc_lower = description.to_lowercase();
            let is_virtual = desc_lower.contains("virtual")
                || desc_lower.contains("hyper-v")
                || desc_lower.contains("vmware")
                || desc_lower.contains("virtualbox")
                || desc_lower.contains("wsl")
                || desc_lower.contains("loopback")
                || desc_lower.contains("tap-")
                || desc_lower.contains("wintun");

            let mut ipv4 = String::new();
            let mut unicast = adapter.FirstUnicastAddress;
            while !unicast.is_null() {
                let ua = &*unicast;
                unicast = ua.Next;
                if !ua.Address.lpSockaddr.is_null() {
                    let sa = &*(ua.Address.lpSockaddr as *const SOCKADDR_IN);
                    if sa.sin_family == AF_INET {
                        let bytes = sa.sin_addr.S_un.S_addr.to_ne_bytes();
                        let ip = Ipv4Addr::from(bytes);
                        if !ip.is_loopback() && !ip.is_link_local() {
                            ipv4 = ip.to_string();
                            break;
                        }
                    }
                }
            }

            if ipv4.is_empty() {
                continue;
            }

            let has_gateway = !adapter.FirstGatewayAddress.is_null();
            let conn_type = if adapter.IfType == IF_TYPE_IEEE80211 {
                "wifi"
            } else if adapter.IfType == IF_TYPE_ETHERNET_CSMACD {
                "ethernet"
            } else {
                "ethernet"
            };

            let mut row = MIB_IF_ROW2 {
                InterfaceLuid: adapter.Luid,
                ..Default::default()
            };
            let (rx_total, tx_total, raw_speed_bps) = if GetIfEntry2(&mut row) == NO_ERROR {
                (row.InOctets, row.OutOctets, row.TransmitLinkSpeed)
            } else {
                (0, 0, adapter.TransmitLinkSpeed)
            };

            let link_speed_mbps = if raw_speed_bps == u64::MAX || raw_speed_bps > MAX_PLAUSIBLE_SPEED_BPS {
                0
            } else {
                raw_speed_bps / 1_000_000
            };

            let mut score = 0;
            if has_gateway {
                score += 100;
            }
            if !is_virtual {
                score += 50;
            }
            if conn_type == "ethernet" {
                score += 10;
            } else if conn_type == "wifi" {
                score += 8;
            }

            let luid_val = adapter.Luid.Value;
            let state = NetworkState {
                connected: true,
                connection_type: conn_type.to_string(),
                adapter_name,
                description,
                ipv4,
                link_speed_mbps,
                rx_bytes_per_sec: 0,
                tx_bytes_per_sec: 0,
                total_rx_bytes: rx_total,
                total_tx_bytes: tx_total,
            };

            if best.as_ref().map(|b| score > b.0).unwrap_or(true) {
                best = Some((score, state, luid_val));
            }
        }

        if let Some((_, mut st, luid_val)) = best {
            let now = Instant::now();
            let mut prev_guard = PREV_TRAFFIC.lock();
            if let Some(prev) = prev_guard.as_mut() {
                if prev.luid == luid_val {
                    let dt = now.duration_since(prev.at).as_secs_f64();
                    if dt >= 0.25 {
                        let drx = st.total_rx_bytes.saturating_sub(prev.rx);
                        let dtx = st.total_tx_bytes.saturating_sub(prev.tx);
                        let rx_rate = (drx as f64 / dt) as u64;
                        let tx_rate = (dtx as f64 / dt) as u64;
                        st.rx_bytes_per_sec = rx_rate;
                        st.tx_bytes_per_sec = tx_rate;
                        prev.rx = st.total_rx_bytes;
                        prev.tx = st.total_tx_bytes;
                        prev.last_rx_rate = rx_rate;
                        prev.last_tx_rate = tx_rate;
                        prev.at = now;
                    } else {
                        // Return cached rate without resetting sample timestamp (zero 0 B/s flicker)
                        st.rx_bytes_per_sec = prev.last_rx_rate;
                        st.tx_bytes_per_sec = prev.last_tx_rate;
                    }
                    return st;
                }
            }
            *prev_guard = Some(PrevTraffic {
                luid: luid_val,
                rx: st.total_rx_bytes,
                tx: st.total_tx_bytes,
                last_rx_rate: 0,
                last_tx_rate: 0,
                at: now,
            });
            return st;
        }
    }

    disconnected_state()
}

fn disconnected_state() -> NetworkState {
    NetworkState {
        connected: false,
        connection_type: "disconnected".to_string(),
        adapter_name: "Sem conexão".to_string(),
        description: "Nenhuma interface ativa".to_string(),
        ipv4: "—".to_string(),
        link_speed_mbps: 0,
        rx_bytes_per_sec: 0,
        tx_bytes_per_sec: 0,
        total_rx_bytes: 0,
        total_tx_bytes: 0,
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WifiNetwork {
    pub ssid: String,
    pub signal_quality: u32,
    pub secured: bool,
    pub connected: bool,
    pub has_profile: bool,
    pub profile_name: String,
}

fn wide_null(s: &str) -> Vec<u16> {
    OsStr::new(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

fn build_wlan_profile_xml(ssid: &str, password: Option<&str>, secured: bool) -> String {
    let escaped_ssid = xml_escape(ssid);
    let hex_ssid: String = ssid.as_bytes().iter().map(|b| format!("{:02X}", b)).collect();

    if secured {
        let key = xml_escape(password.unwrap_or(""));
        format!(
            r#"<?xml version="1.0"?>
<WLANProfile xmlns="http://www.microsoft.com/networking/WLAN/profile/v1">
  <name>{name}</name>
  <SSIDConfig>
    <SSID>
      <hex>{hex}</hex>
      <name>{name}</name>
    </SSID>
  </SSIDConfig>
  <connectionType>ESS</connectionType>
  <connectionMode>auto</connectionMode>
  <MSM>
    <security>
      <authEncryption>
        <authentication>WPA2PSK</authentication>
        <encryption>AES</encryption>
        <useOneX>false</useOneX>
      </authEncryption>
      <sharedKey>
        <keyType>passPhrase</keyType>
        <protected>false</protected>
        <keyMaterial>{key}</keyMaterial>
      </sharedKey>
    </security>
  </MSM>
</WLANProfile>"#,
            name = escaped_ssid,
            hex = hex_ssid,
            key = key
        )
    } else {
        format!(
            r#"<?xml version="1.0"?>
<WLANProfile xmlns="http://www.microsoft.com/networking/WLAN/profile/v1">
  <name>{name}</name>
  <SSIDConfig>
    <SSID>
      <hex>{hex}</hex>
      <name>{name}</name>
    </SSID>
  </SSIDConfig>
  <connectionType>ESS</connectionType>
  <connectionMode>manual</connectionMode>
  <MSM>
    <security>
      <authEncryption>
        <authentication>open</authentication>
        <encryption>none</encryption>
        <useOneX>false</useOneX>
      </authEncryption>
    </security>
  </MSM>
</WLANProfile>"#,
            name = escaped_ssid,
            hex = hex_ssid
        )
    }
}

pub fn get_wifi_networks(trigger_scan: bool) -> Vec<WifiNetwork> {
    unsafe {
        let mut negotiated_version: u32 = 0;
        let mut client_handle = HANDLE::default();
        if WlanOpenHandle(2, None, &mut negotiated_version, &mut client_handle) != NO_ERROR.0 {
            return Vec::new();
        }

        let mut iface_list_ptr: *mut WLAN_INTERFACE_INFO_LIST = std::ptr::null_mut();
        if WlanEnumInterfaces(client_handle, None, &mut iface_list_ptr) != NO_ERROR.0
            || iface_list_ptr.is_null()
        {
            let _ = WlanCloseHandle(client_handle, None);
            return Vec::new();
        }

        let iface_count = (*iface_list_ptr).dwNumberOfItems as usize;
        let ifaces = std::slice::from_raw_parts(
            (*iface_list_ptr).InterfaceInfo.as_ptr(),
            iface_count,
        );

        let mut dedup: HashMap<String, WifiNetwork> = HashMap::new();

        for iface in ifaces {
            let guid = iface.InterfaceGuid;
            if trigger_scan {
                let _ = WlanScan(client_handle, &guid, None, None, None);
            }

            let mut net_list_ptr: *mut WLAN_AVAILABLE_NETWORK_LIST = std::ptr::null_mut();
            if WlanGetAvailableNetworkList(client_handle, &guid, 0, None, &mut net_list_ptr)
                == NO_ERROR.0
                && !net_list_ptr.is_null()
            {
                let count = (*net_list_ptr).dwNumberOfItems as usize;
                let networks = std::slice::from_raw_parts(
                    (*net_list_ptr).Network.as_ptr(),
                    count,
                );

                for net in networks {
                    let ssid_len = (net.dot11Ssid.uSSIDLength as usize)
                        .min(net.dot11Ssid.ucSSID.len());
                    if ssid_len == 0 {
                        continue;
                    }
                    let ssid = String::from_utf8_lossy(&net.dot11Ssid.ucSSID[..ssid_len])
                        .trim()
                        .to_string();
                    if ssid.is_empty() {
                        continue;
                    }

                    let prof_end = net
                        .strProfileName
                        .iter()
                        .position(|&c| c == 0)
                        .unwrap_or(net.strProfileName.len());
                    let profile_name =
                        String::from_utf16_lossy(&net.strProfileName[..prof_end])
                            .trim()
                            .to_string();

                    let connected = (net.dwFlags & WLAN_AVAILABLE_NETWORK_CONNECTED) != 0;
                    let has_profile =
                        (net.dwFlags & WLAN_AVAILABLE_NETWORK_HAS_PROFILE) != 0
                            || !profile_name.is_empty();
                    let secured = net.bSecurityEnabled.as_bool();
                    let signal_quality = net.wlanSignalQuality;

                    let key = ssid.to_lowercase();
                    dedup
                        .entry(key)
                        .and_modify(|existing| {
                            if connected {
                                existing.connected = true;
                            }
                            if has_profile && !existing.has_profile {
                                existing.has_profile = true;
                                existing.profile_name = profile_name.clone();
                            }
                            if signal_quality > existing.signal_quality {
                                existing.signal_quality = signal_quality;
                            }
                        })
                        .or_insert(WifiNetwork {
                            ssid,
                            signal_quality,
                            secured,
                            connected,
                            has_profile,
                            profile_name,
                        });
                }

                WlanFreeMemory(net_list_ptr as *const _);
            }
        }

        WlanFreeMemory(iface_list_ptr as *const _);
        let _ = WlanCloseHandle(client_handle, None);

        let mut list: Vec<WifiNetwork> = dedup.into_values().collect();
        list.sort_by(|a, b| {
            b.connected
                .cmp(&a.connected)
                .then(b.has_profile.cmp(&a.has_profile))
                .then(b.signal_quality.cmp(&a.signal_quality))
                .then(a.ssid.to_lowercase().cmp(&b.ssid.to_lowercase()))
        });
        list
    }
}

pub fn connect_wifi(
    ssid: &str,
    profile_name: Option<&str>,
    password: Option<&str>,
    secured: bool,
) -> Result<(), String> {
    if ssid.trim().is_empty() {
        return Err("SSID inválido".to_string());
    }

    unsafe {
        let mut negotiated_version: u32 = 0;
        let mut client_handle = HANDLE::default();
        if WlanOpenHandle(2, None, &mut negotiated_version, &mut client_handle) != NO_ERROR.0 {
            return Err("Falha ao abrir serviço WLAN do Windows".to_string());
        }

        let mut iface_list_ptr: *mut WLAN_INTERFACE_INFO_LIST = std::ptr::null_mut();
        if WlanEnumInterfaces(client_handle, None, &mut iface_list_ptr) != NO_ERROR.0
            || iface_list_ptr.is_null()
        {
            let _ = WlanCloseHandle(client_handle, None);
            return Err("Nenhum adaptador Wi-Fi encontrado".to_string());
        }

        let iface_count = (*iface_list_ptr).dwNumberOfItems as usize;
        if iface_count == 0 {
            WlanFreeMemory(iface_list_ptr as *const _);
            let _ = WlanCloseHandle(client_handle, None);
            return Err("Nenhum adaptador Wi-Fi ativo".to_string());
        }

        let guid = (*iface_list_ptr).InterfaceInfo[0].InterfaceGuid;
        WlanFreeMemory(iface_list_ptr as *const _);

        let target_profile = match profile_name.filter(|p| !p.trim().is_empty()) {
            Some(existing) => existing.to_string(),
            None => {
                if secured && password.unwrap_or("").len() < 8 {
                    let _ = WlanCloseHandle(client_handle, None);
                    return Err("A senha Wi-Fi precisa ter pelo menos 8 caracteres".to_string());
                }
                let xml = build_wlan_profile_xml(ssid, password, secured);
                let xml_w = wide_null(&xml);
                let mut reason_code: u32 = 0;
                let set_ret = WlanSetProfile(
                    client_handle,
                    &guid,
                    0,
                    PCWSTR(xml_w.as_ptr()),
                    PCWSTR::null(),
                    true,
                    None,
                    &mut reason_code,
                );
                if set_ret != NO_ERROR.0 {
                    let _ = WlanCloseHandle(client_handle, None);
                    return Err(format!("Falha ao registrar perfil Wi-Fi (código {})", set_ret));
                }
                ssid.to_string()
            }
        };

        let profile_w = wide_null(&target_profile);
        let mut dot11_ssid = DOT11_SSID::default();
        let bytes = ssid.as_bytes();
        let copy_len = bytes.len().min(dot11_ssid.ucSSID.len());
        dot11_ssid.uSSIDLength = copy_len as u32;
        dot11_ssid.ucSSID[..copy_len].copy_from_slice(&bytes[..copy_len]);

        let params = WLAN_CONNECTION_PARAMETERS {
            wlanConnectionMode: wlan_connection_mode_profile,
            strProfile: PCWSTR(profile_w.as_ptr()),
            pDot11Ssid: &mut dot11_ssid,
            pDesiredBssidList: std::ptr::null_mut(),
            dot11BssType: dot11_BSS_type_infrastructure,
            dwFlags: 0,
        };

        let ret = WlanConnect(client_handle, &guid, &params, None);
        let _ = WlanCloseHandle(client_handle, None);

        if ret != NO_ERROR.0 {
            return Err(format!("Não foi possível conectar a {} (código {})", ssid, ret));
        }
        Ok(())
    }
}

pub fn disconnect_wifi() -> Result<(), String> {
    unsafe {
        let mut negotiated_version: u32 = 0;
        let mut client_handle = HANDLE::default();
        if WlanOpenHandle(2, None, &mut negotiated_version, &mut client_handle) != NO_ERROR.0 {
            return Err("Falha ao abrir serviço WLAN".to_string());
        }
        let mut iface_list_ptr: *mut WLAN_INTERFACE_INFO_LIST = std::ptr::null_mut();
        if WlanEnumInterfaces(client_handle, None, &mut iface_list_ptr) != NO_ERROR.0
            || iface_list_ptr.is_null()
        {
            let _ = WlanCloseHandle(client_handle, None);
            return Err("Nenhum adaptador Wi-Fi encontrado".to_string());
        }
        let iface_count = (*iface_list_ptr).dwNumberOfItems as usize;
        if iface_count > 0 {
            let guid = (*iface_list_ptr).InterfaceInfo[0].InterfaceGuid;
            let _ = WlanDisconnect(client_handle, &guid, None);
        }
        WlanFreeMemory(iface_list_ptr as *const _);
        let _ = WlanCloseHandle(client_handle, None);
        Ok(())
    }
}

pub fn open_network_settings() {
    let _com = ComGuard::init_sta();
    let op: Vec<u16> = OsStr::new("open")
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let target: Vec<u16> = OsStr::new("ms-settings:network")
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    unsafe {
        let _ = ShellExecuteW(
            HWND::default(),
            PCWSTR(op.as_ptr()),
            PCWSTR(target.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
    }
}
