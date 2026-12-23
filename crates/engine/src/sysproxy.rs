//! Points the system proxy at LaneFuse and puts back exactly what was there before.
//!
//! A computer that keeps pointing at a LaneFuse that is gone has no internet in its browsers, so there
//! are three safety nets. The old settings are saved to disk before anything changes. A second small
//! process (`guard`) restores them if LaneFuse dies. And after a power cut, a one-time entry in the
//! login items does it at the next login.
use crate::config::{home, load_json, save_json};
use anyhow::{anyhow, bail, Result};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, time::Duration};

const SAVED: &str = "proxy-before.json";
/// Sites that never go through the proxy.
pub const BYPASS: &[&str] = &["localhost", "127.*", "10.*", "192.168.*", "172.16.*", "172.17.*", "172.18.*", "172.19.*", "172.2*", "172.30.*", "172.31.*", "169.254.*", "*.local"];

#[derive(Serialize, Deserialize, Debug, PartialEq, Clone, Default)]
pub struct Saved {
    pub port: u16,
    /// When it was saved, so a guard notices that it is no longer about its own LaneFuse.
    #[serde(default)]
    pub at: u64,
    /// Setting name -> old value. `None`: it did not exist.
    pub was: BTreeMap<String, Option<String>>,
}
fn saved() -> Option<Saved> {
    load_json(SAVED)
}
fn forget() {
    let _ = std::fs::remove_file(home().join(SAVED));
    at_login::set(false);
}
/// Nothing answers on this port of this computer.
fn dead(port: u16) -> bool {
    std::net::TcpStream::connect_timeout(&([127, 0, 0, 1], port).into(), Duration::from_millis(500)).is_err()
}

/// Whether LaneFuse can set the proxy on this system by itself. Outside GNOME-based desktops it can't.
pub fn available() -> bool {
    os::available()
}

pub fn enable(port: u16) -> Result<()> {
    // Settings that already point at LaneFuse are left over from a crash; the saved ones are the real ones.
    if left_over() {
        restore()?;
    } else if os::points_at(port)? {
        // Ours, but nothing says what was there before. Saving it as the old setting would keep it forever.
        os::off(port)?;
    }
    let was = os::read()?;
    save_json(SAVED, &Saved { port, at: crate::engine::now_ms(), was: was.clone() })?;
    at_login::set(true);
    #[cfg(not(test))]
    spawn_guard();
    if let Err(e) = os::point(port) {
        // Half of the settings may be in place already.
        let _ = os::write(&was);
        forget();
        return Err(e);
    }
    Ok(())
}

/// Both programs (window and command line) answer to these; see `flags`.
const GUARD: &str = "--proxy-guard";
/// For the uninstaller: puts the old setting back in any case.
const RESTORE: &str = "--restore-proxy-now";
/// For the login entry: only if no LaneFuse is running.
const TIDY: &str = "--restore-proxy-if-left";

/// This program. Inside an AppImage that is the AppImage itself: the folder it is unpacked to is gone later.
fn me() -> Option<std::path::PathBuf> {
    let exe = std::env::current_exe().ok()?;
    #[cfg(target_os = "linux")]
    if let (Some(image), Some(dir)) = (std::env::var_os("APPIMAGE"), std::env::var_os("APPDIR")) {
        // A terminal that is an AppImage itself hands these on to everything started in it.
        if std::fs::canonicalize(dir).is_ok_and(|d| exe.starts_with(d)) {
            return Some(image.into());
        }
    }
    Some(exe)
}

/// Call this first in `main`. True: the program was only started for one of the jobs here and is done.
pub fn flags() -> bool {
    let a: Vec<String> = std::env::args().collect();
    match (a.get(1).map(String::as_str), a.get(2).and_then(|p| p.parse().ok())) {
        (Some(GUARD), Some(pid)) => guard(pid),
        (Some(RESTORE), _) => {
            let _ = restore();
        }
        (Some(TIDY), _) => tidy(crate::config::Config::load().port),
        _ => return false,
    }
    true
}

#[cfg(not(test))]
fn spawn_guard() {
    use std::process::{Command, Stdio};
    let Some(exe) = me() else { return };
    let mut c = Command::new(exe);
    c.args([GUARD, &std::process::id().to_string()]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut c, 0x0800_0000 | 0x0000_0200); // no window, own group
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut c, 0);
    let _ = c.spawn();
}

