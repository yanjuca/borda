use crate::win::com::ComGuard;
use once_cell::sync::Lazy;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::ffi::OsStr;
use std::net::Ipv4Addr;
use std::os::windows::ffi::OsStrExt;
use std::time::Instant;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{ERROR_BUFFER_OVERFLOW, HWND, NO_ERROR};
use windows::Win32::NetworkManagement::IpHelper::{
    GetAdaptersAddresses, GetIfEntry2, GAA_FLAG_INCLUDE_GATEWAYS, IP_ADAPTER_ADDRESSES_LH,
    MIB_IF_ROW2,
};
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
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
