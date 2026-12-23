//! Downloads one file over all links at once. A normal download is a single connection and stays on one
//! link; this asks for different pieces of the same file through each link and puts them together.
use crate::{
    engine::{now_ms, Engine, LinkState},
    net,
};
use anyhow::{anyhow, bail, ensure, Result};
use futures_util::StreamExt;
use parking_lot::Mutex;
use reqwest::{header, StatusCode, Url};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, VecDeque},
    fs::{File, OpenOptions},
    net::Ipv4Addr,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering::Relaxed},
        Arc,
    },
    time::{Duration, Instant},
};
use tokio_util::sync::CancellationToken;

/// Connections per link.
const LANES: usize = 4;
/// Not worth splitting further: a new request costs more than it saves.
const SMALLEST: u64 = 512 << 10;

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", tag = "type", content = "text")]
pub enum State {
    Starting,
    Running,
    Done,
    Stopped,
    Failed(String),
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct View {
    pub id: u64,
    pub url: String,
    pub name: String,
    pub path: String,
    pub size: u64,
    pub done: u64,
    pub rate: f64,
    pub by_link: BTreeMap<String, u64>,
    pub rate_by_link: BTreeMap<String, f64>,
    pub state: State,
    /// The server allows only one connection, so only one link could help.
    pub single: bool,
    pub sha256: String,
    pub started: u64,
    pub seconds: f64,
    /// The file as a strip of cells: 0 = still missing, 1 = came over the first link in `links`, and so on.
    pub map: Vec<u8>,
    pub links: Vec<String>,
}
const CELLS: u64 = 160;

struct Piece {
    /// Next byte to write, and where to stop. One lock for both, so that no byte is ever counted twice.
    span: Mutex<(u64, u64)>,
    /// Bytes per second of whoever fetches it.
    rate: AtomicU64,
}
impl Piece {
    fn new(pos: u64, end: u64, rate: u64) -> Arc<Self> {
        Arc::new(Self { span: Mutex::new((pos, end)), rate: rate.max(1).into() })
    }
    fn left(&self) -> u64 {
        let s = self.span.lock();
        s.1 - s.0
    }
    fn seconds_left(&self) -> f64 {
        self.left() as f64 / self.rate.load(Relaxed).max(1) as f64
    }
}

pub struct Download {
    view: Mutex<View>,
    counts: Mutex<BTreeMap<String, Arc<AtomicU64>>>,
    pub stop: CancellationToken,
}
impl Download {
    pub fn view(&self) -> View {
        self.view.lock().clone()
    }
}

/// Keeps a server-supplied name from leaving the download folder or breaking the file system.
pub fn safe_name(s: &str) -> String {
    let s = s.rsplit(['/', '\\']).next().unwrap_or("");
    let s: String = s.chars().map(|c| if c.is_control() || "<>:\"|?*".contains(c) { '_' } else { c }).collect();
    // File systems count bytes, and one letter can take up to four. The end stays, it says what kind of file it is.
    let s = s.trim_matches([' ', '.']);
    let ext = s.rfind('.').map(|i| &s[i..]).filter(|e| e.len() <= 20).unwrap_or("");
    let mut n = (s.len() - ext.len()).min(200);
    while !s.is_char_boundary(n) {
        n -= 1;
    }
    let s = format!("{}{ext}", &s[..n]);
    let stem = s.split('.').next().unwrap_or("").trim_end().to_uppercase();
    let numbered = stem.chars().count() == 4 && (stem.starts_with("COM") || stem.starts_with("LPT"));
    let reserved = ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"].contains(&stem.as_str()) || numbered;
    if s.is_empty() { "download".into() } else if reserved { format!("_{s}") } else { s }
}

fn unescape(s: &str) -> String {
    let (b, mut out, mut i) = (s.as_bytes(), vec![], 0);
    while i < b.len() {
        let hex = |c: Option<&u8>| c.and_then(|c| (*c as char).to_digit(16));
        match (b[i], hex(b.get(i + 1)), hex(b.get(i + 2))) {
            (b'%', Some(h), Some(l)) => {
                out.push((h * 16 + l) as u8);
                i += 3;
            }
            (c, ..) => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn name_from(disposition: Option<&str>, url: &Url) -> String {
    let from = disposition.and_then(|d| {
        let star = d.split(';').find_map(|p| p.trim().strip_prefix("filename*=")).and_then(|v| v.split("''").nth(1)).map(unescape);
        star.or_else(|| d.split(';').find_map(|p| p.trim().strip_prefix("filename=")).map(|v| v.trim_matches('"').to_string()))
    });
    safe_name(&from.unwrap_or_else(|| unescape(url.path_segments().and_then(|mut s| s.next_back()).unwrap_or(""))))
}

/// "movie.mkv", or "movie (1).mkv" if that exists.
fn free_path(dir: &Path, name: &str) -> PathBuf {
    let (stem, ext) = match name.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() => (s.to_string(), format!(".{e}")),
        _ => (name.to_string(), String::new()),
    };
    (0..)
        .map(|n| dir.join(if n == 0 { name.to_string() } else { format!("{stem} ({n}){ext}") }))
        .find(|p| !p.exists() && !part(p).exists())
        .expect("endless")
}
fn part(p: &Path) -> PathBuf {
    let mut s = p.as_os_str().to_owned();
    s.push(".part");
    s.into()
}

fn write_at(f: &File, b: &[u8], at: u64) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::fs::FileExt;
        let mut n = 0;
        while n < b.len() {
            n += f.seek_write(&b[n..], at + n as u64)?;
        }
        Ok(())
    }
    #[cfg(unix)]
    std::os::unix::fs::FileExt::write_all_at(f, b, at)
}

/// Windows would fill everything before the first far-away write with zeros, and all other writes would wait
/// for that. A sparse file skips it.
fn allow_gaps(_f: &File) {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::{Foundation::HANDLE, System::{Ioctl::FSCTL_SET_SPARSE, IO::DeviceIoControl}};
        let _ = DeviceIoControl(HANDLE(std::os::windows::io::AsRawHandle::as_raw_handle(_f)), FSCTL_SET_SPARSE, None, 0, None, 0, None, None);
    }
}