/// One entry in the login items that restores the proxy and is gone again after a normal end.
mod at_login {
    #[cfg(windows)]
    pub fn set(on: bool) {
        use windows::{core::{w, HSTRING}, Win32::System::Registry::*};
        let key = HSTRING::from(std::env::var("LANEFUSE_PROXY_KEY").map(|k| k + "\\RunOnce").unwrap_or_else(|_| "Software\\Microsoft\\Windows\\CurrentVersion\\RunOnce".into()));
        let name = w!("LaneFuseRestoreProxy");
        unsafe {
            if on {
                let Some(exe) = super::me() else { return };
                let v: Vec<u16> = format!("\"{}\" {}", exe.display(), super::TIDY).encode_utf16().chain([0]).collect();
                let _ = RegSetKeyValueW(HKEY_CURRENT_USER, &key, name, REG_SZ.0, Some(v.as_ptr() as *const _), v.len() as u32 * 2);
            } else {
                let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, &key, name);
            }
        }
    }
    #[cfg(unix)]
    pub fn set(on: bool) {
        let Some(home) = dirs::home_dir() else { return };
        let (file, text): (_, fn(&str) -> String) = if cfg!(target_os = "macos") {
            (home.join("Library/LaunchAgents/io.github.priyanshugetrekt.lanefuse.restore.plist"), |exe| {
                format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\"><dict><key>Label</key><string>io.github.priyanshugetrekt.lanefuse.restore</string><key>ProgramArguments</key><array><string>{}</string><string>{}</string></array><key>RunAtLoad</key><true/></dict></plist>\n", exe.replace('&', "&amp;").replace('<', "&lt;"), super::TIDY)
            })
        } else {
            (home.join(".config/autostart/lanefuse-restore-proxy.desktop"), |exe| format!("[Desktop Entry]\nType=Application\nName=LaneFuse: restore proxy\nExec=\"{exe}\" {}\nNoDisplay=true\n", super::TIDY))
        };
        if on {
            let Some(exe) = super::me() else { return };
            let _ = std::fs::create_dir_all(file.parent().expect("has a folder"));
            let _ = std::fs::write(file, text(&exe.to_string_lossy()));
        } else {
            let _ = std::fs::remove_file(file);
        }
    }
}

pub fn restore() -> Result<()> {
    if !left_over() {
        return Ok(());
    }
    // If someone else changed the proxy meanwhile, theirs stays.
    let (port, r) = match saved() {
        Some(s) => (s.port, os::put_back(&s.was, s.port)),
        // The file is damaged, so nobody knows the old setting. No proxy is better than a dead one.
        None => {
            let port = crate::config::Config::load().port;
            (port, os::off(port))
        }
    };
    // If the old setting can't be put back, no proxy at all still beats a dead one.
    if r.is_err() && os::points_at(port)? {
        os::off(port)?;
    }
    // At the end of a session a system may say yes and save nothing. Then the saved file and the login entry
    // must stay, so the next start can do it.
    if os::points_at(port)? {
        bail!("The system proxy still points at LaneFuse. Start LaneFuse once more, or switch the proxy off in your system's network settings.");
    }
    forget();
    Ok(())
}
/// Like `restore`, but only if the LaneFuse on this port is the one that set the proxy.
pub fn restore_of(port: u16) -> Result<()> {
    if saved().is_none_or(|s| s.port == port) { restore() } else { Ok(()) }
}

/// The old settings are still waiting to be put back.
pub fn left_over() -> bool {
    home().join(SAVED).exists()
}

/// Repairs what a LaneFuse that is gone left behind. A running one is left alone. `usual`: its normal port.
pub fn tidy(usual: u16) {
    if left_over() {
        if saved().is_none_or(|s| dead(s.port)) {
            let _ = restore();
        }
    } else if os::points_at(usual).unwrap_or(false) && dead(usual) {
        // Another proxy program may have saved LaneFuse's address as "the old setting" and put that back.
        let _ = os::off(usual);
    }
}

/// What the system proxy is set to, in words. Empty when there is none. Used by the safety check.
pub fn describe() -> String {
    os::describe()
}

