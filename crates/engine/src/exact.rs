//! The exact monitor for Windows. The figures Windows keeps by itself miss a lot of traffic, so this
//! listens to the network events of the kernel and counts every byte. That needs administrator rights,
//! so it runs as a separate small process that does nothing but count and report to LaneFuse.
#![cfg_attr(not(windows), allow(dead_code))]
use serde::{Deserialize, Serialize};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

/// Bytes a program exchanged with one address during the last second.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Flow {
    pub path: String,
    pub name: String,
    pub local: IpAddr,
    pub remote: IpAddr,
    pub port: u16,
    pub udp: bool,
    pub rx: u64,
    pub tx: u64,
}

#[derive(Debug, PartialEq, Eq, Hash, Clone, Copy)]
struct Key {
    pid: u32,
    local: IpAddr,
    remote: IpAddr,
    port: u16,
    udp: bool,
}

/// Reads one event of the provider "Microsoft-Windows-Kernel-Network": who, and how many bytes in and out.
fn parse(id: u16, d: &[u8]) -> Option<(Key, u64, u64)> {
    let (v6, udp, sent) = match id {
        10 => (false, false, true),
        11 => (false, false, false),
        26 => (true, false, true),
        27 => (true, false, false),
        42 => (false, true, true),
        43 => (false, true, false),
        58 => (true, true, true),
        59 => (true, true, false),
        _ => return None,
    };
    let n32 = |at: usize| Some(u32::from_le_bytes(d.get(at..at + 4)?.try_into().ok()?));
    let port = |at: usize| Some(u16::from_be_bytes(d.get(at..at + 2)?.try_into().ok()?));
    let ip = |at: usize| -> Option<IpAddr> {
        Some(if v6 { Ipv6Addr::from(<[u8; 16]>::try_from(d.get(at..at + 16)?).ok()?).to_canonical() } else { Ipv4Addr::from(<[u8; 4]>::try_from(d.get(at..at + 4)?).ok()?).into() })
    };
    let w = if v6 { 16 } else { 4 };
    let (pid, size) = (n32(0)?, n32(4)? as u64);
    let (a, b) = (ip(8)?, ip(8 + w)?);
    let (pa, pb) = (port(8 + 2 * w)?, port(10 + 2 * w)?);
    // Which of the two is the other side differs between events, so go by the address itself.
    let public = |i: IpAddr| !crate::net::is_local(i);
    let (local, remote, port) = match (public(a), public(b)) {
        (true, false) => (b, a, pa),
        (false, true) => (a, b, pb),
        // Computers with a public address of their own.
        (true, true) => (b, a, pa),
        _ => return None,
    };
    Some((Key { pid, local, remote, port, udp }, if sent { 0 } else { size }, if sent { size } else { 0 }))
}

/// The process number and file of a program that starts. The layout differs between Windows versions, but the
/// number always comes first and the file is the only text that begins like this.
#[cfg_attr(not(windows), allow(dead_code))]
fn started(id: u16, d: &[u8]) -> Option<(u32, String)> {
    let pid = u32::from_le_bytes(d.get(..4)?.try_into().ok()?);
    let head: Vec<u8> = "\\Device\\".encode_utf16().flat_map(u16::to_le_bytes).collect();
    let at = (id == 1).then(|| d.windows(head.len()).position(|w| w == head)).flatten()?;
    let text: Vec<u16> = d[at..].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|c| *c != 0).collect();
    Some((pid, String::from_utf16_lossy(&text)))
}

#[cfg(windows)]
pub use win::{helper, launch};

#[cfg(windows)]
mod win {
    use super::*;
    use anyhow::{bail, ensure, Result};
    use parking_lot::Mutex;
    use std::{
        collections::HashMap,
        io::{BufRead, BufReader, Write},
        net::{TcpListener, TcpStream},
        time::{Duration, Instant},
    };
    use windows::{
        core::{w, GUID, HSTRING, PCWSTR, PWSTR},
        Win32::{
            Storage::FileSystem::QueryDosDeviceW,
            System::Diagnostics::Etw::*,
            UI::{Shell::*, WindowsAndMessaging::SW_HIDE},
        },
    };

