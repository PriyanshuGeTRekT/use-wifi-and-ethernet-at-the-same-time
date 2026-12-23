//! Keeps track of the links and sends every new connection out on the right one.
use crate::{
    apps::{self, App},
    balance::{self, Candidate},
    config::{load_json, save_json, Action, Config, DnsMode, LinkPrefs, Role, Rule, Target},
    dns::Resolver,
    geo,
    links::{self, LinkInfo},
    net,
};
use parking_lot::{Mutex, RwLock};
use serde::Serialize;
use std::{
    collections::{HashMap, HashSet, VecDeque},
    io,
    net::{IpAddr, SocketAddr},
    sync::{
        atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicU8, AtomicUsize, Ordering::Relaxed},
        Arc,
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tokio::{net::TcpStream, sync::broadcast};
use tokio_util::sync::CancellationToken;

pub fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64
}
pub fn today() -> String {
    chrono::Local::now().format("%Y-%m-%d").to_string()
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Public {
    pub ip: IpAddr,
    pub country: String,
    pub isp: String,
}

pub struct LinkState {
    pub info: RwLock<LinkInfo>,
    pub up: AtomicBool,
    misses: AtomicU32,
    /// Handshake times of the last minute or so, newest last. `None` is a failed probe.
    pings: Mutex<VecDeque<Option<f32>>>,
    /// Bytes LaneFuse itself moved over this link.
    pub rx: AtomicU64,
    pub tx: AtomicU64,
    /// Bytes per second on the whole adapter, any app.
    rate: Mutex<(f64, f64)>,
    counters: Mutex<Option<(u64, u64, Instant)>>,
    /// Seconds with several downloads running, and the speed the link settled at.
    loaded: Mutex<(u32, f64)>,
    /// Fastest seen or measured download, bytes per second.
    best_rx: Mutex<f64>,
    /// Cancelled when the link dies, so its connections end at once and apps reconnect elsewhere.
    alive: Mutex<CancellationToken>,
    public: Mutex<Option<Public>>,
}

impl LinkState {
    fn new(info: LinkInfo) -> Self {
        let l = Self {
            info: RwLock::new(info),
            up: AtomicBool::new(true),
            misses: AtomicU32::new(0),
            pings: Mutex::new(VecDeque::new()),
            rx: AtomicU64::new(0),
            tx: AtomicU64::new(0),
            rate: Mutex::new((0.0, 0.0)),
            counters: Mutex::new(None),
            loaded: Default::default(),
            best_rx: Mutex::new(0.0),
            alive: Mutex::new(CancellationToken::new()),
            public: Mutex::new(None),
        };
        l.recall_speed();
        l
    }
    pub fn id(&self) -> String {
        self.info.read().id.clone()
    }
    pub fn info(&self) -> LinkInfo {
        self.info.read().clone()
    }
    /// Returns when the link goes down.
    pub(crate) async fn gone(&self) {
        let t = self.alive.lock().clone();
        t.cancelled().await
    }
    pub fn set_measured(&self, bytes_per_sec: f64) {
        *self.best_rx.lock() = bytes_per_sec;
        self.remember_speed();
    }
    /// Which network this is, without storing anything that identifies it.
    fn network(&self) -> String {
        use sha2::{Digest, Sha256};
        let i = self.info.read();
        let d = Sha256::digest(format!("{}|{:?}|{:?}", i.id, i.gateway_mac, i.gateway));
        d[..8].iter().map(|b| format!("{b:02x}")).collect()
    }
    fn remember_speed(&self) {
        let best = *self.best_rx.lock();
        if best > 0.0 {
            let mut s = SPEEDS.lock();
            s.insert(self.network(), (best, today()));
            let _ = save_json("speeds.json", &*s);
        }
    }
    /// The speed this network had before, if that was measured in the last two weeks.
    fn recall_speed(&self) {
        let known = SPEEDS.lock().get(&self.network()).cloned();
        let recent = (chrono::Local::now() - chrono::Duration::days(14)).format("%Y-%m-%d").to_string();
        *self.best_rx.lock() = known.filter(|(_, day)| *day >= recent).map_or(0.0, |(v, _)| v);
    }
    pub(crate) fn capacity(&self) -> f64 {
        use links::Kind::*;
        let usual = match self.info.read().kind {
            Ethernet => 100.0,
            Wifi => 60.0,
            _ => 25.0,
        } * 125_000.0;
        let best = *self.best_rx.lock();
        let best = if best > 0.0 { best } else { usual };
        // Many providers allow a short burst and then slow down. Under load, go by what really arrives.
        match *self.loaded.lock() {
            (secs, rate) if secs >= 3 => (rate * 1.1).clamp(best * 0.05, best.max(rate)),
            _ => best,
        }
    }
    /// Typical answer time, variation and percentage of lost probes.
    pub fn quality(&self) -> (Option<f32>, f32, f32) {
        let p = self.pings.lock();
        let mut ok: Vec<f32> = p.iter().flatten().copied().collect();
        let loss = if p.is_empty() { 0.0 } else { (p.len() - ok.len()) as f32 * 100.0 / p.len() as f32 };
        let steps = ok.windows(2).map(|w| (w[1] - w[0]).abs()).sum::<f32>();
        let jitter = if ok.len() > 1 { steps / (ok.len() - 1) as f32 } else { 0.0 };
        ok.sort_by(f32::total_cmp);
        (ok.get(ok.len() / 2).copied(), jitter, loss)
    }
}

/// network -> (bytes per second, day)
static SPEEDS: std::sync::LazyLock<Mutex<HashMap<String, (f64, String)>>> = std::sync::LazyLock::new(|| Mutex::new(load_json("speeds.json").unwrap_or_default()));

pub const OPEN: u8 = 0;
pub const CLOSED: u8 = 1;
pub const BLOCKED: u8 = 2;
pub const FAILED: u8 = 3;

pub struct Conn {
    pub id: u64,
    pub app: App,
    pub host: String,
    pub port: u16,
    pub udp: bool,
    /// Link id, or empty for the local network.
    pub link: Mutex<String>,
    pub ip: Mutex<Option<IpAddr>>,
    born: Instant,
    started: u64,
    pub rx: AtomicU64,
    pub tx: AtomicU64,
    /// Already added to the program's total.
    counted: Mutex<(u64, u64)>,
    rate: AtomicU64,
    pub state: AtomicU8,
    pub stop: CancellationToken,
    /// A rule or a sign-in page chose the first link, so the others wait longer before they join in.
    pinned: bool,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ConnView {
    pub id: u64,
    pub app: String,
    pub path: String,
    pub host: String,
    pub port: u16,
    pub udp: bool,
    pub link: String,
    pub ip: Option<IpAddr>,
    pub country: String,
    pub started: u64,
    pub rx: u64,
    pub tx: u64,
    pub rate: u64,
    pub state: &'static str,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct LinkView {
    #[serde(flatten)]
    pub info: LinkInfo,
    pub prefs: LinkPrefs,
    pub up: bool,
    pub ping: Option<f32>,
    pub jitter: f32,
    pub loss: f32,
    pub pings: Vec<Option<f32>>,
    pub rx_rate: f64,
    pub tx_rate: f64,
    /// Bytes through LaneFuse since it started.
    pub fused_rx: u64,
    pub fused_tx: u64,
    pub conns: usize,
    pub used: u64,
    pub capped: bool,
    pub capacity: f64,
    pub public: Option<Public>,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub at: u64,
    pub fused: bool,
    pub since: u64,
    pub port: u16,
    pub proxy_on: bool,
    pub links: Vec<LinkView>,
    pub open: usize,
    pub blocked: u64,
    /// Groups of links that reach the internet from the same public address, so they share one line.
    pub shared_line: Vec<Vec<String>>,
    /// Name of a VPN that carries this computer's traffic. What LaneFuse combines goes around it.
    pub vpn: Option<String>,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase", tag = "type")]
pub enum Event {
    LinkUp { id: String, name: String },
    LinkDown { id: String, name: String },
    CapReached { id: String, name: String },
    CapNear { id: String, name: String },
}

/// link id -> day -> (received, sent)
type Usage = HashMap<String, HashMap<String, (u64, u64)>>;

pub struct Engine {
    cfg: RwLock<Config>,
    links: RwLock<Vec<Arc<LinkState>>>,
    conns: Mutex<HashMap<u64, Arc<Conn>>>,
    done: Mutex<VecDeque<Arc<Conn>>>,
    next: AtomicU64,
    turn: AtomicUsize,
    blocked: AtomicU64,
    /// Site -> link, for sites that should keep seeing one address.
    steady: Mutex<HashMap<String, String>>,
    pub resolver: Resolver,
    pub events: broadcast::Sender<Event>,
    pub(crate) running: Mutex<Option<CancellationToken>>,
    pub(crate) since: AtomicU64,
    pub(crate) bound: AtomicU32,
    pub(crate) proxy_on: AtomicBool,
    usage: Mutex<Usage>,
    relayed: Mutex<HashMap<(App, String), (u64, u64)>>,
    told: Mutex<HashSet<String>>,
    vpn: Mutex<Option<String>>,
    /// Programs the system firewall keeps offline. It does not look at traffic inside this computer, so
    /// without this list such a program could go online through LaneFuse.
    walls: RwLock<HashSet<String>>,
    /// Turning on and off one after the other, never at the same time.
    pub(crate) switching: tokio::sync::Mutex<()>,
}

#[derive(Debug)]
pub enum Refused {
    Blocked,
    Failed(io::Error),
}
impl From<io::Error> for Refused {
    fn from(e: io::Error) -> Self {
        Self::Failed(e)
    }
}

fn site_matches(rule: &str, host: &str) -> bool {
    let (rule, host) = (rule.trim_start_matches("*.").trim_matches('.').to_ascii_lowercase(), host.to_ascii_lowercase());
    !rule.is_empty() && (host == rule || host.ends_with(&format!(".{rule}")))
}

/// The first rule that fits. Site rules win over app rules because they are more specific.
pub fn find_rule<'a>(rules: &'a [Rule], app: &App, host: &str) -> Option<&'a Rule> {
    let hit = |t: Target| {
        rules.iter().find(|r| {
            r.target == t
                && match t {
                    Target::Site => site_matches(&r.value, host),
                    Target::App => !app.file.is_empty() && (r.value.eq_ignore_ascii_case(&app.file) || r.value.eq_ignore_ascii_case(&crate::watch::id_of(app))),
                }
        })
    };
    hit(Target::Site).or_else(|| hit(Target::App))
}

impl Engine {
    pub fn new(cfg: Config) -> Arc<Self> {
        Arc::new(Self {
            links: RwLock::new(links::discover().into_iter().map(|l| Arc::new(LinkState::new(l))).collect()),
            cfg: RwLock::new(cfg),
            conns: Default::default(),
            done: Default::default(),
            next: AtomicU64::new(1),
            turn: AtomicUsize::new(0),
            blocked: AtomicU64::new(0),
            steady: Default::default(),
            resolver: Resolver::default(),
            events: broadcast::channel(64).0,
            running: Default::default(),
            since: AtomicU64::new(0),
            bound: AtomicU32::new(0),
            proxy_on: AtomicBool::new(false),
            usage: Mutex::new(load_json("usage.json").unwrap_or_default()),
            relayed: Default::default(),
            told: Default::default(),
            vpn: Default::default(),
            walls: Default::default(),
            switching: Default::default(),
        })
    }

    pub fn config(&self) -> Config {
        self.cfg.read().clone()
    }
    pub fn set_config(&self, new: Config) -> anyhow::Result<()> {
        let dns_changed = self.cfg.read().dns != new.dns;
        new.save()?;
        *self.cfg.write() = new;
        if dns_changed {
            self.resolver.clear();
        }
        self.steady.lock().clear();
        Ok(())
    }
    pub fn links(&self) -> Vec<Arc<LinkState>> {
        self.links.read().clone()
    }
    pub fn link(&self, id: &str) -> Option<Arc<LinkState>> {
        self.links.read().iter().find(|l| l.info.read().id == id).cloned()
    }
    /// Links that are switched on and under their data cap.
    pub fn enabled(&self) -> Vec<Arc<LinkState>> {
        let c = self.config();
        self.links().into_iter().filter(|l| c.prefs(&l.id()).enabled && !self.capped(&l.id(), &c)).collect()
    }

    /// Links for one big job: the backup links only when nothing else works.
    pub fn workers(&self) -> Vec<Arc<LinkState>> {
        let c = self.config();
        let (main, spare): (Vec<_>, Vec<_>) = self.enabled().into_iter().partition(|l| c.prefs(&l.id()).role == Role::Always);
        if main.iter().any(|l| l.up.load(Relaxed)) || spare.is_empty() { main } else { spare }
    }
    /// Reads again which programs the system firewall keeps offline.
    pub fn refresh_walls(&self) {
        *self.walls.write() = crate::safety::walled().into_iter().map(|p| p.to_lowercase()).collect();
    }
    /// Writes the data use to disk. Also called when LaneFuse closes.
    pub fn save(&self) {
        let u = self.usage.lock().clone();
        let _ = save_json("usage.json", &u);
    }

    // ------------------------------------------------------------------ data caps

    pub fn used(&self, id: &str, period: &str) -> u64 {
        let prefix = if period == "day" { today() } else { today()[..7].to_string() };
        let u = self.usage.lock();
        u.get(id).map(|d| d.iter().filter(|(k, _)| k.starts_with(&prefix)).map(|(_, (r, t))| r + t).sum()).unwrap_or(0)
    }
    fn capped(&self, id: &str, cfg: &Config) -> bool {
        let p = cfg.prefs(id);
        p.cap_bytes > 0 && self.used(id, &p.cap_period) >= p.cap_bytes
    }

    // ------------------------------------------------------------------ choosing and dialling

    fn candidates(&self, cfg: &Config, conns: &HashMap<u64, Arc<Conn>>) -> Vec<Candidate> {
        let mut busy: HashMap<String, u32> = HashMap::new();
        for c in conns.values().filter(|c| !c.udp) {
            if c.born.elapsed() < Duration::from_secs(3) || c.rate.load(Relaxed) > 30_000 {
                *busy.entry(c.link.lock().clone()).or_default() += 1;
            }
        }
        self.links()
            .iter()
            .filter_map(|l| {
                let i = l.info(); // a copy: `capacity` below reads the same lock again
                let p = cfg.prefs(&i.id);
                p.enabled.then(|| Candidate {
                    role: p.role,
                    up: l.up.load(Relaxed),
                    capped: self.capped(&i.id, cfg),
                    is_default: i.is_default,
                    busy: busy.get(&i.id).copied().unwrap_or(0),
                    capacity: l.capacity(),
                    rtt_ms: l.quality().0,
                    id: i.id.clone(),
                })
            })
            .collect()
    }

    /// Books a connection: applies the rules, picks the links to try and lists it right away, so that
    /// connections arriving in the same instant already see each other.
    pub(crate) fn admit(&self, app: App, host: &str, port: u16, udp: bool) -> Result<(Arc<Conn>, Vec<String>), Refused> {
        let cfg = self.config();
        let rule = find_rule(&cfg.rules, &app, host).map(|r| r.action.clone());
        let walled = !app.path.is_empty() && self.walls.read().contains(&app.path.to_lowercase());
        let mut conns = self.conns.lock();
        let mut pinned = false;
        let mut order = balance::order(cfg.mode, self.turn.fetch_add(1, Relaxed), &self.candidates(&cfg, &conns));
        let first = |id: &str, order: &mut Vec<String>| {
            if let Some(at) = order.iter().position(|x| x == id) {
                order[..=at].rotate_right(1);
            }
        };
        match &rule {
            Some(Action::Use(id)) => {
                first(id, &mut order);
                pinned = order.first() == Some(id);
            }
            None if cfg.steady_logins && balance::is_sensitive(host) => {
                pinned = true;
                let mut steady = self.steady.lock();
                let site = balance::site(host);
                match steady.get(&site).cloned() {
                    Some(id) if order.contains(&id) => first(&id, &mut order),
                    _ => {
                        // Start sign-ins on the system's own link: it is the address the site already knows.
                        if let Some(d) = self.links().iter().find(|l| l.info.read().is_default) {
                            first(&d.id(), &mut order);
                        }
                        if let Some(id) = order.first() {
                            steady.insert(site, id.clone());
                        }
                    }
                }
            }
            _ => {}
        }
        let blocked = walled || rule == Some(Action::Block);
        let conn = Arc::new(Conn {
            id: self.next.fetch_add(1, Relaxed),
            app,
            host: host.to_string(),
            port,
            udp,
            link: Mutex::new(if blocked { String::new() } else { order.first().cloned().unwrap_or_default() }),
            ip: Mutex::new(host.parse().ok()),
            born: Instant::now(),
            started: now_ms(),
            rx: AtomicU64::new(0),
            tx: AtomicU64::new(0),
            counted: Default::default(),
            rate: AtomicU64::new(0),
            state: AtomicU8::new(if blocked { BLOCKED } else { OPEN }),
            stop: CancellationToken::new(),
            pinned,
        });
        if blocked {
            drop(conns);
            self.blocked.fetch_add(1, Relaxed);
            self.remember(conn);
            return Err(Refused::Blocked);
        }
        conns.insert(conn.id, conn.clone());
        Ok((conn, order))
    }

    fn remember(&self, c: Arc<Conn>) {
        let mut d = self.done.lock();
        d.push_back(c);
        while d.len() > 400 {
            d.pop_front();
        }
    }
    /// Adds what a connection moved since the last time to its program's total.
    fn book(&self, c: &Conn) -> u64 {
        let (rx, tx) = (c.rx.load(Relaxed), c.tx.load(Relaxed));
        let mut was = c.counted.lock();
        let d = (rx - was.0, tx - was.1);
        *was = (rx, tx);
        if d.0 + d.1 > 0 {
            let link = c.link.lock().clone();
            // Without a link it went to the local network, not to the internet.
            if !link.is_empty() {
                let mut r = self.relayed.lock();
                let e = r.entry((c.app.clone(), link)).or_default();
                *e = (e.0 + d.0, e.1 + d.1);
            }
        }
        d.0 + d.1
    }
    /// Bytes per program and link since the last call.
    pub(crate) fn take_relayed(&self) -> HashMap<(App, String), (u64, u64)> {
        std::mem::take(&mut *self.relayed.lock())
    }
    pub(crate) fn finish(&self, c: &Arc<Conn>, state: u8) {
        if self.conns.lock().remove(&c.id).is_some() {
            self.book(c);
            c.state.store(state, Relaxed);
            c.rate.store(0, Relaxed);
            self.remember(c.clone());
        }
    }
    pub fn close(&self, id: u64) {
        if let Some(c) = self.conns.lock().get(&id) {
            c.stop.cancel();
        }
    }

    /// The link is `None` when the name turned out to be a machine on the local network.
    async fn dial_on(&self, id: &str, host: &str, port: u16, mode: DnsMode) -> io::Result<(TcpStream, Option<Arc<LinkState>>, IpAddr)> {
        let link = self.link(id).ok_or_else(|| io::Error::new(io::ErrorKind::NotConnected, "link is gone"))?;
        let info = link.info();
        let ips = self.resolver.resolve(&info, mode, host).await?;
        let mut last = io::Error::from(io::ErrorKind::NotFound);
        for ip in ips.into_iter().filter(|i| i.is_ipv4() || info.ip6.is_some() || net::is_local(*i)).take(3) {
            // The system knows best which adapter reaches the local network.
            let (near, to, wait) = (net::is_local(ip), SocketAddr::new(ip, port), Duration::from_secs(8));
            let r = if near { tokio::time::timeout(wait, TcpStream::connect(to)).await.unwrap_or_else(|_| Err(io::ErrorKind::TimedOut.into())) } else { net::connect(&info, to, wait).await };
            match r {
                Ok(s) => return Ok((s, (!near).then_some(link), ip)),
                Err(e) => last = e,
            }
        }
        Err(last)
    }

    /// Connects through the first link that answers. A slow link gets company after 1.2 seconds, so a
    /// dying connection costs a moment instead of a timeout. A backup link, or any other link than the one a
    /// rule asked for, has to wait longer.
    pub(crate) async fn dial(&self, conn: &Conn, order: &[String]) -> io::Result<(TcpStream, Option<Arc<LinkState>>)> {
        use futures_util::{stream::FuturesUnordered, StreamExt};
        let cfg = self.config();
        let mode = cfg.dns;
        let mut tries = FuturesUnordered::new();
        let mut next = order.iter();
        let mut last = io::Error::new(io::ErrorKind::NotConnected, "no link is switched on");
        loop {
            match next.next() {
                Some(id) => tries.push(self.dial_on(id, &conn.host, conn.port, mode)),
                None if tries.is_empty() => return Err(last),
                None => {}
            }
            let patient = conn.pinned || next.as_slice().first().is_some_and(|id| cfg.prefs(id).role == Role::Backup);
            tokio::select! {
                Some(r) = tries.next() => match r {
                    Ok((s, l, ip)) => {
                        *conn.link.lock() = l.as_ref().map(|l| l.id()).unwrap_or_default();
                        *conn.ip.lock() = Some(ip);
                        return Ok((s, l));
                    }
                    // The DNS filter said no. Asking through another link would only get the same answer.
                    Err(e) if e.kind() == io::ErrorKind::PermissionDenied && mode != DnsMode::Network => {
                        self.blocked.fetch_add(1, Relaxed);
                        return Err(e);
                    }
                    Err(e) => last = e,
                },
                _ = tokio::time::sleep(Duration::from_millis(if patient { 6000 } else { 1200 })), if next.len() > 0 => {}
            }
        }
    }

    pub(crate) fn alive(&self, l: &LinkState) -> CancellationToken {
        l.alive.lock().clone()
    }

    // ------------------------------------------------------------------ background work

    pub fn start(self: &Arc<Self>) {
        let e = self.clone();
        tokio::spawn(async move {
            let mut t = tokio::time::interval(Duration::from_secs(1));
            t.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            for n in 0u64.. {
                t.tick().await;
                e.count();
                if n % 3 == 0 {
                    e.refresh_links().await;
                }
                if n % 4 == 0 {
                    for l in e.links() {
                        let e = e.clone();
                        tokio::spawn(async move { e.probe(l).await });
                    }
                }
                if n % 20 == 19 {
                    let e = e.clone();
                    let _ = tokio::task::spawn_blocking(move || e.save()).await;
                }
                if n % 5 == 0 && e.running.lock().is_some() {
                    let e = e.clone();
                    let _ = tokio::task::spawn_blocking(move || e.refresh_walls()).await;
                }
            }
        });
    }

    /// Reads the byte counters once and works out speeds and data use.
    fn count(&self) {
        let (cfg, day) = (self.config(), today());
        let mut busy: HashMap<String, u32> = HashMap::new();
        for c in self.conns.lock().values() {
            let n = self.book(c);
            c.rate.store(n, Relaxed);
            if n > 30_000 {
                *busy.entry(c.link.lock().clone()).or_default() += 1;
            }
        }
        for l in self.links() {
            let info = l.info();
            let Some((rx, tx)) = counters(&info) else { continue };
            let was = l.counters.lock().replace((rx, tx, Instant::now()));
            let Some((r0, t0, at)) = was else { continue };
            // A counter that went backwards means the adapter was reset.
            let (dr, dt, s) = (rx.saturating_sub(r0), tx.saturating_sub(t0), at.elapsed().as_secs_f64().max(0.2));
            let (r, t) = (dr as f64 / s, dt as f64 / s);
            *l.rate.lock() = (r, t);
            {
                let mut x = l.loaded.lock();
                *x = if busy.get(&info.id).is_some_and(|n| *n >= 3) { (x.0 + 1, if x.0 < 2 { r } else { x.1 * 0.7 + r * 0.3 }) } else { (0, 0.0) };
            }
            {
                let mut best = l.best_rx.lock();
                if r > *best && r > 1_000_000.0 {
                    *best = r;
                }
            }
            {
                let mut u = self.usage.lock();
                let days = u.entry(info.id.clone()).or_default();
                let e = days.entry(day.clone()).or_default();
                *e = (e.0 + dr, e.1 + dt);
                if days.len() > 100 {
                    if let Some(oldest) = days.keys().min().cloned() {
                        days.remove(&oldest);
                    }
                }
            }
            let p = cfg.prefs(&info.id);
            if p.cap_bytes > 0 {
                let used = self.used(&info.id, &p.cap_period);
                let period = if p.cap_period == "day" { &day[..] } else { &day[..7] };
                for (part, near) in [(1.0, false), (0.8, true)] {
                    if used as f64 >= p.cap_bytes as f64 * part {
                        // Say it once per period, and "80%" only while the cap is not reached yet.
                        if self.told.lock().insert(format!("{}{}{}", info.id, period, near)) {
                            let (id, name) = (info.id.clone(), info.name.clone());
                            let _ = self.events.send(if near { Event::CapNear { id, name } } else { Event::CapReached { id, name } });
                            if !near {
                                self.told.lock().insert(format!("{}{}{}", info.id, period, true));
                                l.alive.lock().cancel();
                                *l.alive.lock() = CancellationToken::new();
                            }
                        }
                        break;
                    }
                }
            }
        }
    }

    pub async fn refresh_links(&self) {
        let Ok((found, vpn)) = tokio::task::spawn_blocking(links::discover_all).await else { return };
        *self.vpn.lock() = vpn;
        let mut gone = vec![];
        let mut fresh = vec![];
        {
            let mut links = self.links.write();
            links.retain(|l| {
                let keep = found.iter().any(|f| f.id == l.info.read().id);
                if !keep {
                    gone.push(l.clone());
                }
                keep
            });
            for f in found {
                match links.iter().find(|l| l.info.read().id == f.id) {
                    Some(l) if *l.info.read() == f => {}
                    Some(l) => {
                        // A new address: connections from the old one are dead already.
                        if l.info.read().ip != f.ip {
                            l.alive.lock().cancel();
                            *l.alive.lock() = CancellationToken::new();
                            *l.public.lock() = None;
                        }
                        let moved = l.info.read().gateway_mac != f.gateway_mac;
                        *l.info.write() = f;
                        if moved {
                            l.recall_speed();
                        }
                    }
                    None => {
                        let l = Arc::new(LinkState::new(f));
                        links.push(l.clone());
                        fresh.push(l);
                    }
                }
            }
        }
        for l in gone {
            l.alive.lock().cancel();
            let i = l.info();
            let _ = self.events.send(Event::LinkDown { id: i.id, name: i.name });
        }
        for l in fresh {
            let i = l.info();
            let _ = self.events.send(Event::LinkUp { id: i.id, name: i.name });
        }
    }

    /// Finds out how fast each new network is, so the first downloads are already shared well.
    /// Takes about a second and at most 40 MB (4 MB on a phone).
    pub(crate) async fn learn(self: Arc<Self>) {
        let new = self.enabled().into_iter().filter(|l| *l.best_rx.lock() == 0.0);
        futures_util::future::join_all(new.map(|l| async move {
            let v = crate::speed::quick(&l.info()).await;
            if v > 0.0 {
                l.set_measured(v);
            }
        }))
        .await;
    }

    async fn probe(&self, l: Arc<LinkState>) {
        const TARGETS: [[u8; 4]; 3] = [[1, 1, 1, 1], [8, 8, 8, 8], [9, 9, 9, 9]];
        let info = l.info();
        let mut got = None;
        for t in TARGETS {
            let at = Instant::now();
            if net::connect(&info, (t, 443).into(), Duration::from_millis(1800)).await.is_ok() {
                got = Some(at.elapsed().as_secs_f32() * 1000.0);
                break;
            }
        }
        // Data still arriving proves the link works even when these addresses are blocked.
        let moving = l.rate.lock().0 > 60_000.0;
        {
            let mut p = l.pings.lock();
            if got.is_some() || !moving {
                p.push_back(got);
            }
            while p.len() > 30 {
                p.pop_front();
            }
        }
        if got.is_some() || moving {
            l.misses.store(0, Relaxed);
            if !l.up.swap(true, Relaxed) {
                let _ = self.events.send(Event::LinkUp { id: info.id.clone(), name: info.name.clone() });
            }
            if l.public.lock().is_none() {
                if let Some(p) = whoami(&info).await {
                    *l.public.lock() = Some(p);
                }
            }
        } else if l.misses.fetch_add(1, Relaxed) >= 1 && l.up.swap(false, Relaxed) {
            l.alive.lock().cancel();
            *l.alive.lock() = CancellationToken::new();
            let _ = self.events.send(Event::LinkDown { id: info.id, name: info.name });
        }
    }

    // ------------------------------------------------------------------ what the window shows

    pub fn snapshot(&self) -> Snapshot {
        let cfg = self.config();
        let conns = self.conns.lock();
        let links: Vec<LinkView> = self
            .links()
            .iter()
            .map(|l| {
                let info = l.info();
                let prefs = cfg.prefs(&info.id);
                let (ping, jitter, loss) = l.quality();
                let (rx_rate, tx_rate) = *l.rate.lock();
                LinkView {
                    up: l.up.load(Relaxed),
                    ping,
                    jitter,
                    loss,
                    pings: l.pings.lock().iter().copied().collect(),
                    rx_rate,
                    tx_rate,
                    fused_rx: l.rx.load(Relaxed),
                    fused_tx: l.tx.load(Relaxed),
                    conns: conns.values().filter(|c| *c.link.lock() == info.id).count(),
                    used: self.used(&info.id, &prefs.cap_period),
                    capped: self.capped(&info.id, &cfg),
                    capacity: *l.best_rx.lock(),
                    public: l.public.lock().clone(),
                    prefs,
                    info,
                }
            })
            .collect();
        let mut by_ip: HashMap<IpAddr, Vec<String>> = HashMap::new();
        for l in &links {
            if let Some(p) = &l.public {
                by_ip.entry(p.ip).or_default().push(l.info.id.clone());
            }
        }
        Snapshot {
            at: now_ms(),
            fused: self.running.lock().is_some(),
            since: self.since.load(Relaxed),
            port: self.bound.load(Relaxed) as u16,
            proxy_on: self.proxy_on.load(Relaxed),
            open: conns.len(),
            blocked: self.blocked.load(Relaxed),
            shared_line: by_ip.into_values().filter(|v| v.len() > 1).collect(),
            vpn: self.vpn.lock().clone(),
            links,
        }
    }

    /// Open connections first, then the ones that ended most recently.
    pub fn connections(&self) -> Vec<ConnView> {
        let view = |c: &Arc<Conn>| {
            let ip = *c.ip.lock();
            ConnView {
                id: c.id,
                app: c.app.name.clone(),
                path: c.app.path.clone(),
                host: c.host.clone(),
                port: c.port,
                udp: c.udp,
                link: c.link.lock().clone(),
                country: ip.map(geo::country).unwrap_or_default(),
                ip,
                started: c.started,
                rx: c.rx.load(Relaxed),
                tx: c.tx.load(Relaxed),
                rate: c.rate.load(Relaxed),
                state: ["open", "closed", "blocked", "failed"][c.state.load(Relaxed) as usize],
            }
        };
        let mut open: Vec<ConnView> = self.conns.lock().values().map(view).collect();
        open.sort_by_key(|c| (std::cmp::Reverse(c.rate), std::cmp::Reverse(c.id)));
        open.extend(self.done.lock().iter().rev().map(view));
        open
    }

    pub(crate) fn owner_of(&self, client: SocketAddr) -> App {
        apps::owner(client).unwrap_or_default()
    }
}

/// Total bytes the adapter has received and sent.
fn counters(l: &LinkInfo) -> Option<(u64, u64)> {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::NetworkManagement::IpHelper::*;
        let mut row = MIB_IF_ROW2 { InterfaceIndex: l.index, ..Default::default() };
        (GetIfEntry2(&mut row).0 == 0).then_some((row.InOctets, row.OutOctets))
    }
    #[cfg(target_os = "linux")]
    {
        let read = |f: &str| std::fs::read_to_string(format!("/sys/class/net/{}/statistics/{f}", l.id)).ok()?.trim().parse().ok();
        Some((read("rx_bytes")?, read("tx_bytes")?))
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        let n = sysinfo::Networks::new_with_refreshed_list().ok()?;
        n.get(std::ffi::OsStr::new(&l.id)).map(|d| (d.total_received(), d.total_transmitted()))
    }
}

