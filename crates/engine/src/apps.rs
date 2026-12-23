//! Which program is behind a socket, and what do we know about that program?
use netstat2::{get_sockets_info, AddressFamilyFlags, ProtocolFlags, ProtocolSocketInfo, TcpState};
use parking_lot::Mutex;
use serde::Serialize;
use std::{
    collections::HashMap,
    net::{IpAddr, SocketAddr},
    path::Path,
    sync::{Arc, LazyLock},
    time::{Duration, Instant},
};

#[derive(Clone, Debug, Default, Serialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "camelCase")]
pub struct App {
    pub pid: u32,
    /// "Google Chrome"
    pub name: String,
    /// "chrome.exe"
    pub file: String,
    pub path: String,
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Trust {
    Signed,
    Unsigned,
    /// Not a thing on this system (Linux), or the file can't be read.
    Unknown,
}

/// What a program file says about itself.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct About {
    pub name: String,
    pub publisher: String,
    pub trust: Trust,
    /// PNG data URL, or empty.
    pub icon: String,
    /// Runs from a folder where programs don't normally live (Temp, Downloads).
    pub odd_place: bool,
}

#[derive(Clone, Debug)]
pub struct Sock {
    pub pid: u32,
    pub udp: bool,
    pub local: SocketAddr,
    pub remote: Option<SocketAddr>,
    pub listening: bool,
    pub established: bool,
}

pub fn sockets() -> Vec<Sock> {
    let all = get_sockets_info(AddressFamilyFlags::IPV4 | AddressFamilyFlags::IPV6, ProtocolFlags::TCP | ProtocolFlags::UDP).unwrap_or_default();
    all.into_iter()
        .map(|s| {
            let pid = s.associated_pids.first().copied().unwrap_or(0);
            match s.protocol_socket_info {
                ProtocolSocketInfo::Tcp(t) => {
                    let listening = t.state == TcpState::Listen;
                    Sock {
                        pid,
                        udp: false,
                        local: SocketAddr::new(t.local_addr, t.local_port),
                        remote: (!listening).then(|| SocketAddr::new(t.remote_addr, t.remote_port)),
                        listening,
                        established: t.state == TcpState::Established,
                    }
                }
                ProtocolSocketInfo::Udp(u) => {
                    Sock { pid, udp: true, local: SocketAddr::new(u.local_addr, u.local_port), remote: None, listening: true, established: false }
                }
            }
        })
        .collect()
}

/// The program that opened a connection to LaneFuse from this local address.
pub fn owner(client: SocketAddr) -> Option<App> {
    // Java, .NET and others use IPv6 sockets for IPv4 addresses too.
    let pid = get_sockets_info(AddressFamilyFlags::IPV4 | AddressFamilyFlags::IPV6, ProtocolFlags::TCP).ok()?.into_iter().find_map(|s| match s.protocol_socket_info {
        ProtocolSocketInfo::Tcp(t) if t.local_port == client.port() && t.local_addr.to_canonical() == client.ip() => s.associated_pids.first().copied(),
        _ => None,
    })?;
    Some(app(pid))
}

fn file_name(path: &str) -> String {
    path.rsplit(['/', '\\']).next().unwrap_or(path).to_string()
}

/// A program known by its file only, because its process may be gone already.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn from_path(pid: u32, path: String) -> App {
    App { pid, file: file_name(&path), name: about_name(&path), path }
}

/// Program behind a process id. Remembered for a while, because the same few programs ask all the time.
pub fn app(pid: u32) -> App {
    static SEEN: LazyLock<Mutex<HashMap<u32, (Instant, App)>>> = LazyLock::new(Default::default);
    if let Some((at, a)) = SEEN.lock().get(&pid) {
        if at.elapsed() < Duration::from_secs(60) {
            return a.clone();
        }
    }
    let path = exe(pid).unwrap_or_default();
    let mut a = App { pid, file: file_name(&path), name: String::new(), path };
    a.name = if !a.path.is_empty() {
        about_name(&a.path)
    } else if pid <= 4 && cfg!(windows) {
        "Windows".into()
    } else {
        process_name(pid).unwrap_or_else(|| "System service".into())
    };
    let mut seen = SEEN.lock();
    seen.retain(|_, (t, _)| t.elapsed() < Duration::from_secs(60));
    seen.insert(pid, (Instant::now(), a.clone()));
    a
}

