//! Who is online on this computer, with whom, and how much data they move.
use crate::{
    apps::{self, Trust},
    config::{load_json, save_json},
    engine::{now_ms, today, Engine},
    geo,
};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque},
    net::IpAddr,
    sync::Arc,
    time::{Duration, Instant},
};

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Peer {
    pub ip: IpAddr,
    pub port: u16,
    pub host: String,
    pub country: String,
    pub org: String,
    pub count: u32,
    pub udp: bool,
    /// Bytes exchanged with this address, where that is counted (0 = not known).
    pub rx: u64,
    pub tx: u64,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct AppView {
    /// Program path, or its name when the path is hidden from us. Identifies the program.
    pub id: String,
    pub name: String,
    pub file: String,
    pub path: String,
    pub publisher: String,
    pub trust: Trust,
    pub icon: String,
    pub odd_place: bool,
    /// Bytes per second right now.
    pub rx_rate: f64,
    pub tx_rate: f64,
    /// Bytes in the chosen period.
    pub rx: u64,
    pub tx: u64,
    /// link id -> bytes received and sent, in the chosen period (where the system tells them apart).
    pub by_link: BTreeMap<String, (u64, u64)>,
    pub conns: usize,
    pub peers: Vec<Peer>,
    pub first_seen: u64,
    pub online: bool,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Door {
    pub port: u16,
    pub udp: bool,
    pub app: String,
    pub path: String,
    pub trust: Trust,
    /// "Remote Desktop", "File sharing"... for well-known ports.
    pub service: String,
    pub risky: bool,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Level {
    Info,
    Warn,
    Danger,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Alert {
    pub id: u64,
    pub at: u64,
    pub level: Level,
    /// Groups alerts of one kind: "newApp", "riskyApp", "upload", "link", "cap", "network".
    pub kind: String,
    pub title: String,
    pub text: String,
    /// Program this is about, if any.
    pub app: String,
    pub seen: bool,
}

/// (received, sent) per program
type Bytes = HashMap<String, (u64, u64)>;
/// day -> program -> link -> (received, sent)
type History = BTreeMap<String, HashMap<String, BTreeMap<String, (u64, u64)>>>;

/// What LaneFuse counted itself.
#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
struct Own {
    /// Traffic that went past LaneFuse, from the exact monitor (Windows) or the system's tools.
    direct: History,
    /// Traffic through LaneFuse, counted byte by byte.
    relayed: History,
}
fn add(h: &mut History, id: String, link: String, n: (u64, u64)) {
    let e = h.entry(today()).or_default().entry(id).or_default().entry(link).or_default();
    *e = (e.0 + n.0, e.1 + n.1);
}

#[derive(Default)]
struct Live {
    at: Option<Instant>,
    saved: Option<Instant>,
    rate: HashMap<String, (f64, f64)>,
    /// Last reading of the figures Windows keeps.
    #[cfg_attr(not(windows), allow(dead_code))]
    system: Option<(Instant, Bytes)>,
}

/// (program, address, port, udp) -> received, sent, last seen
type PeerBytes = HashMap<(String, IpAddr, u16, bool), (u64, u64, Instant)>;

pub struct Watch {
    pub engine: Arc<Engine>,
    first: Mutex<HashMap<String, u64>>,
    learning: bool,
    alerts: Mutex<VecDeque<Alert>>,
    names: Mutex<HashMap<IpAddr, String>>,
    live: Mutex<Live>,
    told: Mutex<HashSet<String>>,
    own: Mutex<Own>,
    peer_bytes: Mutex<PeerBytes>,
    /// Bytes the exact monitor reported since the last look.
    #[cfg_attr(not(windows), allow(dead_code))]
    fresh: Mutex<Bytes>,
    #[cfg_attr(not(windows), allow(dead_code))]
    exact: Mutex<Option<std::net::TcpStream>>,
    pub on_alert: Mutex<Option<Box<dyn Fn(&Alert) + Send>>>,
}

impl Watch {
    pub fn new(engine: Arc<Engine>) -> Arc<Self> {
        let first: Option<HashMap<String, u64>> = load_json("apps-seen.json");
        Arc::new(Self {
            engine,
            // The first run only learns what is normal here. Everything would be "new" otherwise.
            learning: first.is_none(),
            first: Mutex::new(first.unwrap_or_default()),
            alerts: Mutex::new(load_json("alerts.json").unwrap_or_default()),
            names: Default::default(),
            live: Default::default(),
            told: Default::default(),
            own: Mutex::new(load_json("app-usage.json").unwrap_or_default()),
            peer_bytes: Default::default(),
            fresh: Default::default(),
            exact: Default::default(),
            on_alert: Mutex::new(None),
        })
    }

    // ------------------------------------------------------------------ alerts

    pub fn alert(&self, level: Level, kind: &str, title: String, text: String, app: &str) {
        let a = Alert { id: rand::random::<u32>() as u64, at: now_ms(), level, kind: kind.into(), title, text, app: app.into(), seen: false };
        {
            let mut l = self.alerts.lock();
            l.push_front(a.clone());
            l.truncate(300);
            let _ = save_json("alerts.json", &*l);
        }
        if let Some(f) = &*self.on_alert.lock() {
            f(&a);
        }
    }
    /// The same, but only once per program run for the same `key`.
    pub fn alert_once(&self, key: &str, level: Level, kind: &str, title: String, text: String, app: &str) {
        if self.told.lock().insert(key.to_string()) {
            self.alert(level, kind, title, text, app);
        }
    }
    pub fn alerts(&self) -> Vec<Alert> {
        self.alerts.lock().iter().cloned().collect()
    }
    pub fn mark_seen(&self) {
        let mut l = self.alerts.lock();
        l.iter_mut().for_each(|a| a.seen = true);
        let _ = save_json("alerts.json", &*l);
    }
    pub fn clear_alerts(&self) {
        self.alerts.lock().clear();
        let _ = save_json("alerts.json", &Vec::<Alert>::new());
    }

    // ------------------------------------------------------------------ background work

    pub fn start(self: &Arc<Self>) {
        let w = self.clone();
        std::thread::Builder::new()
            .name("watch".into())
            .spawn(move || {
                for n in 0u64.. {
                    if n % 6 == 0 {
                        *w.names.lock() = known_names();
                    }
                    w.look(n == 0);
                    w.count(false);
                    if n % 6 == 5 {
                        w.check_uploads();
                    }
                    std::thread::sleep(Duration::from_secs(5));
                }
            })
            .expect("a thread");
    }

    /// Turns what happens to the links into alerts. Needs the async runtime.
    pub fn follow(self: &Arc<Self>) {
        let w = self.clone();
        tokio::spawn(async move {
            // The first look waits until the links have settled.
            tokio::time::sleep(Duration::from_secs(45)).await;
            loop {
                if w.engine.config().alerts.network {
                    for c in crate::safety::run(&w).await {
                        // Programs have alerts of their own.
                        if c.verdict >= crate::safety::Verdict::Warn && c.id != "strangers" {
                            let level = if c.verdict == crate::safety::Verdict::Danger { Level::Danger } else { Level::Warn };
                            w.alert_once(&format!("{}{}", c.id, c.title), level, "network", c.title.clone(), c.text, "");
                        }
                    }
                }
                tokio::time::sleep(Duration::from_secs(1800)).await;
            }
        });
        let w = self.clone();
        let mut rx = self.engine.events.subscribe();
        tokio::spawn(async move {
            use crate::engine::Event::*;
            loop {
                let e = match rx.recv().await {
                    Ok(e) => e,
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(_) => return,
                };
                let on = w.engine.config().alerts.network;
                let fused = w.engine.snapshot().fused;
                let rest = if fused { "LaneFuse moved your connections to the other links." } else { "" };
                match e {
                    LinkDown { name, .. } if on => w.alert(Level::Warn, "link", format!("{name} stopped working"), rest.into(), ""),
                    LinkUp { name, .. } if on => w.alert(Level::Info, "link", format!("{name} is working"), String::new(), ""),
                    CapReached { name, .. } => w.alert(Level::Warn, "cap", format!("{name} reached its data limit"), "LaneFuse stopped using it. Raise the limit or wait for the next period.".into(), ""),
                    CapNear { name, .. } => w.alert(Level::Info, "cap", format!("{name} used 80% of its data limit"), String::new(), ""),
                    _ => {}
                }
            }
        });
    }

    /// Notices programs that go online for the first time.
    fn look(&self, first_look: bool) {
        let prefs = self.engine.config().alerts;
        let online: HashSet<u32> = apps::sockets().into_iter().filter(|s| s.established && s.remote.is_some_and(|r| apps::is_public(r.ip()))).map(|s| s.pid).collect();
        let mut fresh = vec![];
        for pid in online {
            let a = apps::app(pid);
            // LaneFuse's own connections carry other programs' traffic.
            if a.path.is_empty() || pid == std::process::id() {
                continue;
            }
            let id = id_of(&a);
            let about = who(&id);
            if let std::collections::hash_map::Entry::Vacant(e) = self.first.lock().entry(seen_key(&id, &about)) {
                e.insert(now_ms());
                fresh.push((id, about));
            }
        }
        if fresh.is_empty() {
            return;
        }
        let _ = save_json("apps-seen.json", &*self.first.lock());
        for (id, about) in fresh {
            let risky = about.trust == Trust::Unsigned && about.odd_place;
            if risky && prefs.risky_app {
                self.alert(
                    Level::Warn,
                    "riskyApp",
                    format!("{} is online and looks unusual", about.name),
                    "It is not signed by a publisher and runs from a temporary or downloads folder. That is normal for some small tools, but also typical for malware. If you don't know it, block it and scan the file.".into(),
                    &id,
                );
            } else if prefs.new_app && !(self.learning && first_look) {
                let who = match (&about.trust, about.publisher.as_str()) {
                    (Trust::Signed, p) if !p.is_empty() => format!("Signed by {p}."),
                    (Trust::Unsigned, _) => "Not signed by a publisher.".into(),
                    _ => String::new(),
                };
                self.alert(Level::Info, "newApp", format!("{} went online for the first time", about.name), who, &id);
            }
        }
    }

    fn check_uploads(&self) {
        let c = self.engine.config().alerts;
        if !c.upload || c.upload_mb == 0 {
            return;
        }
        for (id, (rx, tx)) in self.totals(0) {
            // Backups and video calls send a lot and also receive; what stands out is mostly sending.
            if tx > c.upload_mb * 1_000_000 && tx > rx * 2 {
                let name = who(&id).name;
                self.alert_once(
                    &format!("up{}{id}", today()),
                    Level::Warn,
                    "upload",
                    format!("{name} uploaded {} today", human(tx)),
                    "It sent far more than it received. Expected for backups, cloud sync and streaming. If this program should not be sending your files anywhere, look at who it talks to.".into(),
                    &id,
                );
            }
        }
    }

    // ------------------------------------------------------------------ data use

    /// Bytes per program since midnight `days` days ago (0 = today).
    fn totals(&self, days: u32) -> Bytes {
        self.usage(days).into_iter().map(|(k, v)| (k, v.values().fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1)))).collect()
    }

    /// Program -> link id -> bytes. The link is empty where the system does not say.
    fn usage(&self, days: u32) -> HashMap<String, BTreeMap<String, (u64, u64)>> {
        let start = chrono::Local::now().date_naive() - chrono::Days::new(days as u64);
        let mut out: HashMap<String, BTreeMap<String, (u64, u64)>> = HashMap::new();
        #[cfg(windows)]
        {
            let midnight = start.and_hms_opt(0, 0, 0).and_then(|t| t.and_local_timezone(chrono::Local).earliest());
            let age = midnight.map(|s| (chrono::Local::now() - s).num_seconds().max(60)).unwrap_or(86_400);
            for (id, links) in win::usage(age as u64) {
                out.entry(id).or_default().extend(links);
            }
        }
        let from = start.format("%Y-%m-%d").to_string();
        let own = self.own.lock();
        let sum = |h: &History| {
            let mut m: HashMap<String, BTreeMap<String, (u64, u64)>> = HashMap::new();
            for (id, links) in h.range(from.clone()..).flat_map(|d| d.1) {
                for (l, n) in links {
                    let e = m.entry(id.clone()).or_default().entry(l.clone()).or_default();
                    *e = (e.0 + n.0, e.1 + n.1);
                }
            }
            m
        };
        // Both the system and the exact monitor can only miss bytes, never invent them, so the larger
        // figure is the better one. What went through LaneFuse is on top: the system books that on LaneFuse.
        // Per program, not per link: the two don't always put the same bytes on the same link.
        for (id, links) in sum(&own.direct) {
            let all = |m: &BTreeMap<String, (u64, u64)>| m.values().map(|n| n.0 + n.1).sum::<u64>();
            let e = out.entry(id).or_default();
            if all(&links) > all(e) {
                *e = links;
            }
        }
        out.remove(&me());
        for (id, links) in sum(&own.relayed) {
            for (l, n) in links {
                let e = out.entry(id.clone()).or_default().entry(l).or_default();
                *e = (e.0 + n.0, e.1 + n.1);
            }
        }
        out
    }

    /// Books everything that moved since the last call and works out the speeds. Called every few
    /// seconds; `looking` also asks the system for its figures, which takes longer.
    fn count(&self, looking: bool) -> HashMap<String, (f64, f64)> {
        let mut l = self.live.lock();
        let s = l.at.map_or(f64::MAX, |a| a.elapsed().as_secs_f64());
        if s < 0.8 {
            return l.rate.clone();
        }
        l.at = Some(Instant::now());
        let mut moved = Bytes::new();
        let mut plus = |id: &str, n: (u64, u64)| {
            let e = moved.entry(id.to_string()).or_default();
            *e = (e.0 + n.0, e.1 + n.1);
        };
        for ((app, link), n) in self.engine.take_relayed() {
            let id = id_of(&app);
            plus(&id, n);
            add(&mut self.own.lock().relayed, id, link, n);
        }
        #[cfg(windows)]
        for (id, n) in std::mem::take(&mut *self.fresh.lock()) {
            plus(&id, n);
        }
        #[cfg(not(windows))]
        for (id, n) in unix::moved() {
            if id != me() {
                plus(&id, n);
                add(&mut self.own.lock().direct, id, String::new(), n);
            }
        }
        let mut rate: HashMap<String, (f64, f64)> = moved.into_iter().map(|(k, n)| (k, (n.0 as f64 / s, n.1 as f64 / s))).collect();
        #[cfg(windows)]
        if looking && !self.exact_on() {
            let now: Bytes = win::usage(3600).into_iter().map(|(k, v)| (k, v.values().fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1)))).collect();
            if let Some((at, was)) = &l.system {
                let s = at.elapsed().as_secs_f64();
                // After a pause, old traffic would be smeared over the wrong seconds.
                for (k, v) in now.iter().filter(|(k, _)| s < 15.0 && **k != me()) {
                    let w = was.get(k).copied().unwrap_or_default();
                    let e = rate.entry(k.clone()).or_default();
                    *e = (e.0 + v.0.saturating_sub(w.0) as f64 / s, e.1 + v.1.saturating_sub(w.1) as f64 / s);
                }
            }
            l.system = Some((Instant::now(), now));
        }
        rate.retain(|_, r| r.0 + r.1 >= 1.0);
        // The count in the background doesn't ask the system, so its speeds would be too low to show.
        if looking || cfg!(not(windows)) || self.exact_on() {
            l.rate = rate;
        }
        if l.saved.is_none_or(|t| t.elapsed() > Duration::from_secs(60)) {
            l.saved = Some(Instant::now());
            self.save();
        }
        l.rate.clone()
    }
    /// Writes the counts to disk. Also called when LaneFuse closes.
    pub fn save(&self) {
        let mut own = self.own.lock();
        let Own { direct, relayed } = &mut *own;
        for h in [direct, relayed] {
            while h.len() > 60 {
                h.pop_first();
            }
        }
        let _ = save_json("app-usage.json", &*own);
    }

    // ------------------------------------------------------------------ exact monitor

    /// Every byte is being counted (always true for traffic through LaneFuse, this is about the rest).
    pub fn exact_on(&self) -> bool {
        self.exact.lock().is_some()
    }
    /// Starts the exact monitor. Windows shows its permission prompt.
    #[cfg(windows)]
    pub fn exact_start(self: &Arc<Self>) -> anyhow::Result<()> {
        if self.exact_on() {
            return Ok(());
        }
        let w = Arc::downgrade(self);
        let s = crate::exact::launch(move |flows| {
            let Some(w) = w.upgrade() else { return };
            match flows {
                Some(f) => w.take_flows(f),
                None => drop(w.exact.lock().take()),
            }
        })?;
        *self.exact.lock() = Some(s);
        Ok(())
    }
    #[cfg(not(windows))]
    pub fn exact_start(self: &Arc<Self>) -> anyhow::Result<()> {
        anyhow::bail!("Only needed on Windows.")
    }
    pub fn exact_stop(&self) {
        if let Some(s) = self.exact.lock().take() {
            let _ = s.shutdown(std::net::Shutdown::Both);
        }
    }
    #[cfg_attr(not(windows), allow(dead_code))]
    fn take_flows(&self, flows: Vec<crate::exact::Flow>) {
        let links: HashMap<IpAddr, String> = self.engine.links().iter().map(|l| l.info()).flat_map(|i| [Some((IpAddr::from(i.ip), i.id.clone())), i.ip6.map(|x| (x.into(), i.id))]).flatten().collect();
        for f in flows {
            let id = id_of(&apps::App { name: f.name, path: f.path, ..Default::default() });
            if id == me() {
                continue;
            }
            add(&mut self.own.lock().direct, id.clone(), links.get(&f.local).cloned().unwrap_or_default(), (f.rx, f.tx));
            {
                let mut n = self.fresh.lock();
                let e = n.entry(id.clone()).or_default();
                *e = (e.0 + f.rx, e.1 + f.tx);
            }
            let mut p = self.peer_bytes.lock();
            let e = p.entry((id, f.remote, f.port, f.udp)).or_insert((0, 0, Instant::now()));
            *e = (e.0 + f.rx, e.1 + f.tx, Instant::now());
            if p.len() > 20_000 {
                p.retain(|_, v| v.2.elapsed() < Duration::from_secs(600));
            }
        }
    }

    // ------------------------------------------------------------------ what the window shows

    /// Every program that is online now or moved data since midnight `days` days ago.
    pub fn apps(&self, days: u32) -> Vec<AppView> {
        let rates = self.count(true);
        let mut all: HashMap<String, AppView> = HashMap::new();
        let first = self.first.lock().clone();
        let entry = |all: &mut HashMap<String, AppView>, id: &str| {
            if !all.contains_key(id) {
                let w = who(id);
                all.insert(
                    id.to_string(),
                    AppView {
                        id: id.into(),
                        file: if id.contains(['/', '\\']) || w.path.is_empty() { w.path.rsplit(['/', '\\']).next().unwrap_or("").into() } else { id.to_string() },
                        first_seen: first.get(&seen_key(id, &w)).copied().unwrap_or(0),
                        publisher: w.publisher,
                        trust: w.trust,
                        icon: w.icon,
                        odd_place: w.odd_place,
                        name: w.name,
                        path: w.path,
                        rx_rate: 0.0,
                        tx_rate: 0.0,
                        rx: 0,
                        tx: 0,
                        by_link: BTreeMap::new(),
                        conns: 0,
                        peers: vec![],
                        online: false,
                    },
                );
            }
        };
        for (id, links) in self.usage(days) {
            entry(&mut all, &id);
            let v = all.get_mut(&id).expect("just added");
            for (link, (rx, tx)) in links {
                v.rx += rx;
                v.tx += tx;
                let e = v.by_link.entry(link).or_default();
                *e = (e.0 + rx, e.1 + tx);
            }
        }
        for (id, (rx, tx)) in rates {
            if let Some(v) = all.get_mut(&id) {
                (v.rx_rate, v.tx_rate) = (rx, tx);
            }
        }
        let names = self.names.lock().clone();
        let own_pid = std::process::id();
        #[derive(Default)]
        struct P {
            host: String,
            count: u32,
            rx: u64,
            tx: u64,
        }
        let mut peers: HashMap<(String, IpAddr, u16, bool), P> = HashMap::new();
        for s in apps::sockets() {
            let Some(r) = s.remote.filter(|r| s.established && apps::is_public(r.ip())) else { continue };
            if s.pid == own_pid {
                continue;
            }
            let a = apps::app(s.pid);
            let id = id_of(&a);
            entry(&mut all, &id);
            peers.entry((id, r.ip(), r.port(), s.udp)).or_default().count += 1;
        }
        // The exact monitor also sees calls and video over UDP, which have no lasting connection.
        for ((id, ip, port, udp), (rx, tx, at)) in self.peer_bytes.lock().iter() {
            let key = (id.clone(), *ip, *port, *udp);
            if peers.contains_key(&key) || at.elapsed() < Duration::from_secs(60) {
                entry(&mut all, id);
                let p = peers.entry(key).or_default();
                (p.count, p.rx, p.tx) = (p.count.max(1), *rx, *tx);
            }
        }
        for (k, p) in peers.iter_mut() {
            p.host = names.get(&k.1).cloned().unwrap_or_default();
        }
        // Programs that go through LaneFuse only have a local connection; their real peers are known here.
        for c in self.engine.connections().into_iter().filter(|c| c.state == "open") {
            let Some(ip) = c.ip.filter(|i| apps::is_public(*i)) else { continue };
            let id = id_of(&apps::App { name: c.app, path: c.path, ..Default::default() });
            entry(&mut all, &id);
            let p = peers.entry((id, ip, c.port, c.udp)).or_default();
            (p.host, p.count, p.rx, p.tx) = (c.host, p.count + 1, p.rx + c.rx, p.tx + c.tx);
        }
        for ((id, ip, port, udp), p) in peers {
            let v = all.get_mut(&id).expect("just added");
            v.online = true;
            v.conns += p.count as usize;
            v.peers.push(Peer { ip, port, host: p.host, country: geo::country(ip), org: geo::org(ip), count: p.count, udp, rx: p.rx, tx: p.tx });
        }
        let mut out: Vec<AppView> = all.into_values().collect();
        for a in &mut out {
            a.peers.sort_by(|x, y| (y.rx + y.tx, y.count).cmp(&(x.rx + x.tx, x.count)).then(x.ip.cmp(&y.ip)));
        }
        out.sort_by_key(|a| std::cmp::Reverse((a.rx + a.tx, a.conns)));
        out
    }

    /// Ports that other devices on the network could reach.
    pub fn doors(&self) -> Vec<Door> {
        let me = std::process::id();
        let mut seen = BTreeSet::new();
        let mut out = vec![];
        for s in apps::sockets() {
            // High UDP ports are the sending side of calls and lookups, not services.
            if !s.listening || s.local.ip().is_loopback() || s.pid == me || (s.udp && s.local.port() >= 1024) {
                continue;
            }
            let a = apps::app(s.pid);
            if !seen.insert((s.local.port(), s.udp, a.name.clone())) {
                continue;
            }
            let w = who(&id_of(&a));
            let (mut service, risky) = service(s.local.port(), s.udp);
            if service.is_empty() && s.local.port() >= 49_152 && w.publisher == SYSTEM {
                service = "Windows RPC";
            }
            out.push(Door { port: s.local.port(), udp: s.udp, trust: w.trust, app: w.name, path: a.path, service: service.into(), risky });
        }
        out.sort_by_key(|d| (!d.risky, d.service.is_empty(), d.port));
        out
    }
}