/// Marks the file as downloaded, so Windows checks it before it runs, like a browser would.
fn mark_downloaded(_p: &Path, _url: &str) {
    #[cfg(windows)]
    {
        let mut s = _p.as_os_str().to_owned();
        s.push(":Zone.Identifier");
        let _ = std::fs::write(PathBuf::from(s), format!("[ZoneTransfer]\r\nZoneId=3\r\nHostUrl={_url}\r\n"));
    }
}

/// Cuts the file into one piece per connection, larger ones for faster links, so all finish together.
/// `rates` holds the expected bytes per second of each connection.
fn cut(size: u64, rates: &[u64]) -> Vec<Arc<Piece>> {
    let sum: f64 = rates.iter().map(|r| *r as f64).sum();
    let (mut out, mut at, mut part) = (vec![], 0, 0.0);
    for (i, r) in rates.iter().enumerate() {
        part += *r as f64 / sum;
        let end = if i + 1 == rates.len() { size } else { (size as f64 * part).round() as u64 };
        out.push(Piece::new(at, end, *r));
        at = end;
    }
    out
}

/// Takes a waiting piece. If there is none, helps the connection that would need the longest: it keeps
/// the part it can finish in the same time as we finish ours.
fn next_piece(waiting: &Mutex<VecDeque<Arc<Piece>>>, active: &Mutex<Vec<Arc<Piece>>>, my_rate: u64) -> Option<Arc<Piece>> {
    let mut active = active.lock();
    active.retain(|p| p.left() > 0);
    let got = match waiting.lock().pop_front() {
        Some(p) => {
            p.rate.store(my_rate.max(1), Relaxed);
            p
        }
        None => {
            let slow = active.iter().max_by(|a, b| a.seconds_left().total_cmp(&b.seconds_left()))?;
            let its = slow.rate.load(Relaxed);
            let mut span = slow.span.lock();
            let (left, end) = (span.1 - span.0, span.1);
            let mine = (left as f64 * my_rate as f64 / (my_rate + its).max(1) as f64) as u64;
            if mine < SMALLEST {
                return None;
            }
            span.1 = end - mine;
            Piece::new(end - mine, end, my_rate)
        }
    };
    active.push(got.clone());
    Some(got)
}