fn process_name(pid: u32) -> Option<String> {
    use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};
    let mut s = System::new().ok()?;
    s.refresh_processes_specifics(ProcessesToUpdate::Some(&[Pid::from_u32(pid)]), true, ProcessRefreshKind::nothing());
    s.process(Pid::from_u32(pid)).map(|p| p.name().to_string_lossy().trim_end_matches(".exe").to_string())
}

#[cfg(not(windows))]
fn exe(pid: u32) -> Option<String> {
    use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
    let mut s = System::new().ok()?;
    s.refresh_processes_specifics(ProcessesToUpdate::Some(&[Pid::from_u32(pid)]), true, ProcessRefreshKind::nothing().with_exe(UpdateKind::Always));
    s.process(Pid::from_u32(pid))?.exe().map(|p| p.to_string_lossy().into_owned())
}

#[cfg(windows)]
fn exe(pid: u32) -> Option<String> {
    use windows::{core::PWSTR, Win32::Foundation::CloseHandle, Win32::System::Threading::*};
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 1024];
        let mut n = buf.len() as u32;
        let r = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut n);
        let _ = CloseHandle(h);
        r.ok()?;
        Some(String::from_utf16_lossy(&buf[..n as usize]))
    }
}

/// The name people know a program by.
fn about_name(path: &str) -> String {
    static NAMES: LazyLock<Mutex<HashMap<String, String>>> = LazyLock::new(Default::default);
    if let Some(n) = NAMES.lock().get(path) {
        return n.clone();
    }
    let n = pretty_name(path);
    NAMES.lock().insert(path.to_string(), n.clone());
    n
}

fn pretty_name(path: &str) -> String {
    #[cfg(windows)]
    if let Some(n) = win::description(path).filter(|n| !n.to_lowercase().ends_with(" executable")) {
        return n;
    }
    // "/Applications/Safari.app/Contents/MacOS/Safari" -> "Safari"
    if let Some(p) = path.split('/').find_map(|p| p.strip_suffix(".app")) {
        return p.to_string();
    }
    let f = file_name(path);
    f.strip_suffix(".exe").map(str::to_string).unwrap_or(f)
}

/// Folders that installers don't use but downloaded and dropped files do.
pub fn odd_place(path: &str) -> bool {
    let p = path.replace('\\', "/").to_lowercase();
    ["/temp/", "/tmp/", "/downloads/", "/$recycle.bin/", "/users/public/", "/dev/shm/"].iter().any(|d| p.contains(d))
}

pub fn about(path: &str) -> Arc<About> {
    static SEEN: LazyLock<Mutex<HashMap<String, Arc<About>>>> = LazyLock::new(Default::default);
    if let Some(a) = SEEN.lock().get(path) {
        return a.clone();
    }
    let (trust, publisher) = if path.is_empty() || !Path::new(path).exists() { (Trust::Unknown, String::new()) } else { signature(path) };
    #[cfg(windows)]
    let icon = win::icon(path).unwrap_or_default();
    #[cfg(not(windows))]
    let icon = String::new();
    let a = Arc::new(About { name: about_name(path), publisher, trust, icon, odd_place: odd_place(path) });
    SEEN.lock().insert(path.to_string(), a.clone());
    a
}

