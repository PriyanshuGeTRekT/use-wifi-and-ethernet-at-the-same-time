//! The internet connections this computer has right now.
use netdev::interface::types::InterfaceType;
use serde::Serialize;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    Ethernet,
    Wifi,
    /// A phone sharing its data over USB or Bluetooth.
    Phone,
    /// A SIM card or 4G/5G stick in this computer.
    Mobile,
    Other,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LinkInfo {
    /// Stays the same between restarts (adapter GUID on Windows, interface name elsewhere).
    pub id: String,
    #[serde(skip)]
    pub index: u32,
    pub name: String,
    pub detail: String,
    pub kind: Kind,
    pub ip: Ipv4Addr,
    #[serde(skip)]
    pub ip6: Option<Ipv6Addr>,
    pub gateway: Option<IpAddr>,
    #[serde(skip)]
    pub gateway_mac: Option<String>,
    pub dns: Vec<IpAddr>,
    pub link_mbps: u64,
    /// The one the system would use by itself.
    pub is_default: bool,
}

/// Names that belong to VPNs, virtual machines and other adapters that are not a connection of their own.
const VIRTUAL: &[&str] = &[
    "virtual", "vmware", "hyper-v", "vethernet", "vbox", "docker", "wsl", "tap-", "tun", "wintun", "wireguard", "vpn",
    "tailscale", "zerotier", "hamachi", "loopback", "bridge", "veth", "virbr", "utun", "awdl", "llw", "npcap", "teredo",
    "lanefuse",
];

pub fn is_virtual(name: &str, detail: &str) -> bool {
    let s = format!("{name} {detail}").to_lowercase();
    VIRTUAL.iter().any(|v| s.contains(v))
}

pub fn classify(t: InterfaceType, name: &str, detail: &str) -> Kind {
    let s = format!("{name} {detail}").to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| s.contains(w));
    if has(&["remote ndis", "rndis", "apple mobile device", "iphone", "android", "ipad", "samsung mobile", "bluetooth", "bnep", "usb0"])
        || name.starts_with("enx")
    {
        return Kind::Phone;
    }
    if matches!(t, InterfaceType::Wwan | InterfaceType::Wwanpp | InterfaceType::Wwanpp2 | InterfaceType::Wman)
        || has(&["mobile broadband", "wwan", "lte modem", "5g modem"])
    {
        return Kind::Mobile;
    }
    if matches!(t, InterfaceType::Wireless80211) || has(&["wi-fi", "wifi", "wireless", "802.11"]) || name.starts_with("wl") {
        return Kind::Wifi;
    }
    match t {
        InterfaceType::Ethernet | InterfaceType::GigabitEthernet | InterfaceType::FastEthernetT | InterfaceType::FastEthernetFx => {
            Kind::Ethernet
        }
        _ => Kind::Other,
    }
}

/// Every adapter that is up and has a way out to the internet.
pub fn discover() -> Vec<LinkInfo> {
    discover_all().0
}

/// The address the system itself would send from. Nothing is sent to find out.
fn own_choice() -> Option<IpAddr> {
    let s = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("1.1.1.1:53").ok()?;
    Some(s.local_addr().ok()?.ip())
}

/// The links, and the name of the VPN that the system's own traffic goes through, if there is one.
pub fn discover_all() -> (Vec<LinkInfo>, Option<String>) {
    let adapters = netdev::get_interfaces();
    let all = pick(&adapters);
    let vpn = own_choice().filter(|ip| !all.iter().any(|l| l.ip == *ip)).and_then(|ip| {
        let a = adapters.iter().find(|a| a.ipv4_addrs().iter().any(|x| *x == ip) && !a.is_loopback())?;
        let name = a.friendly_name.clone().unwrap_or_else(|| a.name.clone());
        // An ordinary adapter that is only just coming up is no VPN.
        (is_virtual(&format!("{name} {}", a.name), a.description.as_deref().unwrap_or("")) || a.gateway.is_none()).then_some(name)
    });
    (all, vpn)
}

