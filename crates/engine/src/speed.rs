//! Measures every link alone and then all of them together, so the gain is a fact and not a promise.
use crate::{
    engine::{now_ms, Engine},
    links::{Kind, LinkInfo},
    net,
};
use anyhow::{bail, Result};
use futures_util::{future::join_all, StreamExt};
use serde::{Deserialize, Serialize};
use std::{
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
        Arc,
    },
    time::{Duration, Instant},
};

const HOST: &str = "https://speed.cloudflare.com";

/// Where test data comes from. Cloudflare turns addresses away that test a lot; then the nearest of
/// Hetzner's public test servers take over. Each allows two downloads at once, and no uploads.
#[derive(Clone, PartialEq, Debug)]
enum Source {
    Cloudflare,
    /// Address and city, nearest first.
    Hetzner(Vec<(&'static str, &'static str)>),
}
impl Source {
    /// Parallel downloads per link.
    fn lanes(&self) -> usize {
        match self {
            Source::Cloudflare => 6,
            Source::Hetzner(at) => at.len() * 2,
        }
    }
    fn name(&self) -> String {
        match self {
            Source::Cloudflare => "Cloudflare".into(),
            Source::Hetzner(at) => format!("Hetzner, {}", at[0].1),
        }
    }
    fn get(&self, c: &reqwest::Client, size: u64, lane: usize) -> reqwest::RequestBuilder {
        match self {
            Source::Cloudflare => c.get(format!("{HOST}/__down?bytes={size}")),
            Source::Hetzner(at) => c.get(format!("https://{}-speed.hetzner.com/10GB.bin", at[lane / 2 % at.len()].0)).header("range", format!("bytes=0-{}", size.max(1) - 1)),
        }
    }
    /// Cloudflare if it serves all of these links, or else the nearest other server.
    async fn find(links: &[LinkInfo]) -> Option<Source> {
        let serves = |l: LinkInfo, s: Source| async move {
            let r = s.get(&net::http(&l).timeout(Duration::from_secs(5)).build().ok()?, 25_000_000, 0).send().await.ok()?;
            r.status().is_success().then_some(s)
        };
        if join_all(links.iter().map(|l| serves(l.clone(), Source::Cloudflare))).await.iter().all(Option::is_some) {
            return Some(Source::Cloudflare);
        }
        const MORE: [(&str, &str); 6] = [("fsn1", "Falkenstein"), ("nbg1", "Nuremberg"), ("hel1", "Helsinki"), ("ash", "Ashburn"), ("hil", "Hillsboro"), ("sin", "Singapore")];
        let first = links.first()?;
        let mut tries: futures_util::stream::FuturesUnordered<_> = MORE.iter().map(|(a, c)| serves(first.clone(), Source::Hetzner(vec![(a, c)]))).collect();
        let mut near = vec![];
        while let Some(r) = tries.next().await {
            if let Some(Source::Hetzner(at)) = r {
                near.extend(at);
            }
            if near.len() == 3 {
                break;
            }
        }
        (!near.is_empty()).then_some(Source::Hetzner(near))
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct LinkResult {
    pub id: String,
    pub name: String,
    pub kind: String,
    /// Megabits per second.
    pub down: f64,
    pub up: f64,
    /// Milliseconds, with the line idle and with the line full.
    pub ping: f64,
    pub jitter: f64,
    pub busy_ping: f64,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub at: u64,
    pub links: Vec<LinkResult>,
    pub down: f64,
    pub up: f64,
    /// Data the test itself used.
    pub bytes: u64,
    /// The links share one public address, so little gain is expected.
    pub shared: bool,
    /// Who sent the test data. With some, uploads can't be measured and stay 0.
    #[serde(default)]
    pub server: String,
}
impl Report {
    /// Together compared with the best single link: 1.8 means 80% faster.
    pub fn gain(&self) -> f64 {
        let best = self.links.iter().map(|l| l.down).fold(0.0, f64::max);
        if best > 0.0 { self.down / best } else { 0.0 }
    }

    /// What each link carried while all of them were busy. A link that carried more there than on its
    /// own was measured too low on its own, so its figure goes up. That way the gain is never overstated.
    fn together(&mut self, parts: &[f64]) {
        self.down = parts.iter().sum();
        for (l, p) in self.links.iter_mut().zip(parts) {
            l.down = l.down.max(*p);
        }
    }
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Sample {
    /// "ping", "down" or "up"
    pub phase: &'static str,
    /// Link id, or "all".
    pub link: String,
    pub mbps: f64,
    /// Whole test, 0 to 1.
    pub progress: f64,
}

struct Flow {
    link: LinkInfo,
    from: Source,
    client: reqwest::Client,
    bytes: AtomicU64,
}

fn flow(l: &LinkInfo, from: &Source) -> Result<Arc<Flow>> {
    // HTTP/1 on purpose: every download then has a connection of its own, as in browsers and Steam.
    let client = net::http(l).http1_only().pool_max_idle_per_host(6).build()?;
    Ok(Arc::new(Flow { link: l.clone(), from: from.clone(), client, bytes: AtomicU64::new(0) }))
}

/// How much one phase may use on this link. Phones pay for data.
fn budget(l: &LinkInfo) -> u64 {
    if matches!(l.kind, Kind::Phone | Kind::Mobile) { 60_000_000 } else { 400_000_000 }
}

async fn lane(f: Arc<Flow>, n: usize, up: bool, stop: Arc<AtomicBool>, limit: u64) {
    let mut misses = 0;
    while !stop.load(Relaxed) && misses < 9 && f.bytes.load(Relaxed) < limit {
        let ok = if up {
            let (f2, stop2) = (f.clone(), stop.clone());
            let body = futures_util::stream::unfold(0usize, move |n| {
                let (f, stop) = (f2.clone(), stop2.clone());
                async move {
                    if n >= 160 || stop.load(Relaxed) || f.bytes.load(Relaxed) >= limit {
                        return None;
                    }
                    f.bytes.fetch_add(65_536, Relaxed);
                    static ZEROS: [u8; 65_536] = [0; 65_536];
                    Some((Ok::<_, std::io::Error>(bytes::Bytes::from_static(&ZEROS)), n + 1))
                }
            });
            f.client.post(format!("{HOST}/__up")).body(reqwest::Body::wrap_stream(body)).send().await.is_ok_and(|r| r.status().is_success())
        } else {
            match f.from.get(&f.client, if f.from == Source::Cloudflare { 25_000_000 } else { 400_000_000 }, n).send().await.and_then(|r| r.error_for_status()) {
                Ok(r) => {
                    let mut s = r.bytes_stream();
                    let mut fine = true;
                    while let Some(c) = s.next().await {
                        let Ok(c) = c else { fine = false; break };
                        f.bytes.fetch_add(c.len() as u64, Relaxed);
                        if stop.load(Relaxed) || f.bytes.load(Relaxed) >= limit {
                            break;
                        }
                    }
                    fine
                }
                Err(_) => false,
            }
        };
        if ok { misses = 0 } else {
            misses += 1;
            tokio::time::sleep(Duration::from_millis(100 + 100 * misses)).await;
        }
    }
}

/// Fills the given links for a few seconds. Returns megabits per second for each, without the slow start.
async fn fill(flows: &[Arc<Flow>], up: bool, mut report: impl FnMut(f64, f64)) -> Vec<f64> {
    // Many providers let the first seconds run faster than the plan. Only what comes after counts.
    const LENGTH: f64 = 8.0;
    const WARM_UP: f64 = 4.0;
    let stop = Arc::new(AtomicBool::new(false));
    let start: Vec<u64> = flows.iter().map(|f| f.bytes.load(Relaxed)).collect();
    let mut lanes: Vec<_> = flows
        .iter()
        .zip(&start)
        .flat_map(|(f, s)| (0..f.from.lanes()).map(|n| tokio::spawn(lane(f.clone(), n, up, stop.clone(), s + budget(&f.link)))).collect::<Vec<_>>())
        .collect();
    let each = || flows.iter().map(|f| f.bytes.load(Relaxed)).collect::<Vec<_>>();
    let total = || each().iter().sum::<u64>();
    let t0 = Instant::now();
    let (mut early, mut steady, mut last) = (None::<(f64, Vec<u64>)>, None::<(f64, Vec<u64>)>, (Instant::now(), total()));
    let mut smooth = 0.0;
    let mut end = (0.0, start.clone());
    loop {
        tokio::time::sleep(Duration::from_millis(100)).await;
        let (t, b) = (t0.elapsed().as_secs_f64(), total());
        let now = (b - last.1) as f64 * 8e-6 / last.0.elapsed().as_secs_f64();
        last = (Instant::now(), b);
        smooth = if smooth == 0.0 { now } else { smooth * 0.75 + now * 0.25 };
        report(smooth, (t / LENGTH).min(1.0));
        if early.is_none() && t >= 1.0 {
            early = Some((t, each()));
        }
        if steady.is_none() && t >= WARM_UP {
            steady = Some((t, each()));
        }
        let done = lanes.iter().all(|l| l.is_finished());
        if !done {
            end = (t, each());
        }
        if done || t >= LENGTH {
            break;
        }
    }
    stop.store(true, Relaxed);
    let _ = tokio::time::timeout(Duration::from_secs(1), join_all(&mut lanes)).await;
    lanes.iter().for_each(|l| l.abort());
    // A link that used up its data allowance early is measured over the time it was busy.
    let (t1, b1) = steady.filter(|s| end.0 - s.0 > 0.8).or(early.filter(|s| end.0 - s.0 > 0.5)).unwrap_or((0.0, start));
    end.1.iter().zip(&b1).map(|(b, a)| if end.0 <= t1 { 0.0 } else { (b - a) as f64 * 8e-6 / (end.0 - t1) }).collect()
}

/// A short look at how fast a link is. Bytes per second, or 0 when it can't be told.
pub(crate) async fn quick(l: &LinkInfo) -> f64 {
    let Some(from) = Source::find(std::slice::from_ref(l)).await else { return 0.0 };
    let Ok(f) = flow(l, &from) else { return 0.0 };
    let limit = budget(l) / 10;
    let limit = if limit < 10_000_000 { 4_000_000 } else { limit };
    let stop = Arc::new(AtomicBool::new(false));
    let lanes: Vec<_> = (0..from.lanes()).map(|n| tokio::spawn(lane(f.clone(), n, false, stop.clone(), limit))).collect();
    let mut marks = vec![];
    let t0 = Instant::now();
    while t0.elapsed() < Duration::from_secs(4) && marks.len() < 60 && !lanes.iter().all(|l| l.is_finished()) {
        tokio::time::sleep(Duration::from_millis(25)).await;
        let b = f.bytes.load(Relaxed);
        if b > 0 {
            marks.push((Instant::now(), b));
        }
    }
    stop.store(true, Relaxed);
    lanes.iter().for_each(|l| l.abort());
    // The fastest stretch of about 200 ms: the start is always slow.
    marks.windows(9).map(|w| (w[8].1 - w[0].1) as f64 / (w[8].0 - w[0].0).as_secs_f64()).fold(0.0, f64::max)
}

async fn pings(f: &Flow, n: usize) -> Vec<f64> {
    let mut out = vec![];
    for i in 0..=n {
        let t = Instant::now();
        let r = f.from.get(&f.client, 0, 0).timeout(Duration::from_secs(3)).send().await;
        // The first one also opens the connection, so it doesn't count.
        if r.is_ok() && i > 0 {
            out.push(t.elapsed().as_secs_f64() * 1000.0);
        }
    }
    out
}
fn middle(v: &[f64]) -> f64 {
    let mut v = v.to_vec();
    v.sort_by(f64::total_cmp);
    v.get(v.len() / 2).copied().unwrap_or(0.0)
}

pub async fn run(e: &Arc<Engine>, only: Option<Vec<String>>, mut on: impl FnMut(Sample)) -> Result<Report> {
    let links: Vec<_> = e.enabled().into_iter().filter(|l| only.as_ref().is_none_or(|o| o.contains(&l.id()))).collect();
    if links.is_empty() {
        bail!("No link is switched on.");
    }
    let Some(from) = Source::find(&links.iter().map(|l| l.info()).collect::<Vec<_>>()).await else { bail!("No test server answered. Wait a few minutes and try again.") };
    let flows = links.iter().map(|l| flow(&l.info(), &from)).collect::<Result<Vec<_>>>()?;
    let ups = from == Source::Cloudflare;
    let many = flows.len() > 1;
    let steps = ((flows.len() + many as usize) * (1 + ups as usize)) as f64;
    let mut step = 0.0;
    let mut out = Report { at: now_ms(), server: from.name(), ..Default::default() };
    for (l, f) in links.iter().zip(&flows) {
        let id = f.link.id.clone();
        on(Sample { phase: "ping", link: id.clone(), mbps: 0.0, progress: step / steps });
        let idle = pings(f, 8).await;
        if idle.is_empty() {
            bail!("{} could not reach the test server.", f.link.name);
        }
        let probe = flow(&f.link, &from)?;
        let busy = tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(1500)).await;
            pings(&probe, 6).await
        });
        let down = fill(std::slice::from_ref(f), false, |m, p| on(Sample { phase: "down", link: id.clone(), mbps: m, progress: (step + p) / steps })).await[0];
        step += 1.0;
        let busy_ping = tokio::time::timeout(Duration::from_secs(2), busy).await.ok().and_then(|r| r.ok()).map(|v| middle(&v)).unwrap_or(0.0);
        let mut up = 0.0;
        if ups {
            up = fill(std::slice::from_ref(f), true, |m, p| on(Sample { phase: "up", link: id.clone(), mbps: m, progress: (step + p) / steps })).await[0];
            step += 1.0;
        }
        if down <= 0.0 {
            bail!("The test server sent nothing over {}. It limits how often one address may test, so wait a few minutes and try again.", f.link.name);
        }
        l.set_measured(down * 125_000.0);
        let jitter = idle.windows(2).map(|w| (w[1] - w[0]).abs()).sum::<f64>() / (idle.len().max(2) - 1) as f64;
        out.links.push(LinkResult { id, name: f.link.name.clone(), kind: serde_json::to_value(f.link.kind)?.as_str().unwrap_or("").into(), down, up, ping: middle(&idle), jitter, busy_ping });
    }
    if many {
        let parts = fill(&flows, false, |m, p| on(Sample { phase: "down", link: "all".into(), mbps: m, progress: (step + p) / steps })).await;
        step += 1.0;
        out.together(&parts);
        if ups {
            out.up = fill(&flows, true, |m, p| on(Sample { phase: "up", link: "all".into(), mbps: m, progress: (step + p) / steps })).await.iter().sum();
        }
    } else {
        (out.down, out.up) = (out.links[0].down, out.links[0].up);
    }
    out.bytes = flows.iter().map(|f| f.bytes.load(Relaxed)).sum();
    out.shared = !e.snapshot().shared_line.is_empty();
    let mut past = history();
    past.insert(0, out.clone());
    past.truncate(60);
    let _ = crate::config::save_json("speed.json", &past);
    Ok(out)
}

pub fn history() -> Vec<Report> {
    crate::config::load_json("speed.json").unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn gain_compares_with_the_best_single_link() {
        let l = |d| LinkResult { down: d, ..Default::default() };
        let r = Report { links: vec![l(400.0), l(100.0)], down: 480.0, ..Default::default() };
        assert!((r.gain() - 1.2).abs() < 1e-9);
        assert_eq!(Report::default().gain(), 0.0);
    }
    #[test]
    fn gain_is_never_more_than_the_links_can_carry() {
        let l = |d| LinkResult { down: d, ..Default::default() };
        let mut r = Report { links: vec![l(125.0), l(100.0)], ..Default::default() };
        r.together(&[200.0, 85.0]);
        assert_eq!((r.down, r.links[0].down, r.links[1].down), (285.0, 200.0, 100.0));
        assert!((r.gain() - 1.425).abs() < 1e-9);
    }
}