/// The id of LaneFuse itself. Its traffic belongs to the programs that use it.
fn me() -> String {
    static ME: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| id_of(&apps::app(std::process::id())));
    ME.clone()
}

/// What tells one program from another: the package of a Store app, or the path of its file.
pub(crate) fn id_of(a: &apps::App) -> String {
    #[cfg(windows)]
    if let Some(p) = win::package(&a.path) {
        return p;
    }
    if a.path.is_empty() { a.name.clone() } else { a.path.clone() }
}

/// Remembers a signed program by its maker, so that an update in a new folder isn't "new" again.
fn seen_key(id: &str, w: &Who) -> String {
    match id.rsplit(['/', '\\']).next() {
        Some(file) if w.trust == Trust::Signed && !w.publisher.is_empty() => format!("{}|{}", w.publisher, file.to_lowercase()),
        _ => id.into(),
    }
}

const SYSTEM: &str = "Microsoft Windows";

/// What to show for an id.
#[derive(Clone)]
struct Who {
    name: String,
    path: String,
    publisher: String,
    icon: String,
    trust: Trust,
    odd_place: bool,
}
fn who(id: &str) -> Who {
    let plain = |name: &str, publisher: &str, trust| Who { name: name.into(), path: String::new(), publisher: publisher.into(), icon: String::new(), trust, odd_place: false };
    if id.contains(['/', '\\']) {
        let a = apps::about(id);
        return Who { name: a.name.clone(), path: id.into(), publisher: a.publisher.clone(), icon: a.icon.clone(), trust: a.trust, odd_place: a.odd_place };
    }
    #[cfg(windows)]
    {
        if id == "Windows" {
            return plain("Windows", SYSTEM, Trust::Signed);
        }
        // Protected parts of Windows, whose files an ordinary program can't look up.
        if ["svchost", "lsass", "wininit", "services", "spoolsv"].contains(&id) {
            return plain(&format!("Windows ({id})"), SYSTEM, Trust::Unknown);
        }
        if let Some(x) = win::store_app(id) {
            return x;
        }
    }
    plain(if id.is_empty() { "Not named by the system" } else { id }, "", Trust::Unknown)
}

