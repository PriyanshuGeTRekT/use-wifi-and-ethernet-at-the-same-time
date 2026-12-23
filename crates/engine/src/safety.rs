//! Checks for the things that go wrong on home, office and café networks.
use crate::{
    apps::{self, Trust},
    dns,
    engine::Engine,
    links::{Kind, LinkInfo},
    net, sysproxy,
    watch::Watch,
};
use serde::Serialize;
use std::{collections::HashMap, net::IpAddr, sync::Arc, time::Duration};

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "camelCase")]
pub enum Verdict {
    Good,
    /// Could not be checked here.
    Unknown,
    Note,
    Warn,
    Danger,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Check {
    pub id: String,
    pub verdict: Verdict,
    pub title: String,
    pub text: String,
}
fn check(id: &str, verdict: Verdict, title: impl Into<String>, text: impl Into<String>) -> Check {
    Check { id: id.into(), verdict, title: title.into(), text: text.into() }
}

pub async fn run(w: &Arc<Watch>) -> Vec<Check> {
    let e = &w.engine;
    let links: Vec<LinkInfo> = e.links().iter().map(|l| l.info()).collect();
    let per_link = futures_util::future::join_all(links.iter().map(|l| async move {
        let (dns, tls) = tokio::join!(honest_dns(l), untouched_tls(l));
        [dns, tls]
    }));
    let (w2, links2, e2) = (w.clone(), links.clone(), e.clone());
    let local = tokio::task::spawn_blocking(move || {
        let mut out: Vec<Check> = links2.iter().filter(|l| l.kind == Kind::Wifi).map(wifi).collect();
        let arp = neighbours();
        out.extend(links2.iter().filter_map(|l| router(l, &arp)));
        out.push(proxy(&e2));
        out.push(hosts());
        out.push(firewall());
        out.push(doors(&w2));
        out.push(strangers(&w2));
        out
    });
    let (per_link, local) = tokio::join!(per_link, local);
    let mut out = local.unwrap_or_default();
    out.extend(per_link.into_iter().flatten());
    out.sort_by_key(|c| std::cmp::Reverse(c.verdict));
    out
}

// ---------------------------------------------------------------------- network answers

/// Names whose addresses are public knowledge and never change.
const FIXED: [(&str, [[u8; 4]; 2]); 2] = [("one.one.one.one", [[1, 1, 1, 1], [1, 0, 0, 1]]), ("dns.google", [[8, 8, 8, 8], [8, 8, 4, 4]])];

async fn honest_dns(l: &LinkInfo) -> Check {
    let id = format!("dns-{}", l.id);
    let Some(server) = l.dns.iter().copied().find(|s| s.is_ipv4() && !s.is_loopback()) else {
        return check(&id, Verdict::Unknown, format!("{}: DNS server not visible", l.name), "The system answers name lookups itself here, so this network's own server could not be tested.");
    };
    let wait = Duration::from_secs(3);
    let mut answered = false;
    for (name, right) in FIXED {
        if let Ok(a) = dns::ask(l, server, name, dns::A, wait).await {
            answered |= !a.ips.is_empty();
            if a.ips.iter().any(|i| !right.iter().any(|r| IpAddr::from(*r) == *i)) {
                return check(&id, Verdict::Danger, format!("{}: DNS gives wrong addresses", l.name), format!("Its server {server} sent a false address for {name}. Someone may be redirecting you. Switch DNS to an encrypted provider in Settings, and check your router's DNS setting."));
            }
        }
    }
    let nonsense = format!("lanefuse-{:08x}.com", rand::random::<u32>());
    match dns::ask(l, server, &nonsense, dns::A, wait).await {
        Ok(a) if !a.ips.is_empty() => check(&id, Verdict::Note, format!("{}: DNS makes up answers", l.name), "Names that don't exist get an address instead of an error. Providers do this to show search or ad pages. Encrypted DNS avoids it."),
        _ if answered => check(&id, Verdict::Good, format!("{}: DNS answers are honest", l.name), format!("Known names got their real addresses from {server}.")),
        _ => check(&id, Verdict::Unknown, format!("{}: DNS did not answer", l.name), format!("{server} gave no reply to the test lookups.")),
    }
}

/// With the built-in list of certificate authorities, so an extra one added to this computer shows up.
async fn untouched_tls(l: &LinkInfo) -> Check {
    let id = format!("tls-{}", l.id);
    let go = async { net::http(l).timeout(Duration::from_secs(6)).build()?.get("https://www.cloudflare.com/cdn-cgi/trace").send().await };
    match go.await {
        Ok(_) => check(&id, Verdict::Good, format!("{}: encrypted traffic stays private", l.name), "A test site showed its real certificate, so nobody is reading along between you and the site."),
        Err(e) => {
            let mut text = String::new();
            let mut s: Option<&dyn std::error::Error> = Some(&e);
            while let Some(x) = s {
                text += &x.to_string().to_lowercase();
                s = x.source();
            }
            if text.contains("certificate") || text.contains("unknownissuer") {
                check(&id, Verdict::Warn, format!("{}: something opens your encrypted traffic", l.name), "A test site showed a certificate that is not its own. Antivirus \"web shields\" and company networks do this on purpose. If you use neither, don't sign in anywhere on this network.")
            } else {
                check(&id, Verdict::Unknown, format!("{}: could not test encryption", l.name), "The test site did not answer.")
            }
        }
    }
}

// ---------------------------------------------------------------------- Wi-Fi and router

fn wifi(l: &LinkInfo) -> Check {
    let id = format!("wifi-{}", l.id);
    match wifi_security(l) {
        None => check(&id, Verdict::Unknown, format!("{}: security type not visible", l.name), "The system did not say how this Wi-Fi network is protected."),
        Some(s) => {
            let up = s.to_uppercase();
            if up.contains("OPEN") || up.is_empty() || up == "NONE" || up == "--" {
                check(&id, Verdict::Danger, format!("{}: open network", l.name), "Anyone nearby can see which sites you visit and pretend to be this network. Prefer mobile data for banking and passwords.")
            } else if up.contains("WEP") || up == "WPA" || up == "WPA1" {
                check(&id, Verdict::Danger, format!("{}: outdated protection ({s})", l.name), "This kind of Wi-Fi password can be cracked in minutes. Set the router to WPA2 or WPA3.")
            } else {
                check(&id, Verdict::Good, format!("{}: protected with {s}", l.name), "Other people nearby can't read what goes over the air.")
            }
        }
    }
}

#[cfg(windows)]
fn wifi_security(l: &LinkInfo) -> Option<String> {
    use windows::{core::GUID, Win32::Foundation::HANDLE, Win32::NetworkManagement::WiFi::*};
    unsafe {
        let mut h = HANDLE::default();
        let mut v = 0;
        if WlanOpenHandle(2, None, &mut v, &mut h) != 0 {
            return None;
        }
        let g = u128::from_str_radix(&l.id.chars().filter(char::is_ascii_hexdigit).collect::<String>(), 16).ok().map(GUID::from_u128);
        let mut out = None;
        if let Some(g) = g {
            let (mut n, mut p) = (0u32, std::ptr::null_mut());
            if WlanQueryInterface(h, &g, wlan_intf_opcode_current_connection, None, &mut n, &mut p, None) == 0 {
                let s = (*(p as *const WLAN_CONNECTION_ATTRIBUTES)).wlanSecurityAttributes;
                out = Some(
                    match s.dot11AuthAlgorithm.0 {
                        1 if s.dot11CipherAlgorithm.0 == 0 => "Open",
                        1 | 2 => "WEP",
                        3 | 4 => "WPA",
                        6 => "WPA2-Enterprise",
                        7 => "WPA2",
                        8 | 11 => "WPA3-Enterprise",
                        9 => "WPA3",
                        10 => "Enhanced Open (encrypted, no password)",
                        _ => "a newer standard",
                    }
                    .replace("Enhanced Open", "OWE"),
                );
                WlanFreeMemory(p);
            }
        }
        WlanCloseHandle(h, None);
        out
    }
}
#[cfg(target_os = "macos")]
fn wifi_security(l: &LinkInfo) -> Option<String> {
    let o = std::process::Command::new("ipconfig").args(["getsummary", &l.id]).output().ok()?;
    String::from_utf8_lossy(&o.stdout).lines().find_map(|x| x.trim().strip_prefix("Security : ").map(|s| s.replace('_', " ")))
}
#[cfg(target_os = "linux")]
fn wifi_security(l: &LinkInfo) -> Option<String> {
    let o = net::host("nmcli").args(["-t", "-f", "ACTIVE,SECURITY", "dev", "wifi", "list", "ifname", &l.id, "--rescan", "no"]).output().ok()?;
    String::from_utf8_lossy(&o.stdout).lines().find_map(|x| x.strip_prefix("yes:").map(|s| if s.is_empty() { "Open".into() } else { s.into() }))
}

/// Address -> hardware address, for devices this computer talked to recently.
fn neighbours() -> Vec<(IpAddr, String)> {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::{NetworkManagement::IpHelper::*, Networking::WinSock::AF_INET};
        let mut t: *mut MIB_IPNET_TABLE2 = std::ptr::null_mut();
        if GetIpNetTable2(AF_INET, &mut t).0 != 0 || t.is_null() {
            return vec![];
        }
        let rows = std::slice::from_raw_parts((*t).Table.as_ptr(), (*t).NumEntries as usize);
        let out = rows
            .iter()
            .filter(|r| r.PhysicalAddressLength == 6)
            .map(|r| {
                let mac = r.PhysicalAddress[..6].iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(":");
                (IpAddr::from(r.Address.Ipv4.sin_addr.S_un.S_addr.to_ne_bytes()), mac)
            })
            .collect();
        FreeMibTable(t as *const _);
        out
    }
    #[cfg(target_os = "linux")]
    {
        let t = std::fs::read_to_string("/proc/net/arp").unwrap_or_default();
        t.lines().skip(1).filter_map(|l| { let f: Vec<&str> = l.split_whitespace().collect(); Some((f.first()?.parse().ok()?, f.get(3)?.to_lowercase())) }).collect()
    }
    #[cfg(target_os = "macos")]
    {
        let Ok(o) = std::process::Command::new("arp").arg("-an").output() else { return vec![] };
        String::from_utf8_lossy(&o.stdout)
            .lines()
            .filter_map(|l| {
                let ip = l.split(['(', ')']).nth(1)?.parse().ok()?;
                let mac = l.split(" at ").nth(1)?.split(' ').next()?;
                Some((ip, mac.split(':').map(|p| format!("{p:0>2}")).collect::<Vec<_>>().join(":").to_lowercase()))
            })
            .collect()
    }
}