fn pick(adapters: &[netdev::Interface]) -> Vec<LinkInfo> {
    let (virt, mut all): (Vec<_>, Vec<_>) = adapters
        .iter()
        .filter(|i| i.is_up() && !i.is_loopback())
        .filter_map(|i| {
            let ip = i.ipv4_addrs().into_iter().find(|a| !a.is_link_local() && !a.is_unspecified())?;
            let gw = i.gateway.as_ref();
            // An all-zero gateway means "no gateway": VirtualBox and similar host-only networks.
            let gateway = gw.and_then(|g| {
                let v4 = g.ipv4.iter().find(|a| !a.is_unspecified()).map(|a| IpAddr::V4(*a));
                v4.or_else(|| g.ipv6.first().map(|a| IpAddr::V6(*a)))
            });
            gateway?;
            let name = i.friendly_name.clone().unwrap_or_else(|| i.name.clone());
            let detail = i.description.clone().unwrap_or_default();
            let virt = is_virtual(&format!("{name} {}", i.name), &detail);
            let zero = "00:00:00:00:00:00";
            Some((virt, LinkInfo {
                id: i.name.clone(),
                index: i.index,
                kind: classify(i.if_type, &name, &detail),
                name,
                detail,
                ip,
                ip6: i.global_ipv6_addrs().into_iter().next(),
                gateway,
                gateway_mac: gw.map(|g| g.mac_addr.to_string().to_lowercase()).filter(|m| m != zero),
                dns: i.dns_servers.clone(),
                link_mbps: i.receive_speed.or(i.transmit_speed).filter(|s| *s < 1 << 40).unwrap_or(0) / 1_000_000,
                is_default: i.default,
            }))
        })
        .partition(|(virt, _)| *virt);
    // Inside a virtual machine, the virtual adapter is the real connection.
    if all.is_empty() {
        all.extend(virt.into_iter().filter(|(_, l)| l.is_default));
    }
    let mut all: Vec<LinkInfo> = all.into_iter().map(|(_, l)| l).collect();
    all.sort_by_key(|l| (!l.is_default, l.kind as u8, l.name.clone()));
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use InterfaceType::*;
    #[test]
    fn knows_phones_from_cables() {
        assert_eq!(classify(Ethernet, "Ethernet 3", "Remote NDIS based Internet Sharing Device"), Kind::Phone);
        assert_eq!(classify(Ethernet, "Ethernet 4", "Apple Mobile Device Ethernet"), Kind::Phone);
        assert_eq!(classify(Ethernet, "Bluetooth Network Connection", "Bluetooth Device (Personal Area Network)"), Kind::Phone);
        assert_eq!(classify(Ethernet, "iPhone USB", ""), Kind::Phone);
        assert_eq!(classify(Ethernet, "Ethernet", "Realtek Gaming 2.5GbE Family Controller"), Kind::Ethernet);
        assert_eq!(classify(Wireless80211, "Wi-Fi", "RZ616 Wi-Fi 6E 160MHz"), Kind::Wifi);
        assert_eq!(classify(Unknown, "wlp3s0", ""), Kind::Wifi);
        assert_eq!(classify(Wwanpp, "Cellular", "Quectel"), Kind::Mobile);
    }
    #[test]
    fn leaves_out_adapters_that_are_not_connections() {
        for (n, d) in [("vEthernet (WSL)", "Hyper-V Virtual Ethernet Adapter"), ("Tailscale", ""), ("utun4", ""), ("docker0", "")] {
            assert!(is_virtual(n, d), "{n}");
        }
        assert!(!is_virtual("Wi-Fi", "Intel(R) Wi-Fi 7 BE200"));
        assert!(!is_virtual("Ethernet", "Realtek Gaming 2.5GbE Family Controller"));
    }
}