pub fn human(n: u64) -> String {
    match n as f64 {
        n if n >= 1e9 => format!("{:.1} GB", n / 1e9),
        n if n >= 1e6 => format!("{:.0} MB", n / 1e6),
        n => format!("{:.0} KB", n / 1e3),
    }
}

fn service(port: u16, udp: bool) -> (&'static str, bool) {
    match (port, udp) {
        (21, false) => ("File transfer (FTP)", true),
        (22, false) => ("Remote shell (SSH)", true),
        (23, false) => ("Telnet", true),
        (53, _) => ("DNS", false),
        (67 | 68, true) => ("Network setup (DHCP)", false),
        (80 | 8080, false) => ("Web server", false),
        (123, true) => ("Clock sync", false),
        (135, false) => ("Windows RPC", false),
        (137 | 138, true) | (139, false) => ("Old file sharing (NetBIOS)", false),
        (443, false) => ("Web server", false),
        (445, false) => ("File sharing (SMB)", true),
        (500 | 4500, true) => ("VPN keys", false),
        (1433, false) => ("SQL Server", true),
        (3306, false) => ("MySQL", true),
        (3389, _) => ("Remote Desktop", true),
        (5040, false) => ("Windows devices", false),
        (5432, false) => ("PostgreSQL", true),
        (5900..=5903, false) => ("Screen sharing (VNC)", true),
        (5938, _) => ("TeamViewer", true),
        (6379, false) => ("Redis", true),
        (7070, _) => ("AnyDesk", true),
        (7680, false) => ("Windows update sharing", false),
        (27036, _) => ("Steam game streaming", false),
        (47984 | 47989 | 47990 | 48010, false) => ("Game streaming", false),
        (27017, false) => ("MongoDB", true),
        _ => ("", false),
    }
}