/// Other devices that answer with the router's hardware address: the sign of someone posing as the router.
fn twins(gateway: IpAddr, mac: &str, arp: &[(IpAddr, String)]) -> Vec<IpAddr> {
    let real = |m: &str| m != "00:00:00:00:00:00" && m != "ff:ff:ff:ff:ff:ff";
    arp.iter().filter(|(ip, m)| m == mac && *ip != gateway && real(m) && net::is_local(*ip) && !ip.is_multicast()).map(|(ip, _)| *ip).collect()
}

fn router(l: &LinkInfo, arp: &[(IpAddr, String)]) -> Option<Check> {
    let id = format!("router-{}", l.id);
    let gw = l.gateway?;
    let mac = l.gateway_mac.clone().or_else(|| arp.iter().find(|(ip, _)| *ip == gw).map(|(_, m)| m.clone()))?;
    let t = twins(gw, &mac, arp);
    Some(if t.is_empty() {
        check(&id, Verdict::Good, format!("{}: router is who it says it is", l.name), "No other device on this network answers in the router's name.")
    } else {
        let who = t.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(", ");
        check(&id, Verdict::Warn, format!("{}: two devices share the router's identity", l.name), format!("{who} uses the same hardware address as your router. Some routers have several addresses, which is harmless. On a public network it can mean someone is posing as the router."))
    })
}