struct Job {
    url: Url,
    tag: Option<String>,
    file: File,
    waiting: Mutex<VecDeque<Arc<Piece>>>,
    active: Mutex<Vec<Arc<Piece>>>,
    total: AtomicU64,
    size: u64,
    map: Mutex<Vec<u8>>,
    /// Set when the disk fails, which no other link can help with.
    broken: Mutex<Option<String>>,
}

async fn fetch(j: &Job, c: &reqwest::Client, p: &Piece, count: &AtomicU64, link: u8) -> Result<()> {
    let (from, to) = *p.span.lock();
    let mut q = c.get(j.url.clone()).header(header::RANGE, format!("bytes={from}-{}", to - 1)).header(header::ACCEPT_ENCODING, "identity");
    if let Some(t) = &j.tag {
        q = q.header(header::IF_RANGE, t);
    }
    // Some servers accept a connection and then never answer.
    let r = tokio::time::timeout(Duration::from_secs(20), q.send()).await??;
    ensure!(r.status() == StatusCode::PARTIAL_CONTENT, "the server answered {}", r.status());
    let range = r.headers().get(header::CONTENT_RANGE).and_then(|v| v.to_str().ok()).unwrap_or("");
    ensure!(range.starts_with(&format!("bytes {from}-")), "the server sent the wrong part of the file");
    ensure!(range.ends_with(&format!("/{}", j.size)) || range.ends_with("/*"), "the file changed on the server");
    let mut s = r.bytes_stream();
    let (t0, mut t) = (Instant::now(), Instant::now());
    while let Some(b) = tokio::time::timeout(Duration::from_secs(20), s.next()).await? {
        let b = b?;
        if t.elapsed() > Duration::from_millis(200) {
            t = Instant::now();
            p.rate.store(((p.span.lock().0 - from) as f64 / t0.elapsed().as_secs_f64()) as u64, Relaxed);
        }
        // Another connection may have taken over the rest meanwhile.
        let (at, n, full) = {
            let mut span = p.span.lock();
            let (at, n) = (span.0, b.len().min((span.1 - span.0) as usize));
            span.0 += n as u64;
            (at, n, span.0 == span.1)
        };
        if let Err(e) = write_at(&j.file, &b[..n], at) {
            p.span.lock().0 = at; // these bytes are still missing
            *j.broken.lock() = Some(e.to_string());
            return Err(e.into());
        }
        count.fetch_add(n as u64, Relaxed);
        j.total.fetch_add(n as u64, Relaxed);
        if n > 0 {
            let cell = |b: u64| (b as u128 * CELLS as u128 / j.size as u128) as usize;
            j.map.lock()[cell(at)..=cell(at + n as u64 - 1)].fill(link);
        }
        if full {
            if at + n as u64 == to {
                // Reading the end mark lets the next request use this connection again.
                let _ = tokio::time::timeout(Duration::from_millis(200), s.next()).await;
            }
            return Ok(());
        }
    }
    ensure!(p.left() == 0, "the connection ended early");
    Ok(())
}

/// Whoever is free next continues exactly where this one stopped, maybe on another link.
/// Returns how far it got.
fn give_back(j: &Job, p: &Piece) -> u64 {
    let (pos, end) = {
        let mut span = p.span.lock();
        let was = *span;
        span.1 = span.0; // no longer ours
        was
    };
    if pos < end {
        j.waiting.lock().push_front(Piece::new(pos, end, 1));
    }
    pos
}