/// Names of addresses that programs looked up recently, from the system's own DNS cache.
fn known_names() -> HashMap<IpAddr, String> {
    #[cfg(windows)]
    return win::dns_cache();
    #[cfg(not(windows))]
    HashMap::new()
}

#[cfg(windows)]
mod win {
    use std::{
        collections::HashMap,
        net::IpAddr,
        sync::{LazyLock, OnceLock},
    };
    use parking_lot::Mutex;
    use windows::{
        core::{s, w, HSTRING, PCWSTR},
        Foundation::{DateTime, TimeSpan},
        Networking::Connectivity::*,
        Win32::{
            NetworkManagement::Dns::*,
            Storage::FileSystem::{GetLogicalDrives, QueryDosDeviceW},
            System::{LibraryLoader::*, SystemInformation::GetSystemTimeAsFileTime},
        },
    };

    fn now() -> i64 {
        let f = unsafe { GetSystemTimeAsFileTime() };
        (f.dwHighDateTime as i64) << 32 | f.dwLowDateTime as i64
    }

    /// Windows counts data per program and network all the time (Settings shows it as "Data usage").
    /// This asks for the last `seconds`. Program -> adapter -> (received, sent).
    pub fn usage(seconds: u64) -> HashMap<String, HashMap<String, (u64, u64)>> {
        read(seconds).unwrap_or_default()
    }
    fn read(seconds: u64) -> windows::core::Result<HashMap<String, HashMap<String, (u64, u64)>>> {
        let mut out: HashMap<String, HashMap<String, (u64, u64)>> = HashMap::new();
        let mut old = std::collections::HashSet::new();
        let end = now();
        let span = (DateTime { UniversalTime: end - seconds as i64 * 10_000_000 }, DateTime { UniversalTime: end + TimeSpan::from(std::time::Duration::from_secs(60)).Duration });
        let states = NetworkUsageStates { Roaming: TriStates::DoNotCare, Shared: TriStates::DoNotCare };
        for p in NetworkInformation::GetConnectionProfiles()? {
            // Networks from the past have their own profile. Only the ones in use matter for short looks back.
            let connected = p.GetNetworkConnectivityLevel().is_ok_and(|l| l != NetworkConnectivityLevel::None);
            if !connected && seconds < 86_400 {
                continue;
            }
            let link = p.NetworkAdapter().and_then(|a| a.NetworkAdapterId()).map(|g| format!("{{{g:?}}}")).unwrap_or_default();
            let Ok(list) = p.GetAttributedNetworkUsageAsync(span.0, span.1, states).and_then(|o| o.join()) else { continue };
            for u in list {
                let id = clean(&u.AttributionId()?.to_string());
                let n = (u.BytesReceived()?, u.BytesSent()?);
                // Windows repeats traffic it can't place under every network that is not in use.
                if !connected && !old.insert((id.clone(), n)) {
                    continue;
                }
                let e = out.entry(id).or_default().entry(link.clone()).or_default();
                *e = (e.0 + n.0, e.1 + n.1);
            }
        }
        Ok(out)
    }