// ---------------------------------------------------------------------- this computer

fn proxy(e: &Arc<Engine>) -> Check {
    let p = sysproxy::describe();
    let ours = e.snapshot();
    if p.is_empty() {
        check("proxy", Verdict::Good, "No hidden proxy", "Nothing is redirecting your web traffic.")
    } else if ours.proxy_on && p == format!("127.0.0.1:{}", ours.port) {
        check("proxy", Verdict::Good, "The system proxy is LaneFuse", "That is how your links are used together. Turning LaneFuse off puts the old setting back.")
    } else {
        check("proxy", Verdict::Warn, "Another program set a system proxy", format!("Your web traffic goes through {p}. VPNs, ad blockers and company tools do this. If you don't know it, remove it in your system's proxy settings."))
    }
}

/// Entries that send a well-known site somewhere else.
fn hijacked(text: &str) -> (usize, Vec<String>) {
    let famous = ["google.", "microsoft.", "apple.", "paypal.", "amazon.", "facebook.", "instagram.", "bank", "github.", "youtube.", "live.com", "outlook.", "windowsupdate."];
    let (mut n, mut bad) = (0, vec![]);
    for l in text.lines() {
        let mut f = l.split('#').next().unwrap_or("").split_whitespace();
        let Some(ip) = f.next().and_then(|i| i.parse::<IpAddr>().ok()) else { continue };
        for name in f {
            let own = ip.is_loopback() || ip.is_unspecified();
            if matches!(name, "localhost" | "localhost.localdomain" | "broadcasthost") || name.starts_with("ip6-") {
                continue;
            }
            n += 1;
            if !own && famous.iter().any(|x| name.to_lowercase().contains(x)) {
                bad.push(name.to_string());
            }
        }
    }
    (n, bad)
}
fn hosts() -> Check {
    let Ok(t) = std::fs::read(crate::dns::hosts_path()) else { return check("hosts", Verdict::Unknown, "Hosts file not readable", "The system did not let LaneFuse look at it.") };
    let (n, bad) = hijacked(&String::from_utf8_lossy(&t));
    if !bad.is_empty() {
        check("hosts", Verdict::Danger, "The hosts file redirects well-known sites", format!("{} points somewhere unusual. Malware does this to show fake pages. Remove the lines unless you added them.", bad[..bad.len().min(4)].join(", ")))
    } else if n > 0 {
        let what = if n == 1 { "1 name".into() } else { format!("{n} names") };
        check("hosts", Verdict::Good, format!("Hosts file: {what}, none suspicious"), "Entries like these come from developer tools, Docker and ad blockers.")
    } else {
        check("hosts", Verdict::Good, "Hosts file is clean", "No site is being redirected on this computer.")
    }
}