/// Waits for the process `pid` to end, then restores the proxy if it didn't get to do so itself.
pub fn guard(pid: u32) {
    use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};
    let id = Pid::from_u32(pid);
    let Ok(mut s) = System::new() else { return };
    let mine = saved().map(|s| s.at);
    loop {
        if saved().map(|s| s.at) != mine || mine.is_none() {
            return; // put back already, or another LaneFuse with its own guard took over
        }
        s.refresh_processes_specifics(ProcessesToUpdate::Some(&[id]), true, ProcessRefreshKind::nothing());
        if s.process(id).is_none() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(700));
    }
    // A new LaneFuse may have started meanwhile and taken over.
    for _ in 0..5 {
        if !saved().is_some_and(|s| dead(s.port)) || restore().is_ok() {
            return;
        }
        std::thread::sleep(Duration::from_secs(2));
    }
}

#[cfg(windows)]
mod os {
    use super::*;
    use windows::{
        core::{w, HSTRING, PCWSTR},
        Win32::{Networking::WinInet::*, System::Registry::*},
    };
    type Map = BTreeMap<String, Option<String>>;

    /// Tests use their own key, so they never touch the real proxy.
    fn key() -> HSTRING {
        std::env::var("LANEFUSE_PROXY_KEY").unwrap_or_else(|_| "Software\\Microsoft\\Windows\\CurrentVersion\\Internet Settings".into()).into()
    }
    /// `None`: there is no such setting. Anything else that goes wrong is an error, or it would be lost.
    fn read_one(name: PCWSTR, number: bool) -> Result<Option<String>> {
        let flag = if number { RRF_RT_REG_DWORD } else { RRF_RT_REG_SZ };
        let mut buf = vec![0u16; 4096];
        loop {
            let mut n = buf.len() as u32 * 2;
            let r = unsafe { RegGetValueW(HKEY_CURRENT_USER, &key(), name, flag, None, Some(buf.as_mut_ptr() as *mut _), Some(&mut n)) };
            match r.0 {
                0 if number => return Ok(Some((buf[0] as u32 | (buf[1] as u32) << 16).to_string())),
                0 => return Ok(Some(String::from_utf16_lossy(&buf[..n as usize / 2]).trim_end_matches('\0').into())),
                2 => return Ok(None),
                234 => buf = vec![0; n as usize / 2 + 64], // longer than expected
                _ => return Err(anyhow!("Windows did not show its proxy setting (error {}).", r.0)),
            }
        }
    }
    fn get(name: PCWSTR, number: bool) -> Option<String> {
        read_one(name, number).ok().flatten()
    }
    fn set(name: PCWSTR, number: bool, value: Option<&str>) -> Result<()> {
        unsafe {
            let r = match value {
                None => {
                    let r = RegDeleteKeyValueW(HKEY_CURRENT_USER, &key(), name);
                    if r.0 == 2 { return Ok(()) } // was not there
                    r
                }
                Some(v) if number => {
                    let v: u32 = v.parse()?;
                    RegSetKeyValueW(HKEY_CURRENT_USER, &key(), name, REG_DWORD.0, Some(&v as *const u32 as *const _), 4)
                }
                Some(v) => {
                    let v: Vec<u16> = v.encode_utf16().chain([0]).collect();
                    RegSetKeyValueW(HKEY_CURRENT_USER, &key(), name, REG_SZ.0, Some(v.as_ptr() as *const _), v.len() as u32 * 2)
                }
            };
            r.ok().map_err(|e| anyhow!("Windows did not accept the proxy setting: {e}"))
        }
    }
    const ALL: [(PCWSTR, &str, bool); 4] =
        [(w!("ProxyEnable"), "ProxyEnable", true), (w!("ProxyServer"), "ProxyServer", false), (w!("ProxyOverride"), "ProxyOverride", false), (w!("AutoConfigURL"), "AutoConfigURL", false)];