    /// "\device\harddiskvolume3\program files\x.exe" -> "C:\Program Files\X.exe", spelled as on disk.
    fn clean(id: &str) -> String {
        static SEEN: LazyLock<Mutex<HashMap<String, String>>> = LazyLock::new(Default::default);
        if !id.starts_with('\\') {
            return if id.eq_ignore_ascii_case("system") { "Windows".into() } else { id.into() };
        }
        if let Some(s) = SEEN.lock().get(id) {
            return s.clone();
        }
        let low = id.to_lowercase();
        let full = drives().iter().find_map(|(dev, letter)| low.strip_prefix(dev.as_str()).filter(|r| r.starts_with('\\')).map(|r| format!("{letter}{r}")));
        let real = full.map(|f| {
            let p = std::fs::canonicalize(&f).map(|c| c.to_string_lossy().trim_start_matches("\\\\?\\").to_string());
            p.unwrap_or(f)
        });
        let r = real.unwrap_or_else(|| id.to_string());
        let r = package(&r).unwrap_or(r);
        SEEN.lock().insert(id.into(), r.clone());
        r
    }

    fn drives() -> &'static Vec<(String, String)> {
        static D: OnceLock<Vec<(String, String)>> = OnceLock::new();
        D.get_or_init(|| unsafe {
            let have = GetLogicalDrives();
            (0..26u8)
                .filter(|i| have >> i & 1 == 1)
                .filter_map(|i| {
                    let letter = format!("{}:", (b'A' + i) as char);
                    let mut buf = [0u16; 512];
                    let n = QueryDosDeviceW(&HSTRING::from(&letter), Some(&mut buf));
                    (n > 0).then(|| (String::from_utf16_lossy(&buf).split('\0').next().unwrap_or("").to_lowercase(), letter))
                })
                .collect()
        })
    }

    /// Store apps are counted by package. "...\WindowsApps\Maker.App_1.2_x64__abc123\App.exe" -> "Maker.App_abc123".
    pub fn package(path: &str) -> Option<String> {
        let low = path.to_lowercase();
        let at = low.find("\\windowsapps\\")? + 13;
        let folder = path[at..].split('\\').next()?;
        let (name, rest) = folder.split_once('_')?;
        Some(format!("{name}_{}", rest.rsplit("__").next()?))
    }

    /// Asks Windows about an app that came as a package, for its real name, maker and logo.
    pub fn store_app(id: &str) -> Option<super::Who> {
        static SEEN: LazyLock<Mutex<HashMap<String, super::Who>>> = LazyLock::new(Default::default);
        let (name, _) = id.split_once('_')?;
        if let Some(x) = SEEN.lock().get(id) {
            return Some(x.clone());
        }
        let x = installed(id).unwrap_or_else(|_| super::Who {
            name: name.split_once('.').map_or(name, |n| n.1).replace('.', " "),
            path: String::new(),
            publisher: "Removed app".into(),
            icon: String::new(),
            trust: super::Trust::Unknown,
            odd_place: false,
        });
        SEEN.lock().insert(id.into(), x.clone());
        Some(x)
    }
    fn installed(id: &str) -> windows::core::Result<super::Who> {
        use windows::{ApplicationModel::PackageSignatureKind, Foundation::Size, Management::Deployment::PackageManager, Storage::Streams::DataReader};
        let p = PackageManager::new()?.FindPackagesByUserSecurityIdPackageFamilyName(&HSTRING::new(), &HSTRING::from(id))?.into_iter().next().ok_or_else(windows::core::Error::empty)?;
        let logo = || -> windows::core::Result<String> {
            let s = p.GetLogoAsRandomAccessStreamReference(Size { Width: 44.0, Height: 44.0 })?.OpenReadAsync()?.join()?;
            let n = s.Size()?.min(400_000) as u32;
            let r = DataReader::CreateDataReader(&s)?;
            let n = r.LoadAsync(n)?.join()?;
            let mut b = vec![0; n as usize];
            r.ReadBytes(&mut b)?;
            Ok(format!("data:image/png;base64,{}", crate::apps::win::base64(&b)))
        };
        let kind = p.SignatureKind()?;
        Ok(super::Who {
            name: p.DisplayName()?.to_string(),
            path: p.InstalledPath().map(|s| s.to_string()).unwrap_or_default(),
            publisher: p.PublisherDisplayName().map(|s| s.to_string()).unwrap_or_default(),
            icon: logo().unwrap_or_default(),
            trust: if kind == PackageSignatureKind::None { super::Trust::Unsigned } else { super::Trust::Signed },
            odd_place: false,
        })
    }

    #[repr(C)]
    struct Entry {
        next: *mut Entry,
        name: PCWSTR,
        kind: u16,
        len: u16,
        flags: u32,
    }

    /// Reads the DNS cache of Windows. The names come from an undocumented but long-stable call; the
    /// addresses come from ordinary lookups that are not allowed to leave the computer.
    pub fn dns_cache() -> HashMap<IpAddr, String> {
        let mut out = HashMap::new();
        unsafe {
            let Ok(lib) = LoadLibraryW(w!("dnsapi.dll")) else { return out };
            let Some(f) = GetProcAddress(lib, s!("DnsGetCacheDataTable")) else { return out };
            let table: unsafe extern "system" fn(*mut *mut Entry) -> i32 = std::mem::transmute(f);
            let mut head: *mut Entry = std::ptr::null_mut();
            if table(&mut head) == 0 {
                return out;
            }
            let mut e = head;
            while !e.is_null() {
                let next = (*e).next;
                let (name, kind) = ((*e).name, (*e).kind);
                if !name.is_null() && (kind == 1 || kind == 28) {
                    let mut list: *mut DNS_RECORDA = std::ptr::null_mut();
                    let q = DnsQuery_W(name, DNS_TYPE(kind), DNS_QUERY_NO_WIRE_QUERY | DNS_QUERY_NO_HOSTS_FILE, None, &mut list, None);
                    if q.is_ok() {
                        let text = name.to_string().unwrap_or_default();
                        let mut r = list;
                        while !r.is_null() {
                            let ip = match (*r).wType {
                                1 => Some(IpAddr::from((*r).Data.A.IpAddress.to_ne_bytes())),
                                28 => Some(IpAddr::from((*r).Data.AAAA.Ip6Address.IP6Byte)),
                                _ => None,
                            };
                            if let Some(ip) = ip {
                                out.insert(ip, text.clone());
                            }
                            r = (*r).pNext;
                        }
                    }
                    if !list.is_null() {
                        DnsFree(Some(list as *const _), DnsFreeRecordList);
                    }
                }
                if !name.is_null() {
                    DnsFree(Some(name.0 as *const _), DnsFreeFlat);
                }
                DnsFree(Some(e as *const _), DnsFreeFlat);
                e = next;
            }
        }
        out
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        #[test]
        fn store_packages() {
            assert_eq!(package("C:\\Program Files\\WindowsApps\\5319275A.WhatsAppDesktop_2.25_x64__cv1g1gvanyjgm\\WhatsApp.exe").as_deref(), Some("5319275A.WhatsAppDesktop_cv1g1gvanyjgm"));
            assert_eq!(package("C:\\Program Files\\x\\y.exe"), None);
        }
        #[test]
        fn device_paths_become_drive_letters() {
            let (dev, letter) = drives().iter().find(|d| d.1 == "C:").unwrap();
            assert_eq!(clean(&format!("{dev}\\windows\\explorer.exe")), format!("{letter}\\Windows\\explorer.exe"));
            assert_eq!(clean("System"), "Windows");
        }
    }
}