fn firewall() -> Check {
    let on: Option<bool> = {
        #[cfg(windows)]
        unsafe {
            use windows::{core::{w, HSTRING}, Win32::System::Registry::*};
            let get = |p: &str| {
                let (mut v, mut n) = (0u32, 4u32);
                let k = HSTRING::from(format!("SYSTEM\\CurrentControlSet\\Services\\SharedAccess\\Parameters\\FirewallPolicy\\{p}"));
                RegGetValueW(HKEY_LOCAL_MACHINE, &k, w!("EnableFirewall"), RRF_RT_REG_DWORD, None, Some(&mut v as *mut u32 as *mut _), Some(&mut n)).ok().ok().map(|_| v == 1)
            };
            match (get("StandardProfile"), get("PublicProfile")) {
                (Some(a), Some(b)) => Some(a && b),
                _ => None,
            }
        }
        #[cfg(target_os = "macos")]
        {
            let o = std::process::Command::new("/usr/libexec/ApplicationFirewall/socketfilterfw").arg("--getglobalstate").output().ok();
            o.map(|o| !String::from_utf8_lossy(&o.stdout).contains("disabled"))
        }
        #[cfg(target_os = "linux")]
        {
            let active = |s: &str| net::host("systemctl").args(["is-active", s]).output().is_ok_and(|o| o.stdout.starts_with(b"active"));
            Some(["ufw", "firewalld", "nftables"].iter().any(|s| active(s)))
        }
    };
    match on {
        Some(true) => check("firewall", Verdict::Good, "The firewall is on", "Uninvited connections from other devices are turned away."),
        Some(false) => check("firewall", Verdict::Warn, "The firewall is off", "Other devices on the same network can reach programs on this computer. Turn it on in your system settings, unless another security program does this job."),
        None => check("firewall", Verdict::Unknown, "Firewall state not visible", "The system did not say whether it is on."),
    }
}

fn doors(w: &Watch) -> Check {
    let risky: Vec<String> = w.doors().into_iter().filter(|d| d.risky).map(|d| format!("{} (port {})", d.service, d.port)).collect();
    if risky.is_empty() {
        check("doors", Verdict::Good, "No risky services are listening", "Nothing here offers remote control, file sharing or databases to other devices.")
    } else {
        check("doors", Verdict::Note, format!("{} listening for other devices", if risky.len() == 1 { "1 service is".into() } else { format!("{} services are", risky.len()) }), format!("{}. Fine if you use them at home; turn them off if you don't. The firewall may still block access from outside.", risky.join(", ")))
    }
}