#[cfg(windows)]
fn signature(path: &str) -> (Trust, String) {
    win::signature(path)
}
#[cfg(target_os = "macos")]
fn signature(path: &str) -> (Trust, String) {
    let Ok(o) = std::process::Command::new("codesign").args(["-dv", "--verbose=2", path]).output() else { return (Trust::Unknown, String::new()) };
    let t = String::from_utf8_lossy(&o.stderr).into_owned();
    let who = t.lines().find_map(|l| l.strip_prefix("Authority=")).unwrap_or("").to_string();
    if !who.is_empty() {
        let who = who.trim_start_matches("Developer ID Application: ");
        return (Trust::Signed, if who == "Software Signing" { "Apple" } else { who.split(" (").next().unwrap_or(who) }.to_string());
    }
    if t.contains("not signed") || t.contains("Signature=adhoc") { (Trust::Unsigned, String::new()) } else { (Trust::Unknown, String::new()) }
}
#[cfg(not(any(windows, target_os = "macos")))]
fn signature(_: &str) -> (Trust, String) {
    (Trust::Unknown, String::new())
}

pub fn is_public(ip: IpAddr) -> bool {
    !crate::net::is_local(ip)
}

#[cfg(windows)]
pub(crate) mod win {
    use super::Trust;
    use std::{ffi::c_void, mem::size_of};
    use windows::{
        core::{w, GUID, HSTRING, PCWSTR, PWSTR},
        Win32::{
            Foundation::{CloseHandle, HWND, INVALID_HANDLE_VALUE},
            Graphics::Gdi::*,
            Security::{Cryptography::Catalog::*, Cryptography::*, WinTrust::*},
            Storage::FileSystem::*,
            UI::{Shell::*, WindowsAndMessaging::*},
        },
    };

    pub fn description(path: &str) -> Option<String> {
        unsafe {
            let p = HSTRING::from(path);
            let n = GetFileVersionInfoSizeW(&p, None);
            if n == 0 {
                return None;
            }
            let mut data = vec![0u8; n as usize];
            GetFileVersionInfoW(&p, None, n, data.as_mut_ptr() as *mut c_void).ok()?;
            let (mut ptr, mut len) = (std::ptr::null_mut(), 0u32);
            if !VerQueryValueW(data.as_ptr() as *const c_void, w!("\\VarFileInfo\\Translation"), &mut ptr, &mut len).as_bool() || len < 4 {
                return None;
            }
            let lang = std::slice::from_raw_parts(ptr as *const u16, 2);
            for key in ["FileDescription", "ProductName"] {
                let q = HSTRING::from(format!("\\StringFileInfo\\{:04x}{:04x}\\{key}", lang[0], lang[1]));
                if VerQueryValueW(data.as_ptr() as *const c_void, &q, &mut ptr, &mut len).as_bool() && len > 1 {
                    let s = String::from_utf16_lossy(std::slice::from_raw_parts(ptr as *const u16, len as usize));
                    let s = s.trim_matches(['\0', ' ']).to_string();
                    if !s.is_empty() {
                        return Some(s);
                    }
                }
            }
            None
        }
    }

    unsafe fn verify(data: &mut WINTRUST_DATA) -> (bool, String) {
        let mut action: GUID = WINTRUST_ACTION_GENERIC_VERIFY_V2;
        data.cbStruct = size_of::<WINTRUST_DATA>() as u32;
        data.dwUIChoice = WTD_UI_NONE;
        data.fdwRevocationChecks = WTD_REVOKE_NONE;
        data.dwStateAction = WTD_STATEACTION_VERIFY;
        // Never go online for this.
        data.dwProvFlags = WTD_CACHE_ONLY_URL_RETRIEVAL;
        let ok = WinVerifyTrust(HWND(INVALID_HANDLE_VALUE.0), &mut action, data as *mut _ as *mut c_void) == 0;
        let mut who = String::new();
        if ok {
            let prov = WTHelperProvDataFromStateData(data.hWVTStateData);
            let signer = if prov.is_null() { std::ptr::null_mut() } else { WTHelperGetProvSignerFromChain(prov, 0, false, 0) };
            let cert = if signer.is_null() { std::ptr::null_mut() } else { WTHelperGetProvCertFromChain(signer, 0) };
            if !cert.is_null() {
                let mut buf = [0u16; 256];
                let n = CertGetNameStringW((*cert).pCert, CERT_NAME_SIMPLE_DISPLAY_TYPE, 0, None, Some(&mut buf));
                who = String::from_utf16_lossy(&buf[..(n as usize).saturating_sub(1)]);
            }
        }
        data.dwStateAction = WTD_STATEACTION_CLOSE;
        WinVerifyTrust(HWND(INVALID_HANDLE_VALUE.0), &mut action, data as *mut _ as *mut c_void);
        (ok, who)
    }