/// The address and provider the internet sees for this link.
async fn whoami(l: &LinkInfo) -> Option<Public> {
    let c = net::http(l).timeout(Duration::from_secs(6)).build().ok()?;
    let t = c.get("https://speed.cloudflare.com/cdn-cgi/trace").send().await.ok()?.text().await.ok()?;
    let get = |k: &str| t.lines().find_map(|x| x.strip_prefix(k)).map(str::to_string);
    let ip: IpAddr = get("ip=")?.parse().ok()?;
    Some(Public { ip, country: get("loc=").unwrap_or_default(), isp: geo::org(ip) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Action;
    fn app(file: &str) -> App {
        App { file: file.into(), ..Default::default() }
    }
    fn rule(target: Target, value: &str, action: Action) -> Rule {
        Rule { target, value: value.into(), action }
    }
    #[test]
    fn site_rules_beat_app_rules() {
        let rules = [rule(Target::App, "Chrome.exe", Action::Block), rule(Target::Site, "example.com", Action::Use("wifi".into()))];
        assert_eq!(find_rule(&rules, &app("chrome.exe"), "cdn.example.com").unwrap().action, Action::Use("wifi".into()));
        assert_eq!(find_rule(&rules, &app("chrome.exe"), "other.com").unwrap().action, Action::Block);
        assert!(find_rule(&rules, &app("firefox.exe"), "notexample.com").is_none());
        assert!(find_rule(&rules, &app(""), "other.com").is_none(), "an unknown app matches no app rule");
    }
}