fn strangers(w: &Watch) -> Check {
    let odd: Vec<String> = w
        .apps(0)
        .into_iter()
        .filter(|a| a.online && a.trust == Trust::Unsigned && a.odd_place)
        .map(|a| a.name)
        .collect();
    if odd.is_empty() {
        check("strangers", Verdict::Good, "No suspicious programs online", "Every program that is online now is either signed or installed in a normal place.")
    } else {
        check("strangers", Verdict::Warn, format!("Look at {}", odd.join(", ")), "Not signed, and running from a temporary or downloads folder. If you don't recognise it, block it and scan it.")
    }
}

// ---------------------------------------------------------------------- blocking a program

/// Stops a program from going online at all, with the Windows firewall. Windows asks for permission first.
#[cfg(windows)]
pub fn firewall_block(path: &str, block: bool) -> anyhow::Result<()> {
    use windows::{
        core::{w, HSTRING, PCWSTR},
        Win32::{Foundation::CloseHandle, System::{SystemInformation::GetSystemDirectoryW, Threading::*}, UI::Shell::*, UI::WindowsAndMessaging::SW_HIDE},
    };
    // Unblocking must also work for a program that was removed meanwhile.
    anyhow::ensure!((!block || std::path::Path::new(path).is_file()) && !path.contains('"') && !path.contains('%'), "This program's file could not be found.");
    let name = format!("LaneFuse block {path}");
    let args = if block { format!("advfirewall firewall add rule name=\"{name}\" dir=out action=block program=\"{path}\" enable=yes") } else { format!("advfirewall firewall delete rule name=\"{name}\"") };
    let args = HSTRING::from(args);
    unsafe {
        // The full path, so that no other netsh.exe can be started with administrator rights.
        let mut dir = [0u16; 260];
        let n = GetSystemDirectoryW(Some(&mut dir)) as usize;
        anyhow::ensure!(n > 0 && n < dir.len(), "Windows did not say where its own programs are.");
        let netsh = HSTRING::from(format!("{}\\netsh.exe", String::from_utf16_lossy(&dir[..n])));
        let mut i = SHELLEXECUTEINFOW {
            cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOCLOSEPROCESS,
            lpVerb: w!("runas"),
            lpFile: PCWSTR(netsh.as_ptr()),
            lpParameters: PCWSTR(args.as_ptr()),
            nShow: SW_HIDE.0,
            ..Default::default()
        };
        ShellExecuteExW(&mut i).map_err(|_| anyhow::anyhow!("Windows did not get permission, so nothing changed."))?;
        WaitForSingleObject(i.hProcess, 20_000);
        let mut code = 1;
        let _ = GetExitCodeProcess(i.hProcess, &mut code);
        let _ = CloseHandle(i.hProcess);
        anyhow::ensure!(code == 0, "The Windows firewall did not accept the rule.");
    }
    Ok(())
}
#[cfg(not(windows))]
pub fn firewall_block(_: &str, _: bool) -> anyhow::Result<()> {
    anyhow::bail!("Only on Windows.")
}