    /// Tells running programs to read the settings again.
    fn announce() {
        unsafe {
            let _ = InternetSetOptionW(None, INTERNET_OPTION_SETTINGS_CHANGED, None, 0);
            let _ = InternetSetOptionW(None, INTERNET_OPTION_REFRESH, None, 0);
        }
    }
    pub fn read() -> Result<Map> {
        ALL.iter().map(|(w, n, d)| Ok((n.to_string(), read_one(*w, *d)?))).collect()
    }
    pub fn write(m: &Map) -> Result<()> {
        for (w, n, d) in ALL {
            set(w, d, m.get(n).and_then(|v| v.as_deref()))?;
        }
        announce();
        Ok(())
    }
    pub fn point(port: u16) -> Result<()> {
        write(&BTreeMap::from([
            ("ProxyEnable".into(), Some("1".into())),
            ("ProxyServer".into(), Some(format!("127.0.0.1:{port}"))),
            ("ProxyOverride".into(), Some(BYPASS.iter().copied().chain(["<local>"]).collect::<Vec<_>>().join(";"))),
            ("AutoConfigURL".into(), None),
        ]))
    }
    fn ours(port: u16) -> Result<bool> {
        Ok(read_one(w!("ProxyServer"), false)?.is_some_and(|s| s == format!("127.0.0.1:{port}")))
    }
    pub fn points_at(port: u16) -> Result<bool> {
        Ok(ours(port)? && read_one(w!("ProxyEnable"), true)?.is_some_and(|v| v != "0"))
    }
    pub fn put_back(was: &Map, port: u16) -> Result<()> {
        if ours(port)? { write(was) } else { Ok(()) }
    }
    pub fn off(port: u16) -> Result<()> {
        if ours(port)? {
            set(w!("ProxyEnable"), true, Some("0"))?;
            announce();
        }
        Ok(())
    }
    pub fn available() -> bool {
        true
    }
    pub fn describe() -> String {
        let on = get(w!("ProxyEnable"), true).is_some_and(|v| v != "0");
        match (get(w!("AutoConfigURL"), false).filter(|s| !s.is_empty()), get(w!("ProxyServer"), false).filter(|s| on && !s.is_empty())) {
            (Some(a), _) => format!("a script at {a}"),
            (_, Some(s)) => s,
            _ => String::new(),
        }
    }
}