/// One connection. It fetches pieces until the file is complete, because a piece of a link that dies
/// needs someone to take it over. `stop` ends it early: the download was stopped, or its link reached its limit.
async fn lane(j: Arc<Job>, l: Arc<LinkState>, c: reqwest::Client, count: Arc<AtomicU64>, stop: CancellationToken, first: Option<Arc<Piece>>, mut rate: u64, link: u8) {
    let mut misses = 0;
    let mut first = first;
    while misses < 6 && !stop.is_cancelled() && j.total.load(Relaxed) < j.size && j.broken.lock().is_none() {
        let got = if first.is_some() || l.up.load(Relaxed) { first.take().or_else(|| next_piece(&j.waiting, &j.active, rate)) } else { None };
        let Some(p) = got else {
            tokio::time::sleep(Duration::from_millis(200)).await;
            continue;
        };
        let before = p.span.lock().0;
        let r = tokio::select! {
            r = fetch(&j, &c, &p, &count, link) => r,
            _ = stop.cancelled() => Err(anyhow!("stopped")),
            _ = l.gone() => Err(anyhow!("the link is down")),
        };
        match r {
            Ok(()) => {
                misses = 0;
                rate = p.rate.load(Relaxed);
            }
            Err(_) => {
                rate /= 2;
                // A connection that got something done is worth another try, however often it breaks.
                misses = if give_back(&j, &p) > before { 1 } else { misses + 1 };
                if stop.is_cancelled() {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(300 << misses)).await;
            }
        }
    }
    if let Some(p) = first {
        give_back(&j, &p); // stopped before it began
    }
}

/// The connections of one link.
struct Crew {
    link: Arc<LinkState>,
    ip: Ipv4Addr,
    stop: CancellationToken,
}

pub fn start(e: &Arc<Engine>, url: &str, dir: &Path) -> Result<Arc<Download>> {
    let url = Url::parse(url.trim()).map_err(|_| anyhow!("That is not a web address."))?;
    ensure!(matches!(url.scheme(), "http" | "https"), "Only http and https links can be downloaded.");
    ensure!(dir.is_dir(), "The download folder does not exist.");
    let v = View {
        id: rand::random::<u32>() as u64,
        url: url.to_string(),
        name: name_from(None, &url),
        path: String::new(),
        size: 0,
        done: 0,
        rate: 0.0,
        by_link: BTreeMap::new(),
        rate_by_link: BTreeMap::new(),
        state: State::Starting,
        single: false,
        sha256: String::new(),
        started: now_ms(),
        seconds: 0.0,
        map: vec![],
        links: vec![],
    };
    let d = Arc::new(Download { view: Mutex::new(v), counts: Default::default(), stop: CancellationToken::new() });
    let (d2, e, dir) = (d.clone(), e.clone(), dir.to_path_buf());
    tokio::spawn(async move {
        if let Err(x) = run(&e, &d2, url, &dir).await {
            let stopped = d2.stop.is_cancelled();
            d2.view.lock().state = if stopped { State::Stopped } else { State::Failed(x.to_string()) };
        }
        d2.view.lock().rate = 0.0;
        d2.view.lock().rate_by_link.clear();
    });
    Ok(d)
}