    const NAME: PCWSTR = w!("LaneFuse-Monitor");
    const PROVIDER: GUID = GUID::from_u128(0x7dd42a49_5329_4832_8dfd_43d979153a88);
    /// Says which program starts, so that one that lives for half a second still gets its name.
    const PROCESSES: GUID = GUID::from_u128(0x22fb2cd6_0e7b_422b_a0c7_2fad1fd0e716);
    static COUNTS: Mutex<Option<HashMap<Key, (u64, u64)>>> = Mutex::new(None);
    static STARTED: Mutex<Option<HashMap<u32, String>>> = Mutex::new(None);

    /// "\\Device\\HarddiskVolume3" -> "C:"
    fn drives() -> Vec<(String, String)> {
        ('A'..='Z')
            .filter_map(|c| {
                let (d, mut buf) = (HSTRING::from(format!("{c}:")), [0u16; 512]);
                let n = unsafe { QueryDosDeviceW(&d, Some(&mut buf)) } as usize;
                let first = buf[..n].split(|x| *x == 0).next().filter(|f| !f.is_empty())?;
                Some((String::from_utf16_lossy(first) + "\\", format!("{c}:\\")))
            })
            .collect()
    }

    unsafe extern "system" fn on_event(e: *mut EVENT_RECORD) {
        let e = &*e;
        if e.UserData.is_null() {
            return;
        }
        let d = std::slice::from_raw_parts(e.UserData as *const u8, e.UserDataLength as usize);
        if e.EventHeader.ProviderId == PROCESSES {
            if let Some((pid, path)) = started(e.EventHeader.EventDescriptor.Id, d) {
                let mut s = STARTED.lock();
                let s = s.get_or_insert_default();
                if s.len() > 20_000 {
                    s.clear();
                }
                s.insert(pid, path);
            }
            return;
        }
        if let Some((k, rx, tx)) = parse(e.EventHeader.EventDescriptor.Id, d) {
            let mut c = COUNTS.lock();
            let v = c.get_or_insert_default().entry(k).or_default();
            *v = (v.0 + rx, v.1 + tx);
        }
    }

    #[repr(C)]
    struct Props {
        p: EVENT_TRACE_PROPERTIES,
        name: [u16; 64],
    }
    fn props() -> Props {
        let mut p = Props { p: Default::default(), name: [0; 64] };
        p.p.Wnode.BufferSize = std::mem::size_of::<Props>() as u32;
        p.p.Wnode.Flags = WNODE_FLAG_TRACED_GUID;
        p.p.Wnode.ClientContext = 1;
        p.p.LogFileMode = EVENT_TRACE_REAL_TIME_MODE;
        p.p.BufferSize = 256;
        p.p.MinimumBuffers = 8;
        p.p.MaximumBuffers = 64;
        p.p.FlushTimer = 1;
        p.p.LoggerNameOffset = std::mem::size_of::<EVENT_TRACE_PROPERTIES>() as u32;
        p
    }
    /// Ends a session a crash left behind, found by its name.
    fn stop_old() {
        let mut p = props();
        unsafe {
            let _ = ControlTraceW(CONTROLTRACE_HANDLE::default(), NAME, &mut p.p, EVENT_TRACE_CONTROL_STOP);
        }
    }
    /// Ends our own session only. By name, it could hit the one of a helper that was started since.
    fn stop(session: CONTROLTRACE_HANDLE) {
        let mut p = props();
        unsafe {
            let _ = ControlTraceW(session, PCWSTR::null(), &mut p.p, EVENT_TRACE_CONTROL_STOP);
        }
    }