#[cfg(not(windows))]
mod unix {
    use super::Bytes;
    use parking_lot::Mutex;
    use std::{collections::HashMap, process::Command};

    /// key -> (pid, received, sent) at the last look
    static LAST: Mutex<Option<HashMap<String, (u32, u64, u64)>>> = Mutex::new(None);

    /// Bytes per program since the last call.
    pub fn moved() -> Bytes {
        #[cfg(target_os = "macos")]
        let now = run("nettop", &["-P", "-L", "1", "-x", "-t", "external", "-J", "bytes_in,bytes_out"]).map(|t| parse_nettop(&t));
        #[cfg(not(target_os = "macos"))]
        let now = run("ss", &["-tnpiOH", "state", "established"]).map(|t| parse_ss(&t));
        let Some(now) = now else { return Bytes::new() };
        let was = LAST.lock().replace(now.clone());
        let Some(was) = was else { return Bytes::new() };
        let mut out = Bytes::new();
        for (k, (pid, rx, tx)) in now {
            let w = was.get(&k).copied().unwrap_or_default();
            let d = (rx.saturating_sub(w.1), tx.saturating_sub(w.2));
            if d.0 + d.1 > 0 {
                let e = out.entry(super::id_of(&crate::apps::app(pid))).or_default();
                *e = (e.0 + d.0, e.1 + d.1);
            }
        }
        out
    }
    fn run(cmd: &str, args: &[&str]) -> Option<String> {
        crate::net::host(cmd).args(args).output().ok().filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
    }

