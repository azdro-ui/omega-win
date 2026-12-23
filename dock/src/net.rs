//! Network state for the pill's network icon (what Zebar's network provider gave tray.js): the interface that carries
//! the default route, Wi-Fi signal and SSID, or Ethernet's name. Read on demand (fast: no handles to other processes);
//! interface changes wake the UI through NotifyIpInterfaceChange.

use windows::{
    core::*,
    Win32::Foundation::*,
    Win32::NetworkManagement::IpHelper::*,
    Win32::NetworkManagement::Ndis::IfOperStatusUp,
    Win32::NetworkManagement::WiFi::*,
    Win32::Networking::WinSock::*,
};

#[derive(Clone, Debug, PartialEq)]
pub enum Net {
    Off,
    /// signal bars 0..3, SSID
    Wifi(u8, String),
    Ethernet(String),
    /// linked to the router (this network), but nothing beyond it answers; true: a page of its own asks for a sign-in
    NoInternet(String, bool),
}

impl Net {
    pub fn icon(&self) -> String {
        match self { Net::Off | Net::NoInternet(..) => "net-off".into(), Net::Wifi(b, _) => format!("wifi{b}"), Net::Ethernet(_) => "ethernet".into() }
    }
    /// tray.js renderNet's tooltip.
    pub fn tip(&self) -> String {
        match self {
            Net::Off => "Sem conexão".into(),
            Net::NoInternet(n, true) => format!("{n} · entre na rede para usar a internet"),
            Net::NoInternet(n, false) => format!("{n} · sem internet"),
            Net::Wifi(_, ssid) if !ssid.is_empty() => format!("Wi-Fi: {ssid}"),
            Net::Wifi(..) => "Wi-Fi".into(),
            Net::Ethernet(n) => if n.is_empty() { "Ethernet".into() } else { n.clone() },
        }
    }
}

/// tray.js: > 75% three arcs, > 50% two, > 25% one.
pub fn bars(signal: u32) -> u8 { if signal > 75 { 3 } else if signal > 50 { 2 } else if signal > 25 { 1 } else { 0 } }

/// The link and, over it, whether Windows reaches the internet (its own check, the one behind the taskbar's globe): a
/// router with its line down is still a link (2026-12-23: the dock showed it as connected).
pub fn read() -> Net {
    let mut hint = NL_NETWORK_CONNECTIVITY_HINT::default();
    let level = if unsafe { GetNetworkConnectivityHint(&mut hint) }.is_ok() { hint.ConnectivityLevel } else { NetworkConnectivityLevelHintUnknown };
    beyond(link(), level)
}
pub fn beyond(link: Net, level: NL_NETWORK_CONNECTIVITY_LEVEL_HINT) -> Net {
    let ask = level == NetworkConnectivityLevelHintConstrainedInternetAccess;
    let none = level == NetworkConnectivityLevelHintNone || level == NetworkConnectivityLevelHintLocalAccess;
    if link == Net::Off || !(ask || none) { link } else { Net::NoInternet(link.tip(), ask) }
}
fn link() -> Net {
    unsafe {
        let flags = GAA_FLAG_INCLUDE_GATEWAYS | GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER;
        let mut len = 16 * 1024u32;
        let mut buf: Vec<u64> = Vec::new(); // u64: the list needs 8-byte alignment
        for _ in 0..3 {
            buf.resize((len as usize).div_ceil(8), 0);
            let rc = GetAdaptersAddresses(AF_UNSPEC.0 as u32, flags, None, Some(buf.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH), &mut len);
            if rc == ERROR_BUFFER_OVERFLOW.0 { continue; }
            if rc != 0 { return Net::Off; }
            // the first adapter that is up and has a gateway carries the default route
            let mut p = buf.as_ptr() as *const IP_ADAPTER_ADDRESSES_LH;
            while !p.is_null() {
                let a = &*p;
                if a.OperStatus == IfOperStatusUp && !a.FirstGatewayAddress.is_null() {
                    return if a.IfType == IF_TYPE_IEEE80211 {
                        let (signal, ssid) = wifi(a.AdapterName).unwrap_or((100, String::new()));
                        Net::Wifi(bars(signal), ssid)
                    } else {
                        Net::Ethernet(a.FriendlyName.to_string().unwrap_or_default())
                    };
                }
                p = a.Next;
            }
            return Net::Off;
        }
        Net::Off
    }
}