    /// The part that runs as administrator: counts, and writes one line of JSON per second to LaneFuse.
    pub fn helper(port: u16, token: &str) -> Result<()> {
        let mut out = TcpStream::connect(("127.0.0.1", port))?;
        writeln!(out, "{token}")?;
        stop_old();
        let mut session = CONTROLTRACE_HANDLE::default();
        unsafe {
            let mut p = props();
            let r = StartTraceW(&mut session, NAME, &mut p.p);
            if r.0 != 0 {
                writeln!(out, "error {}", r.0)?;
                bail!("StartTrace: {}", r.0);
            }
            let r = EnableTraceEx2(session, &PROVIDER, EVENT_CONTROL_CODE_ENABLE_PROVIDER.0, TRACE_LEVEL_INFORMATION as u8, 0, 0, 0, None);
            if r.0 != 0 {
                stop(session);
                writeln!(out, "error {}", r.0)?;
                bail!("EnableTrace: {}", r.0);
            }
            // 0x10: only programs that start and end. Without it everything still works, with fewer names.
            let _ = EnableTraceEx2(session, &PROCESSES, EVENT_CONTROL_CODE_ENABLE_PROVIDER.0, TRACE_LEVEL_INFORMATION as u8, 0x10, 0, 0, None);
            std::thread::spawn(move || {
                let mut f = EVENT_TRACE_LOGFILEW { LoggerName: PWSTR(NAME.0 as *mut u16), ..Default::default() };
                f.Anonymous1.ProcessTraceMode = PROCESS_TRACE_MODE_REAL_TIME | PROCESS_TRACE_MODE_EVENT_RECORD;
                f.Anonymous2.EventRecordCallback = Some(on_event);
                let h = OpenTraceW(&mut f);
                let _ = ProcessTrace(&[h], None, None);
                stop(session);
                std::process::exit(0);
            });
        }
        let mut names: HashMap<u32, crate::apps::App> = HashMap::new();
        let drives = drives();
        let mut n = 0u32;
        loop {
            std::thread::sleep(Duration::from_secs(1));
            n += 1;
            if n % 30 == 0 {
                names.clear(); // process numbers are used again
            }
            let flows: Vec<Flow> = COUNTS
                .lock()
                .take()
                .unwrap_or_default()
                .into_iter()
                .map(|(k, (rx, tx))| {
                    let new = STARTED.lock().get_or_insert_default().get(&k.pid).map(|p| drives.iter().find_map(|(dev, dos)| p.strip_prefix(dev.as_str()).map(|r| format!("{dos}{r}"))).unwrap_or(p.clone()));
                    let a = names.entry(k.pid).or_insert_with(|| crate::apps::app(k.pid));
                    if let Some(p) = new.filter(|p| *p != a.path) {
                        *a = crate::apps::from_path(k.pid, p);
                    }
                    Flow { path: a.path.clone(), name: a.name.clone(), local: k.local, remote: k.remote, port: k.port, udp: k.udp, rx, tx }
                })
                .collect();
            // LaneFuse has closed: stop counting and leave.
            if writeln!(out, "{}", serde_json::to_string(&flows)?).is_err() {
                stop(session);
                return Ok(());
            }
        }
    }