    /// ",bytes_in,bytes_out," then "Safari.412,1000,200,"
    #[allow(dead_code)]
    pub fn parse_nettop(t: &str) -> HashMap<String, (u32, u64, u64)> {
        t.lines()
            .filter_map(|l| {
                let mut f = l.split(',');
                let name = f.next()?;
                Some((name.to_string(), (name.rsplit('.').next()?.parse().ok()?, f.next()?.parse().ok()?, f.next()?.parse().ok()?)))
            })
            .collect()
    }
    /// Lines like `0 0 10.0.0.2:5000 1.1.1.1:443 users:(("curl",pid=12,fd=5)) ... bytes_acked:1 bytes_received:2`
    #[allow(dead_code)]
    pub fn parse_ss(t: &str) -> HashMap<String, (u32, u64, u64)> {
        t.lines()
            .filter_map(|l| {
                let num = |k: &str| l.split(k).nth(1).and_then(|r| r.split(|c: char| !c.is_ascii_digit()).next()).and_then(|n| n.parse::<u64>().ok());
                let mut f = l.split_whitespace().skip(2);
                let (local, peer) = (f.next()?, f.next()?);
                let ip = peer.rsplit_once(':')?.0.trim_matches(['[', ']']).split('%').next()?.parse().ok()?;
                if crate::net::is_local(ip) {
                    return None;
                }
                Some((format!("{local}>{peer}"), (num("pid=")? as u32, num("bytes_received:").unwrap_or(0), num("bytes_acked:").unwrap_or(0))))
            })
            .collect()
    }
    #[cfg(test)]
    mod tests {
        #[test]
        fn reads_the_system_tools() {
            let m = super::parse_nettop(",bytes_in,bytes_out,\nSafari.412,1000,200,\ncom.apple.x.7,5,6,\n");
            assert_eq!((m.len(), m["Safari.412"], m["com.apple.x.7"]), (2, (412, 1000, 200), (7, 5, 6)));
            let l = r#"0 0 10.0.0.2:5000 1.1.1.1:443 users:(("curl",pid=12,fd=5)) cubic bytes_sent:90 bytes_acked:88 bytes_received:4000 segs_out:1"#;
            assert_eq!(super::parse_ss(l)["10.0.0.2:5000>1.1.1.1:443"], (12, 4000, 88));
            assert!(super::parse_ss(&l.replace("1.1.1.1", "127.0.0.1")).is_empty(), "traffic inside the computer");
        }
    }
}