/// Signal quality (0..100) and SSID of the Wi-Fi interface named `adapter` ("{GUID}").
unsafe fn wifi(adapter: PSTR) -> Option<(u32, String)> {
    let guid = GUID::try_from(unsafe { adapter.to_string() }.ok()?.trim_matches(|c| c == '{' || c == '}')).ok()?;
    let (mut ver, mut h) = (0u32, HANDLE::default());
    if unsafe { WlanOpenHandle(2, None, &mut ver, &mut h) } != 0 { return None; }
    let mut size = 0u32;
    let mut data: *mut core::ffi::c_void = std::ptr::null_mut();
    let rc = unsafe { WlanQueryInterface(h, &guid, wlan_intf_opcode_current_connection, None, &mut size, &mut data, None) };
    let out = (rc == 0 && !data.is_null()).then(|| {
        let c = unsafe { &*(data as *const WLAN_CONNECTION_ATTRIBUTES) };
        let ssid = &c.wlanAssociationAttributes.dot11Ssid;
        let n = (ssid.uSSIDLength as usize).min(ssid.ucSSID.len());
        (c.wlanAssociationAttributes.wlanSignalQuality, String::from_utf8_lossy(&ssid.ucSSID[..n]).into_owned())
    });
    unsafe {
        if !data.is_null() { WlanFreeMemory(data); }
        WlanCloseHandle(h, None);
    }
    out
}

/// Calls `wake` whenever an interface changes (connected, disconnected, new address). Keep the handle alive.
pub struct Watch(HANDLE, HANDLE);

impl Watch {
    pub fn start(wake: fn()) -> Option<Watch> {
        unsafe extern "system" fn cb(ctx: *const core::ffi::c_void, _: *const MIB_IPINTERFACE_ROW, _: MIB_NOTIFICATION_TYPE) {
            let wake: fn() = unsafe { std::mem::transmute(ctx) };
            wake();
        }
        unsafe extern "system" fn reach(ctx: *const core::ffi::c_void, _: NL_NETWORK_CONNECTIVITY_HINT) {
            let wake: fn() = unsafe { std::mem::transmute(ctx) };
            wake();
        }
        let (mut h, mut r) = (HANDLE::default(), HANDLE::default());
        unsafe { let _ = NotifyNetworkConnectivityHintChange(Some(reach), Some(wake as *const core::ffi::c_void), false, &mut r); }
        unsafe { NotifyIpInterfaceChange(AF_UNSPEC, Some(cb), Some(wake as *const core::ffi::c_void), false, &mut h).ok().ok()?; }
        Some(Watch(h, r))
    }
}

impl Drop for Watch {
    fn drop(&mut self) { unsafe { for h in [self.0, self.1] { if !h.is_invalid() { let _ = CancelMibChangeNotify2(h); } } } }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bars_and_tips_like_tray_js() {
        assert_eq!([bars(100), bars(76), bars(75), bars(51), bars(26), bars(25), bars(0)], [3, 3, 2, 2, 1, 0, 0]);
        assert_eq!(Net::Wifi(2, "Casa".into()).tip(), "Wi-Fi: Casa");
        assert_eq!(Net::Wifi(2, "Casa".into()).icon(), "wifi2");
        assert_eq!(Net::Off.tip(), "Sem conexão");
        assert_eq!(Net::Ethernet(String::new()).tip(), "Ethernet");
    }
    #[test]
    fn a_link_without_internet_says_so() {
        let casa = || Net::Wifi(3, "Casa".into());
        assert_eq!(beyond(casa(), NetworkConnectivityLevelHintInternetAccess), casa());
        assert_eq!(beyond(casa(), NetworkConnectivityLevelHintUnknown), casa());
        assert_eq!(beyond(casa(), NetworkConnectivityLevelHintLocalAccess).tip(), "Wi-Fi: Casa · sem internet");
        assert!(matches!(beyond(casa(), NetworkConnectivityLevelHintConstrainedInternetAccess), Net::NoInternet(_, true)));
        assert_eq!(beyond(Net::Off, NetworkConnectivityLevelHintNone), Net::Off);
    }
    #[test]
    fn reads_without_failing() { let _ = read(); }
}