#[cfg(target_os = "macos")]
mod os {
    use super::*;
    use std::process::Command;
    type Map = BTreeMap<String, Option<String>>;
    fn ns(args: &[&str]) -> Result<String> {
        let o = Command::new("/usr/sbin/networksetup").args(args).output()?;
        if !o.status.success() {
            return Err(anyhow!("macOS did not accept the proxy setting: {}", String::from_utf8_lossy(&o.stdout).trim()));
        }
        Ok(String::from_utf8_lossy(&o.stdout).into_owned())
    }
    fn services() -> Result<Vec<String>> {
        Ok(ns(&["-listallnetworkservices"])?.lines().skip(1).filter(|l| !l.starts_with('*') && !l.is_empty()).map(str::to_string).collect())
    }
    const KINDS: [&str; 3] = ["webproxy", "securewebproxy", "socksfirewallproxy"];
    fn one(s: &str, k: &str) -> Result<String> {
        let t = ns(&[&format!("-get{k}"), s])?;
        let g = |n: &str| t.lines().find_map(|l| l.strip_prefix(n)).unwrap_or("").trim().to_string();
        Ok(format!("{}\n{}\n{}", g("Enabled:"), g("Server:"), g("Port:")))
    }
    /// "Wi-Fi/webproxy" -> "Yes host port"
    pub fn read() -> Result<Map> {
        let mut m = Map::new();
        for s in services()? {
            for k in KINDS {
                m.insert(format!("{s}/{k}"), Some(one(&s, k)?));
            }
        }
        Ok(m)
    }
    pub fn write(m: &Map) -> Result<()> {
        put(m, |_, _| true)
    }
    /// Carries on after an error, so one odd network service can't keep the others from being restored.
    fn put(m: &Map, wanted: impl Fn(&str, &str) -> bool) -> Result<()> {
        let there = services()?;
        let mut r = Ok(());
        for (key, v) in m {
            let (Some((s, k)), Some(v)) = (key.rsplit_once('/'), v) else { continue };
            let p: Vec<&str> = v.split('\n').collect();
            let [on, host, port] = p[..] else { continue };
            if !there.iter().any(|t| t == s) || !wanted(s, k) {
                continue; // the service was removed or renamed, or someone else set it meanwhile
            }
            if host.is_empty() {
                let _ = ns(&[&format!("-set{k}"), s, "", "0"]);
            } else if let Err(e) = ns(&[&format!("-set{k}"), s, host, port]) {
                r = Err(e);
            }
            if let Err(e) = ns(&[&format!("-set{k}state"), s, if on == "Yes" { "on" } else { "off" }]) {
                r = Err(e);
            }
        }
        r
    }
    fn ours(s: &str, k: &str, port: u16) -> Result<bool> {
        Ok(one(s, k)? == format!("Yes\n127.0.0.1\n{port}"))
    }
    pub fn put_back(was: &Map, port: u16) -> Result<()> {
        put(was, |s, k| ours(s, k, port).unwrap_or(false))
    }
    pub fn off(port: u16) -> Result<()> {
        for s in services()? {
            for k in KINDS {
                if ours(&s, k, port)? {
                    ns(&[&format!("-set{k}state"), &s, "off"])?;
                }
            }
        }
        Ok(())
    }
    pub fn available() -> bool {
        true
    }
    pub fn point(port: u16) -> Result<()> {
        let p = port.to_string();
        for s in services()? {
            for k in KINDS {
                ns(&[&format!("-set{k}"), &s, "127.0.0.1", &p])?;
                ns(&[&format!("-set{k}state"), &s, "on"])?;
            }
        }
        Ok(())
    }
    fn first() -> Option<String> {
        read().ok()?.into_values().flatten().find(|v| v.starts_with("Yes")).map(|v| v.split('\n').skip(1).collect::<Vec<_>>().join(":"))
    }
    pub fn points_at(port: u16) -> Result<bool> {
        for s in services()? {
            for k in KINDS {
                if ours(&s, k, port)? {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }
    pub fn describe() -> String {
        first().unwrap_or_default()
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
mod os {
    use super::*;
    type Map = BTreeMap<String, Option<String>>;
    const P: &str = "org.gnome.system.proxy";
    const ALL: [(&str, &str); 8] = [("", "mode"), ("", "ignore-hosts"), (".http", "host"), (".http", "port"), (".https", "host"), (".https", "port"), (".socks", "host"), (".socks", "port")];
    fn gs(args: &[&str]) -> Result<String> {
        let o = crate::net::host("gsettings").args(args).output().map_err(|_| anyhow!("LaneFuse can set the proxy by itself on GNOME-based desktops only. Set 127.0.0.1 as the proxy in your system settings instead."))?;
        if !o.status.success() {
            return Err(anyhow!("The desktop did not accept the proxy setting: {}", String::from_utf8_lossy(&o.stderr).trim()));
        }
        Ok(String::from_utf8_lossy(&o.stdout).trim().to_string())
    }
    pub fn read() -> Result<Map> {
        ALL.iter().map(|(s, k)| Ok((format!("{s}/{k}"), Some(gs(&["get", &format!("{P}{s}"), k])?)))).collect()
    }
    pub fn write(m: &Map) -> Result<()> {
        // The mode goes last, so programs never see "manual" with half the values.
        for (s, k) in ALL.iter().rev() {
            if let Some(Some(v)) = m.get(&format!("{s}/{k}")) {
                gs(&["set", &format!("{P}{s}"), k, v])?;
            }
        }
        Ok(())
    }
    pub fn point(port: u16) -> Result<()> {
        let ignore = "['localhost', '127.0.0.0/8', '10.0.0.0/8', '172.16.0.0/12', '192.168.0.0/16', '169.254.0.0/16', '::1']";
        let mut m = Map::from([("/mode".into(), Some("'manual'".into())), ("/ignore-hosts".into(), Some(ignore.into()))]);
        for s in [".http", ".https", ".socks"] {
            m.insert(format!("{s}/host"), Some("'127.0.0.1'".into()));
            m.insert(format!("{s}/port"), Some(port.to_string()));
        }
        write(&m)
    }
    pub fn points_at(port: u16) -> Result<bool> {
        let http = format!("{P}.http");
        Ok(gs(&["get", &http, "port"])? == port.to_string() && gs(&["get", &http, "host"])? == "'127.0.0.1'" && gs(&["get", P, "mode"])? == "'manual'")
    }
    pub fn put_back(was: &Map, port: u16) -> Result<()> {
        if points_at(port)? { write(was) } else { Ok(()) }
    }
    pub fn off(port: u16) -> Result<()> {
        if points_at(port)? { gs(&["set", P, "mode", "'none'"]).map(|_| ()) } else { Ok(()) }
    }
    /// Desktops whose programs follow this setting. KDE and others may have it installed without using it.
    pub fn available() -> bool {
        let desk = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default().to_lowercase();
        (desk.is_empty() || ["gnome", "unity", "cinnamon", "budgie", "pantheon", "deepin", "ukui", "mate"].iter().any(|d| desk.contains(d))) && gs(&["get", P, "mode"]).is_ok()
    }
    pub fn describe() -> String {
        match gs(&["get", P, "mode"]).as_deref() {
            Ok("'manual'") => format!("{}:{}", gs(&["get", &format!("{P}.http"), "host"]).unwrap_or_default().trim_matches('\''), gs(&["get", &format!("{P}.http"), "port"]).unwrap_or_default()),
            Ok("'auto'") => "an automatic script".into(),
            _ => String::new(),
        }
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    /// Runs against a scratch registry key and a scratch settings folder.
    #[test]
    fn puts_back_exactly_what_was_there() {
        let dir = std::env::temp_dir().join(format!("lanefuse-test-{}", std::process::id()));
        std::env::set_var("LANEFUSE_HOME", &dir);
        std::env::set_var("LANEFUSE_PROXY_KEY", format!("Software\\LaneFuseTest{}", std::process::id()));
        let m = |v: [Option<&str>; 4]| -> BTreeMap<String, Option<String>> {
            ["ProxyEnable", "ProxyServer", "ProxyOverride", "AutoConfigURL"].iter().map(|s| s.to_string()).zip(v.map(|x| x.map(str::to_string))).collect()
        };
        for before in [m([None, None, None, None]), m([Some("0"), Some("old:80"), None, None]), m([Some("1"), Some("corp:8080"), Some("*.corp"), Some("http://corp/p.pac")])] {
            os::write(&before).unwrap();
            enable(7799).unwrap();
            assert_eq!(describe(), "127.0.0.1:7799");
            enable(7801).unwrap(); // as after a crash: must not save LaneFuse's own values as "before"
            assert!(left_over());
            let run = format!("{}\\RunOnce", std::env::var("LANEFUSE_PROXY_KEY").unwrap());
            let at_login = || unsafe {
                use windows::{core::{w, HSTRING}, Win32::System::Registry::*};
                RegGetValueW(HKEY_CURRENT_USER, &HSTRING::from(&run), w!("LaneFuseRestoreProxy"), RRF_RT_REG_SZ, None, None, None).is_ok()
            };
            assert!(at_login());
            restore().unwrap();
            assert_eq!(os::read().unwrap(), before);
            assert!(!left_over() && !at_login());
        }
        // Another program took over meanwhile: leave it alone.
        enable(7799).unwrap();
        let other = m([Some("1"), Some("other:1"), None, None]);
        os::write(&other).unwrap();
        restore().unwrap();
        assert_eq!(os::read().unwrap(), other);
        // Another proxy program put LaneFuse's address back after LaneFuse was gone: switch it off.
        let stale = m([Some("1"), Some("127.0.0.1:9"), None, None]);
        os::write(&stale).unwrap();
        tidy(9);
        assert_eq!(os::read().unwrap(), m([Some("0"), Some("127.0.0.1:9"), None, None]));
        // The same when it is switched on: LaneFuse's own address is never kept as the old setting.
        os::write(&stale).unwrap();
        enable(9).unwrap();
        restore().unwrap();
        assert_eq!(os::read().unwrap(), m([Some("0"), Some("127.0.0.1:9"), None, None]));
        // A running LaneFuse is left alone, one that is gone is cleaned up.
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        os::write(&other).unwrap();
        enable(port).unwrap();
        tidy(7799);
        assert!(left_over() && os::points_at(port).unwrap());
        restore_of(1).unwrap();
        assert!(left_over(), "that LaneFuse did not set it");
        drop(l);
        tidy(7799);
        assert_eq!((left_over(), os::read().unwrap()), (false, other.clone()));
        // Company PCs can have very long lists of exceptions.
        let long = "intranet.example;".repeat(600);
        let company = m([Some("1"), Some("proxy.example:8080"), Some(&long), None]);
        os::write(&company).unwrap();
        enable(7799).unwrap();
        restore().unwrap();
        assert_eq!(os::read().unwrap(), company);
        // A damaged file: the old setting is lost, but the proxy must not stay on a dead port.
        enable(7799).unwrap();
        std::fs::write(home().join(SAVED), b"").unwrap();
        restore().unwrap();
        assert!(!left_over() && describe().is_empty());
        os::write(&m([None, None, None, None])).unwrap();
        unsafe {
            use windows::Win32::System::Registry::*;
            let _ = RegDeleteTreeW(HKEY_CURRENT_USER, &windows::core::HSTRING::from(std::env::var("LANEFUSE_PROXY_KEY").unwrap()));
        }
        let _ = std::fs::remove_dir_all(dir);
    }
}