    pub fn signature(path: &str) -> (Trust, String) {
        unsafe {
            let p = HSTRING::from(path);
            let mut file = WINTRUST_FILE_INFO { cbStruct: size_of::<WINTRUST_FILE_INFO>() as u32, pcwszFilePath: PCWSTR(p.as_ptr()), ..Default::default() };
            let mut data = WINTRUST_DATA { dwUnionChoice: WTD_CHOICE_FILE, ..Default::default() };
            data.Anonymous.pFile = &mut file;
            let (ok, who) = verify(&mut data);
            if ok {
                return (Trust::Signed, who);
            }
            // Many parts of Windows are signed in a separate catalog instead of inside the file.
            let Ok(h) = CreateFileW(&p, FILE_GENERIC_READ.0, FILE_SHARE_READ | FILE_SHARE_DELETE, None, OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, None) else {
                return (Trust::Unknown, String::new());
            };
            let found = in_catalog(h, &p);
            let _ = CloseHandle(h);
            found.map(|w| (Trust::Signed, w)).unwrap_or((Trust::Unsigned, String::new()))
        }
    }

    unsafe fn in_catalog(h: windows::Win32::Foundation::HANDLE, path: &HSTRING) -> Option<String> {
        let mut admin = 0isize;
        CryptCATAdminAcquireContext2(&mut admin, None, w!("SHA256"), None, None).ok()?;
        let mut hash = [0u8; 64];
        let mut n = hash.len() as u32;
        let mut out = None;
        if CryptCATAdminCalcHashFromFileHandle2(admin, h, &mut n, Some(hash.as_mut_ptr()), None).is_ok() {
            let cat = CryptCATAdminEnumCatalogFromHash(admin, &hash[..n as usize], None, None);
            if cat != 0 {
                let mut info = CATALOG_INFO { cbStruct: size_of::<CATALOG_INFO>() as u32, ..Default::default() };
                if CryptCATCatalogInfoFromContext(cat, &mut info, 0).is_ok() {
                    let tag: Vec<u16> = hash[..n as usize].iter().flat_map(|b| format!("{b:02X}").encode_utf16().collect::<Vec<_>>()).chain([0]).collect();
                    let mut c = WINTRUST_CATALOG_INFO {
                        cbStruct: size_of::<WINTRUST_CATALOG_INFO>() as u32,
                        pcwszCatalogFilePath: PCWSTR(info.wszCatalogFile.as_ptr()),
                        pcwszMemberTag: PCWSTR(tag.as_ptr()),
                        pcwszMemberFilePath: PCWSTR(path.as_ptr()),
                        hMemberFile: h,
                        pbCalculatedFileHash: hash.as_mut_ptr(),
                        cbCalculatedFileHash: n,
                        hCatAdmin: admin,
                        ..Default::default()
                    };
                    let mut data = WINTRUST_DATA { dwUnionChoice: WTD_CHOICE_CATALOG, ..Default::default() };
                    data.Anonymous.pCatalog = &mut c;
                    let (ok, who) = verify(&mut data);
                    out = ok.then_some(who);
                }
                let _ = CryptCATAdminReleaseCatalogContext(admin, cat, 0);
            }
        }
        let _ = CryptCATAdminReleaseContext(admin, 0);
        out
    }

    pub fn icon(path: &str) -> Option<String> {
        unsafe {
            let mut info = SHFILEINFOW::default();
            if SHGetFileInfoW(&HSTRING::from(path), FILE_FLAGS_AND_ATTRIBUTES(0), Some(&mut info), size_of::<SHFILEINFOW>() as u32, SHGFI_ICON | SHGFI_LARGEICON) == 0 {
                return None;
            }
            let png = to_png(info.hIcon);
            let _ = DestroyIcon(info.hIcon);
            png.map(|b| format!("data:image/png;base64,{}", base64(&b)))
        }
    }