async fn run(e: &Arc<Engine>, d: &Arc<Download>, url: Url, dir: &Path) -> Result<()> {
    let t0 = Instant::now();
    let states = e.workers();
    let links: Vec<_> = states.iter().map(|l| l.info()).collect();
    let clients = links.iter().map(|l| Ok((l.clone(), net::http(l).http1_only().build()?))).collect::<Result<Vec<_>>>()?;
    // Ask for the first byte only: the answer tells the size and whether pieces are possible.
    let mut first = None;
    let mut why = anyhow!("No link is switched on.");
    for (l, c) in &clients {
        let r = c.get(url.clone()).header(header::RANGE, "bytes=0-0").header(header::ACCEPT_ENCODING, "identity").timeout(Duration::from_secs(15)).send().await;
        match r {
            Ok(r) if r.status().is_success() => {
                first = Some((l.clone(), c.clone(), r));
                break;
            }
            Ok(r) => why = anyhow!("The server answered {}.", r.status()),
            Err(x) => {
                let x = x.without_url();
                let mut root: &dyn std::error::Error = &x;
                while let Some(s) = root.source() {
                    root = s;
                }
                why = anyhow!("{} could not reach the server ({root}).", l.name)
            }
        }
    }
    let Some((l0, c0, r)) = first else { return Err(why) };
    let head = |h: header::HeaderName| r.headers().get(h).and_then(|v| v.to_str().ok()).map(str::to_string);
    let size: u64 = head(header::CONTENT_RANGE).and_then(|v| v.rsplit('/').next()?.parse().ok()).unwrap_or(0);
    let pieces = r.status() == StatusCode::PARTIAL_CONTENT && size > 0;
    let path = free_path(dir, &name_from(head(header::CONTENT_DISPOSITION).as_deref(), r.url()));
    // Weak tags ("W/...") can't be used to make sure all pieces are from the same file.
    let tag = head(header::ETAG).filter(|t| !t.starts_with("W/")).or_else(|| head(header::LAST_MODIFIED));
    let final_url = r.url().clone();
    {
        let mut v = d.view.lock();
        v.name = path.file_name().unwrap_or_default().to_string_lossy().into();
        v.path = path.to_string_lossy().into();
        v.size = size;
        v.single = !pieces;
        v.state = State::Running;
    }
    let tmp = part(&path);
    let file = OpenOptions::new().write(true).create_new(true).open(&tmp)?;
    let cleanup = scopeguard(&tmp);
    let meter = |total: &AtomicU64, last: &mut (Instant, BTreeMap<String, u64>, f64)| {
        let s = last.0.elapsed().as_secs_f64().max(0.001);
        let now: BTreeMap<String, u64> = d.counts.lock().iter().map(|(k, v)| (k.clone(), v.load(Relaxed))).collect();
        let mut v = d.view.lock();
        let mut sum = 0.0;
        for (k, n) in &now {
            let r = (n - last.1.get(k).copied().unwrap_or(0)) as f64 / s;
            let old = v.rate_by_link.get(k).copied().unwrap_or(r);
            let r = old * 0.6 + r * 0.4;
            v.rate_by_link.insert(k.clone(), r);
            sum += r;
        }
        v.rate = sum;
        v.by_link = now.clone();
        v.done = total.load(Relaxed);
        v.seconds = t0.elapsed().as_secs_f64();
        last.0 = Instant::now();
        last.1 = now;
    };
    let mut last = (Instant::now(), BTreeMap::new(), 0.0);

    if pieces {
        let mut r = r;
        let _ = tokio::time::timeout(Duration::from_secs(2), r.chunk()).await; // lets the first piece use this connection
        drop(r);
        allow_gaps(&file);
        file.set_len(size)?;
        // One rate per connection, grouped by link. Small files don't need all of them.
        let lanes_each = LANES.min((size / (links.len() as u64 * SMALLEST)).max(1) as usize);
        let rates: Vec<u64> = states.iter().flat_map(|l| std::iter::repeat_n((l.capacity() / lanes_each as f64) as u64, lanes_each)).collect();
        let mut first: VecDeque<_> = cut(size, &rates).into();
        let j = Arc::new(Job { url: final_url.clone(), tag, file, waiting: Default::default(), active: Mutex::new(first.iter().cloned().collect()), total: AtomicU64::new(0), size, map: Mutex::new(vec![0; CELLS as usize]), broken: Default::default() });
        let mut lanes = tokio::task::JoinSet::new();
        let mut crews: Vec<Crew> = vec![];
        let mut hire = |lanes: &mut tokio::task::JoinSet<()>, l: &Arc<LinkState>, c: &reqwest::Client| {
            let (id, stop) = (l.id(), d.stop.child_token());
            // A link that comes back keeps its number, which is its colour in the picture of the file.
            let n = {
                let all = &mut d.view.lock().links;
                all.iter().position(|x| *x == id).unwrap_or_else(|| {
                    all.push(id.clone());
                    all.len() - 1
                })
            };
            let count = d.counts.lock().entry(id).or_default().clone();
            for _ in 0..lanes_each {
                let p = first.pop_front();
                let rate = p.as_ref().map_or((l.capacity() / lanes_each as f64) as u64, |p| p.rate.load(Relaxed));
                lanes.spawn(lane(j.clone(), l.clone(), c.clone(), count.clone(), stop.clone(), p, rate, n as u8 + 1));
            }
            Crew { link: l.clone(), ip: l.info().ip, stop }
        };
        for ((_, c), l) in clients.iter().zip(&states) {
            crews.push(hire(&mut lanes, l, c));
        }
        let mut tick = tokio::time::interval(Duration::from_millis(250));
        let mut moved = (Instant::now(), 0);
        loop {
            // A link that was unplugged, switched off or reached its data limit leaves, and the others do its
            // part. One that comes back joins again, and a backup link steps in when no other works.
            let may = e.workers();
            crews.retain(|c| {
                let stays = may.iter().any(|l| Arc::ptr_eq(l, &c.link)) && c.link.info().ip == c.ip;
                if !stays {
                    c.stop.cancel();
                }
                stays
            });
            for l in &may {
                if !crews.iter().any(|c| Arc::ptr_eq(&c.link, l)) {
                    if let Ok(c) = net::http(&l.info()).http1_only().build() {
                        crews.push(hire(&mut lanes, l, &c));
                    }
                }
            }
            // Nobody works on it any more. If a link is only gone for a moment, wait for it.
            let lost = || d.view.lock().links.iter().any(|id| e.link(id).is_none());
            if lanes.is_empty() && (!crews.is_empty() || !lost()) {
                break;
            }
            let now = j.total.load(Relaxed);
            if now != moved.1 {
                moved = (Instant::now(), now);
            } else if moved.0.elapsed() > Duration::from_secs(90) {
                break; // nothing arrives on any link
            }
            let done = tokio::select! { _ = tick.tick() => false, Some(_) = lanes.join_next() => j.total.load(Relaxed) >= size };
            if done || last.0.elapsed() > Duration::from_millis(240) {
                meter(&j.total, &mut last);
                d.view.lock().map = j.map.lock().clone();
            }
            if done {
                break;
            }
        }
        lanes.shutdown().await;
        meter(&j.total, &mut last);
        d.view.lock().map = j.map.lock().clone();
        if d.stop.is_cancelled() {
            bail!("stopped");
        }
        if let Some(why) = j.broken.lock().take() {
            bail!("The file could not be saved: {why}");
        }
        let all = j.total.load(Relaxed) == size;
        ensure!(all || !e.enabled().is_empty() || e.links().is_empty(), "Every link is switched off or has reached its data limit.");
        ensure!(all, "The connection kept failing. {} of {} arrived.", crate::watch::human(j.total.load(Relaxed)), crate::watch::human(size));
        j.file.sync_all()?;
    } else {
        // Ask again without a range, over the link that worked.
        drop(r);
        let ask = tokio::time::timeout(Duration::from_secs(30), c0.get(final_url.clone()).send());
        let r = tokio::select! { r = ask => r.map_err(|_| anyhow!("The server did not answer."))??, _ = d.stop.cancelled() => bail!("stopped") }.error_for_status()?;
        d.view.lock().size = r.content_length().unwrap_or(0);
        let count = Arc::new(AtomicU64::new(0));
        d.counts.lock().insert(l0.id.clone(), count.clone());
        let want = r.content_length();
        let mut s = r.bytes_stream();
        let mut at = 0u64;
        loop {
            let b = tokio::select! { b = tokio::time::timeout(Duration::from_secs(30), s.next()) => b?, _ = d.stop.cancelled() => bail!("stopped") };
            let Some(b) = b else { break };
            let b = b?;
            write_at(&file, &b, at)?;
            at += b.len() as u64;
            count.store(at, Relaxed);
            if last.0.elapsed() > Duration::from_millis(250) {
                meter(&count, &mut last);
            }
        }
        ensure!(want.is_none_or(|w| w == at), "The connection ended early.");
        meter(&count, &mut last);
        d.view.lock().size = at;
        file.sync_all()?;
    }
    std::fs::rename(&tmp, &path)?;
    std::mem::forget(cleanup);
    mark_downloaded(&path, final_url.as_str());
    d.view.lock().state = State::Done;
    let (d, path) = (d.clone(), path.clone());
    // The checksum is a bonus and may take a while for big files.
    tokio::task::spawn_blocking(move || {
        let mut h = Sha256::new();
        if File::open(path).and_then(|mut f| std::io::copy(&mut f, &mut h)).is_ok() {
            d.view.lock().sha256 = h.finalize().iter().map(|b| format!("{b:02x}")).collect();
        }
    });
    Ok(())
}