/// Programs that LaneFuse has blocked in the Windows firewall. Reading this needs no permission.
pub fn firewall_list() -> Vec<String> {
    firewall_rules().iter().filter_map(|v| v.split('|').find_map(|f| f.strip_prefix("Name=LaneFuse block "))).map(str::to_string).collect()
}
/// Every program that a firewall rule keeps offline, whoever made the rule.
pub fn walled() -> Vec<String> {
    firewall_rules().iter().filter_map(|v| blocks(v)).collect()
}
/// The program of a rule that blocks everything it sends: "v2.33|Action=Block|Active=TRUE|Dir=Out|App=C:\\x.exe|Name=...|".
/// Rules for certain addresses, ports or networks only are left to the firewall.
fn blocks(v: &str) -> Option<String> {
    let mut app = None;
    let (mut block, mut active, mut out) = (false, false, false);
    for (k, x) in v.split('|').filter_map(|f| f.split_once('=')) {
        match k {
            "Action" => block = x == "Block",
            "Active" => active = x == "TRUE",
            "Dir" => out = x == "Out",
            "App" => app = Some(x),
            "Name" | "Desc" | "EmbedCtxt" | "Edge" | "Defer" => {}
            _ => return None,
        }
    }
    let mut p = app.filter(|_| block && active && out)?.to_string();
    for _ in 0..8 {
        let Some((a, name, b)) = p.split_once('%').and_then(|(a, r)| r.split_once('%').map(|(n, b)| (a, n, b))) else { break };
        p = format!("{a}{}{b}", std::env::var(name).unwrap_or_default());
    }
    Some(p)
}
#[cfg(windows)]
fn firewall_rules() -> Vec<String> {
    use windows::{core::{w, PWSTR}, Win32::System::Registry::*};
    let mut out = vec![];
    unsafe {
        let mut k = HKEY::default();
        if RegOpenKeyExW(HKEY_LOCAL_MACHINE, w!("SYSTEM\\CurrentControlSet\\Services\\SharedAccess\\Parameters\\FirewallPolicy\\FirewallRules"), None, KEY_READ, &mut k).is_err() {
            return out;
        }
        for i in 0.. {
            let (mut name, mut nl) = ([0u16; 512], 512u32);
            let (mut data, mut dl) = (vec![0u16; 8192], 16_384u32);
            let r = RegEnumValueW(k, i, Some(PWSTR(name.as_mut_ptr())), &mut nl, None, None, Some(data.as_mut_ptr() as *mut u8), Some(&mut dl));
            if r.0 == 234 {
                continue; // longer than any rule of ours
            }
            if r.is_err() {
                break;
            }
            let v = String::from_utf16_lossy(&data[..(dl / 2) as usize]);
            out.push(v);
        }
        let _ = RegCloseKey(k);
    }
    out
}
#[cfg(not(windows))]
fn firewall_rules() -> Vec<String> {
    vec![]
}

/// For a tidy report: which verdicts, how often.
pub fn summary(c: &[Check]) -> HashMap<&'static str, usize> {
    let mut m = HashMap::new();
    for x in c {
        *m.entry(match x.verdict {
            Verdict::Good => "good",
            Verdict::Unknown => "unknown",
            Verdict::Note => "note",
            Verdict::Warn => "warn",
            Verdict::Danger => "danger",
        })
        .or_default() += 1;
    }
    m
}

/// Used by the monitor to look at a program that just appeared.
pub fn is_suspicious(path: &str) -> bool {
    let a = apps::about(path);
    a.trust == Trust::Unsigned && a.odd_place
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn firewall_rules_that_keep_a_program_offline() {
        let ours = r"v2.33|Action=Block|Active=TRUE|Dir=Out|App=C:\tools\x.exe|Name=LaneFuse block C:\tools\x.exe|";
        assert_eq!(blocks(ours).as_deref(), Some(r"C:\tools\x.exe"));
        for other in ["Action=Allow|Active=TRUE|Dir=Out|App=C:\\x.exe|", "Action=Block|Active=FALSE|Dir=Out|App=C:\\x.exe|", "Action=Block|Active=TRUE|Dir=In|App=C:\\x.exe|", "Action=Block|Active=TRUE|Dir=Out|Protocol=17|App=C:\\x.exe|", "Action=Block|Active=TRUE|Dir=Out|Name=all|", ""] {
            assert_eq!(blocks(other), None, "{other}");
        }
        assert_eq!(blocks("Action=Block|Active=TRUE|Dir=Out|App=%NOT_THERE%\\x.exe|100%").as_deref(), Some("\\x.exe"));
    }
    #[test]
    fn hosts_file() {
        let t = "# comment\n127.0.0.1 localhost\n::1 localhost ip6-localhost\n0.0.0.0 ads.google.com\n192.168.1.9 nas.local # mine\n";
        assert_eq!(hijacked(t), (2, vec![]));
        assert_eq!(hijacked("6.6.6.6 www.paypal.com\r\n").1, ["www.paypal.com"]);
    }
    #[test]
    fn a_device_posing_as_the_router() {
        let ip = |s: &str| s.parse::<IpAddr>().unwrap();
        let arp = vec![(ip("192.168.1.1"), "aa:bb:cc:dd:ee:ff".to_string()), (ip("192.168.1.66"), "aa:bb:cc:dd:ee:ff".into()), (ip("192.168.1.7"), "11:22:33:44:55:66".into()), (ip("224.0.0.22"), "aa:bb:cc:dd:ee:ff".into())];
        assert_eq!(twins(ip("192.168.1.1"), "aa:bb:cc:dd:ee:ff", &arp), [ip("192.168.1.66")]);
        assert!(twins(ip("192.168.1.7"), "11:22:33:44:55:66", &arp).is_empty());
    }
}