    unsafe fn to_png(icon: HICON) -> Option<Vec<u8>> {
        let mut ii = ICONINFO::default();
        GetIconInfo(icon, &mut ii).ok()?;
        let mut bm = BITMAP::default();
        GetObjectW(ii.hbmColor.into(), size_of::<BITMAP>() as i32, Some(&mut bm as *mut _ as *mut c_void));
        let (w, h) = (bm.bmWidth, bm.bmHeight);
        let mut px = vec![0u8; (w.max(0) * h.max(0) * 4) as usize];
        let mut bi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() },
            ..Default::default()
        };
        let dc = GetDC(None);
        let got = if px.is_empty() { 0 } else { GetDIBits(dc, ii.hbmColor, 0, h as u32, Some(px.as_mut_ptr() as *mut c_void), &mut bi, DIB_RGB_COLORS) };
        ReleaseDC(None, dc);
        let _ = DeleteObject(ii.hbmColor.into());
        let _ = DeleteObject(ii.hbmMask.into());
        if got == 0 {
            return None;
        }
        for p in px.chunks_exact_mut(4) {
            p.swap(0, 2);
        }
        let mut out = vec![];
        let mut e = png::Encoder::new(&mut out, w as u32, h as u32);
        e.set_color(png::ColorType::Rgba);
        e.set_depth(png::BitDepth::Eight);
        e.write_header().ok()?.write_image_data(&px).ok()?;
        Some(out)
    }

    pub fn base64(b: &[u8]) -> String {
        const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        b.chunks(3)
            .flat_map(|c| {
                let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
                (0..4).map(move |i| if i <= c.len() { T[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' })
            })
            .collect()
    }

    #[allow(unused)]
    fn unused(_: PWSTR) {}

    #[cfg(test)]
    mod tests {
        #[test]
        fn base64_matches_the_standard() {
            for (a, b) in [("", ""), ("f", "Zg=="), ("fo", "Zm8="), ("foo", "Zm9v"), ("foobar", "Zm9vYmFy")] {
                assert_eq!(super::base64(a.as_bytes()), b);
            }
        }
        #[test]
        fn windows_files_are_signed_and_named() {
            let win = std::env::var("SystemRoot").unwrap();
            for f in ["explorer.exe", "System32\\svchost.exe", "System32\\notepad.exe"] {
                let p = format!("{win}\\{f}");
                let (t, who) = super::signature(&p);
                assert_eq!(t, super::Trust::Signed, "{f}");
                assert!(who.contains("Microsoft"), "{f}: {who}");
            }
            assert_eq!(super::description(&format!("{win}\\explorer.exe")).as_deref(), Some("Windows Explorer"));
            assert!(super::icon(&format!("{win}\\explorer.exe")).unwrap().len() > 200);
            // This test program itself carries no signature.
            assert_eq!(super::signature(&std::env::current_exe().unwrap().to_string_lossy()).0, super::Trust::Unsigned);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn finds_the_program_behind_a_connection() {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let c = std::net::TcpStream::connect(l.local_addr().unwrap()).unwrap();
        let a = owner(c.local_addr().unwrap()).unwrap();
        assert_eq!(a.pid, std::process::id());
        assert!(!a.path.is_empty() && !a.name.is_empty());
        assert!(sockets().iter().any(|s| s.listening && s.pid == a.pid && s.local.port() == l.local_addr().unwrap().port()));
    }
    #[test]
    fn odd_places() {
        assert!(odd_place("C:\\Users\\You\\AppData\\Local\\Temp\\x.exe") && odd_place("/tmp/a") && odd_place("/home/you/Downloads/b"));
        assert!(!odd_place("C:\\Program Files\\Google\\Chrome\\chrome.exe") && !odd_place("/usr/bin/curl"));
    }
}