    /// Asks Windows for permission, starts the helper and hands over what it reports. Returns once it runs.
    /// Dropping the returned stream (or closing LaneFuse) ends the helper.
    pub fn launch(mut on: impl FnMut(Option<Vec<Flow>>) + Send + 'static) -> Result<TcpStream> {
        let l = TcpListener::bind("127.0.0.1:0")?;
        let token = format!("{:032x}", rand::random::<u128>());
        let exe = HSTRING::from(std::env::current_exe()?.as_os_str());
        let args = HSTRING::from(format!("--exact-monitor {} {token}", l.local_addr()?.port()));
        unsafe {
            let mut i = SHELLEXECUTEINFOW { cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32, lpVerb: w!("runas"), lpFile: PCWSTR(exe.as_ptr()), lpParameters: PCWSTR(args.as_ptr()), nShow: SW_HIDE.0, ..Default::default() };
            if ShellExecuteExW(&mut i).is_err() {
                bail!("Windows did not get permission, so the exact monitor stays off.");
            }
        }
        l.set_nonblocking(true)?;
        let t0 = Instant::now();
        let (s, mut lines) = loop {
            ensure!(t0.elapsed() < Duration::from_secs(15), "The exact monitor did not start.");
            if let Ok((s, _)) = l.accept() {
                s.set_nonblocking(false)?;
                s.set_read_timeout(Some(Duration::from_secs(8)))?;
                let mut r = BufReader::new(s.try_clone()?);
                let mut line = String::new();
                if r.read_line(&mut line).is_ok() && line.trim() == token {
                    break (s, r);
                }
            }
            std::thread::sleep(Duration::from_millis(50));
        };
        let mut line = String::new();
        lines.read_line(&mut line)?;
        ensure!(!line.starts_with("error"), "Windows refused to start the exact monitor ({}).", line.trim());
        std::thread::spawn(move || {
            loop {
                if let Ok(f) = serde_json::from_str(&line) {
                    on(Some(f));
                }
                line.clear();
                if !matches!(lines.read_line(&mut line), Ok(n) if n > 0) {
                    break on(None);
                }
            }
        });
        Ok(s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reads_program_starts() {
        let file: Vec<u8> = "\\Device\\HarddiskVolume3\\a b\\x.exe\0rest".encode_utf16().flat_map(u16::to_le_bytes).collect();
        let e = [&77u32.to_le_bytes()[..], &[9; 41], &file].concat(); // an odd distance, as after a SID
        assert_eq!(started(1, &e), Some((77, "\\Device\\HarddiskVolume3\\a b\\x.exe".into())));
        assert_eq!(started(2, &e), None, "a program that ends");
        assert_eq!(started(1, &[1, 0, 0]), None);
        assert_eq!(started(1, &[1; 60]), None);
    }
    #[test]
    fn reads_kernel_events() {
        let v4 = |a: [u8; 4], b: [u8; 4]| [&7u32.to_le_bytes()[..], &1500u32.to_le_bytes(), &a, &b, &443u16.to_be_bytes(), &51000u16.to_be_bytes(), &[0; 8]].concat();
        let k = Key { pid: 7, local: [192, 168, 1, 5].into(), remote: [1, 1, 1, 1].into(), port: 443, udp: false };
        assert_eq!(parse(11, &v4([1, 1, 1, 1], [192, 168, 1, 5])), Some((k, 1500, 0)));
        assert_eq!(parse(10, &v4([1, 1, 1, 1], [192, 168, 1, 5])), Some((k, 0, 1500)));
        assert_eq!(parse(43, &v4([1, 1, 1, 1], [192, 168, 1, 5])), Some((Key { udp: true, ..k }, 1500, 0)));
        let turned = parse(11, &v4([192, 168, 1, 5], [1, 1, 1, 1])).unwrap().0;
        assert_eq!((turned.remote, turned.port), (k.remote, 51000), "sides swapped: the port follows its address");
        assert_eq!(parse(11, &v4([127, 0, 0, 1], [127, 0, 0, 1])), None, "traffic inside the computer");
        assert_eq!(parse(11, &[0; 9]), None, "cut short");
        assert_eq!(parse(99, &[0; 60]), None);
        let mut six = [&7u32.to_le_bytes()[..], &90u32.to_le_bytes()].concat();
        six.extend("2606:4700::1111".parse::<Ipv6Addr>().unwrap().octets());
        six.extend("fe80::1".parse::<Ipv6Addr>().unwrap().octets());
        six.extend([1, 187, 200, 0]);
        let (k, rx, _) = parse(27, &six).unwrap();
        assert_eq!((k.remote.to_string().as_str(), k.port, rx), ("2606:4700::1111", 443, 90));
    }
}