/// Removes the unfinished file unless the download succeeds.
struct Cleanup(PathBuf);
impl Drop for Cleanup {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}
fn scopeguard(p: &Path) -> Cleanup {
    Cleanup(p.to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names_stay_inside_the_folder() {
        for (a, b) in [("../../evil.exe", "evil.exe"), ("a\\b\\c.zip", "c.zip"), ("con.txt", "_con.txt"), ("x:y?.iso", "x_y_.iso"), ("..", "download"), ("", "download"), ("com1", "_com1"), ("common.zip", "common.zip")] {
            assert_eq!(safe_name(a), b, "{a}");
        }
        for odd in ["NUL .txt", "COM\u{b9}", "conin$"] {
            assert!(safe_name(odd).starts_with('_'), "{odd}");
        }
        let long = safe_name(&format!("{}.mkv", "\u{928}".repeat(300)));
        assert!(long.len() <= 204 && long.ends_with(".mkv"), "{}", long.len());
        let u = Url::parse("https://a.example/files/My%20File.zip?x=1").unwrap();
        assert_eq!(name_from(None, &u), "My File.zip");
        assert_eq!(name_from(Some("attachment; filename=\"../r.bin\""), &u), "r.bin");
        assert_eq!(name_from(Some("attachment; filename=x; filename*=UTF-8''na%C3%AFve.txt"), &u), "naïve.txt");
    }
    #[test]
    fn faster_links_get_larger_pieces_without_gaps() {
        let p = cut(1000, &[700, 100, 200]);
        let v: Vec<_> = p.iter().map(|p| *p.span.lock()).collect();
        assert_eq!(v, [(0, 700), (700, 800), (800, 1000)]);
    }
    #[test]
    fn a_free_connection_helps_the_one_that_needs_longest() {
        const MB: u64 = 1 << 20;
        let (fast, slow) = (Piece::new(0, 40 * MB, 80 * MB), Piece::new(40 * MB, 60 * MB, 10 * MB));
        let (w, a) = (Mutex::new(VecDeque::new()), Mutex::new(vec![fast.clone(), slow.clone()]));
        let got = next_piece(&w, &a, 30 * MB).unwrap();
        assert_eq!((*slow.span.lock(), *got.span.lock()), ((40 * MB, 45 * MB), (45 * MB, 60 * MB)), "a quarter for 10, three quarters for 30");
        assert_eq!(fast.span.lock().1, 40 * MB);
        for p in [&fast, &slow, &got] {
            let mut s = p.span.lock();
            s.0 = s.1 - 1000;
        }
        assert!(next_piece(&w, &a, 30 * MB).is_none(), "too small to split");
        w.lock().push_back(Piece::new(5, 9, 1));
        assert_eq!(next_piece(&w, &a, 7).unwrap().left(), 4, "dropped pieces go first, whatever their size");
    }
}
