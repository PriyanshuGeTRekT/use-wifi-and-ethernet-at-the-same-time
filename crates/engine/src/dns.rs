//! Name lookups that leave through the same link as the connection they are for.
use crate::{config::DnsMode, links::LinkInfo, net};
use parking_lot::Mutex;
use std::{
    collections::HashMap,
    io,
    net::{IpAddr, SocketAddr},
    time::{Duration, Instant},
};

pub const A: u16 = 1;
pub const AAAA: u16 = 28;

/// A DNS question in wire format.
pub fn question(id: u16, host: &str, kind: u16) -> Option<Vec<u8>> {
    let mut q = Vec::with_capacity(host.len() + 18);
    q.extend(id.to_be_bytes());
    q.extend([1, 0, 0, 1, 0, 0, 0, 0, 0, 0]); // recursion wanted, one question
    for label in host.trim_end_matches('.').split('.') {
        if label.is_empty() || label.len() > 63 || !label.is_ascii() {
            return None;
        }
        q.push(label.len() as u8);
        q.extend(label.as_bytes());
    }
    q.push(0);
    q.extend(kind.to_be_bytes());
    q.extend([0, 1]);
    (q.len() <= 271).then_some(q)
}

#[derive(Debug, PartialEq)]
pub struct Answer {
    pub ips: Vec<IpAddr>,
    pub ttl: u32,
    /// 0 is fine, 3 is "no such name".
    pub code: u8,
}

fn skip_name(m: &[u8], mut p: usize) -> Option<usize> {
    loop {
        let n = *m.get(p)? as usize;
        match n {
            0 => return Some(p + 1),
            n if n & 0xC0 == 0xC0 => return Some(p + 2),
            n => p += n + 1,
        }
    }
}

pub fn parse(m: &[u8], id: u16) -> Option<Answer> {
    let u16at = |p: usize| Some(u16::from_be_bytes([*m.get(p)?, *m.get(p + 1)?]));
    if m.len() < 12 || u16at(0)? != id || m[2] & 0x80 == 0 {
        return None;
    }
    let (questions, answers) = (u16at(4)?, u16at(6)?);
    let mut p = 12;
    for _ in 0..questions {
        p = skip_name(m, p)? + 4;
    }
    let mut out = Answer { ips: vec![], ttl: 300, code: m[3] & 15 };
    for _ in 0..answers {
        p = skip_name(m, p)?;
        let (kind, len) = (u16at(p)?, u16at(p + 8)? as usize);
        let ttl = u32::from_be_bytes(m.get(p + 4..p + 8)?.try_into().ok()?);
        let data = m.get(p + 10..p + 10 + len)?;
        match (kind, len) {
            (A, 4) => out.ips.push(IpAddr::from(<[u8; 4]>::try_from(data).ok()?)),
            (AAAA, 16) => out.ips.push(IpAddr::from(<[u8; 16]>::try_from(data).ok()?)),
            _ => {}
        }
        out.ttl = out.ttl.min(ttl);
        p += 10 + len;
    }
    Some(out)
}

/// Ask one server directly, over plain UDP.
pub async fn ask(link: &LinkInfo, server: IpAddr, host: &str, kind: u16, wait: Duration) -> io::Result<Answer> {
    let bad = |s: &str| io::Error::new(io::ErrorKind::InvalidData, s.to_string());
    let id: u16 = rand::random();
    let q = question(id, host, kind).ok_or_else(|| bad("not a valid name"))?;
    let s = net::udp(link, server.is_ipv6())?;
    s.connect(SocketAddr::new(server, 53)).await?;
    s.send(&q).await?;
    let mut buf = [0u8; 4096];
    let end = tokio::time::Instant::now() + wait;
    loop {
        let n = tokio::time::timeout_at(end, s.recv(&mut buf)).await.map_err(|_| io::Error::from(io::ErrorKind::TimedOut))??;
        if let Some(a) = parse(&buf[..n], id) {
            return Ok(a);
        }
    }
}

fn provider(m: DnsMode) -> Option<(&'static str, [IpAddr; 2])> {
    let ip = |a, b, c, d| IpAddr::from([a, b, c, d]);
    Some(match m {
        DnsMode::Network => return None,
        DnsMode::Cloudflare => ("cloudflare-dns.com", [ip(1, 1, 1, 1), ip(1, 0, 0, 1)]),
        DnsMode::Quad9 => ("dns.quad9.net", [ip(9, 9, 9, 9), ip(149, 112, 112, 112)]),
        DnsMode::AdGuard => ("dns.adguard-dns.com", [ip(94, 140, 14, 14), ip(94, 140, 15, 15)]),
    })
}

type Key = (String, String);

pub fn hosts_path() -> std::path::PathBuf {
    if cfg!(windows) { format!("{}\\System32\\drivers\\etc\\hosts", std::env::var("SystemRoot").unwrap_or("C:\\Windows".into())).into() } else { "/etc/hosts".into() }
}
fn read_hosts(text: &str) -> HashMap<String, Vec<IpAddr>> {
    let mut m: HashMap<String, Vec<IpAddr>> = HashMap::new();
    for l in text.lines() {
        let mut f = l.split('#').next().unwrap_or("").split_whitespace();
        let Some(ip) = f.next().and_then(|i| i.parse::<IpAddr>().ok()) else { continue };
        for name in f {
            m.entry(name.trim_end_matches('.').to_ascii_lowercase()).or_default().push(ip);
        }
    }
    m
}
/// What this computer's hosts file says about a name. People use it to block sites and to name their own servers.
fn in_hosts(host: &str) -> Option<Vec<IpAddr>> {
    type Known = (Option<Instant>, Option<std::time::SystemTime>, HashMap<String, Vec<IpAddr>>);
    static KNOWN: std::sync::LazyLock<Mutex<Known>> = std::sync::LazyLock::new(Default::default);
    let mut k = KNOWN.lock();
    if k.0.is_none_or(|t| t.elapsed() > Duration::from_secs(3)) {
        k.0 = Some(Instant::now());
        let changed = std::fs::metadata(hosts_path()).and_then(|m| m.modified()).ok();
        if changed != k.1 {
            k.1 = changed;
            k.2 = std::fs::read(hosts_path()).map(|b| read_hosts(&String::from_utf8_lossy(&b))).unwrap_or_default();
        }
    }
    k.2.get(&host.trim_end_matches('.').to_ascii_lowercase()).cloned()
}

#[derive(Default)]
pub struct Resolver {
    cache: Mutex<HashMap<Key, (Instant, Vec<IpAddr>)>>,
    clients: Mutex<HashMap<(String, IpAddr, &'static str), reqwest::Client>>,
}

impl Resolver {
    pub fn clear(&self) {
        self.cache.lock().clear();
        self.clients.lock().clear();
    }

    fn client(&self, link: &LinkInfo, name: &'static str, ips: [IpAddr; 2]) -> io::Result<reqwest::Client> {
        let key = (link.id.clone(), IpAddr::V4(link.ip), name);
        if let Some(c) = self.clients.lock().get(&key) {
            return Ok(c.clone());
        }
        let at = ips.map(|i| SocketAddr::new(i, 443));
        let c = net::http(link).resolve_to_addrs(name, &at).timeout(Duration::from_secs(4)).build().map_err(io::Error::other)?;
        self.clients.lock().insert(key, c.clone());
        Ok(c)
    }

    async fn encrypted(&self, link: &LinkInfo, mode: DnsMode, host: &str, kind: u16) -> io::Result<Answer> {
        let (name, ips) = provider(mode).ok_or_else(|| io::Error::other("no provider"))?;
        let q = question(0, host, kind).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "not a valid name"))?;
        let r = self
            .client(link, name, ips)?
            .post(format!("https://{name}/dns-query"))
            .header("content-type", "application/dns-message")
            .header("accept", "application/dns-message")
            .body(q)
            .send()
            .await
            .and_then(|r| r.error_for_status())
            .map_err(io::Error::other)?;
        parse(&r.bytes().await.map_err(io::Error::other)?, 0).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "bad DNS answer"))
    }

    async fn lookup(&self, link: &LinkInfo, mode: DnsMode, host: &str, kind: u16) -> io::Result<Answer> {
        if mode != DnsMode::Network {
            return self.encrypted(link, mode, host, kind).await;
        }
        // Skip loopback stubs (systemd-resolved): they answer for the default link, not for this one.
        let mut last = io::Error::new(io::ErrorKind::NotFound, "this network has no DNS server");
        for server in link.dns.iter().filter(|s| !s.is_loopback() && (s.is_ipv4() || link.ip6.is_some())).take(3) {
            match ask(link, *server, host, kind, Duration::from_millis(1500)).await {
                Ok(a) if a.code == 0 || a.code == 3 => return Ok(a),
                Ok(a) => last = io::Error::other(format!("DNS error {}", a.code)),
                Err(e) => last = e,
            }
        }
        Err(last)
    }

    /// Addresses for `host`, IPv4 first. An encrypted provider that refuses a name gives `PermissionDenied`.
    pub async fn resolve(&self, link: &LinkInfo, mode: DnsMode, host: &str) -> io::Result<Vec<IpAddr>> {
        if let Ok(ip) = host.trim_matches(['[', ']']).parse() {
            return Ok(vec![ip]);
        }
        if let Some(ips) = in_hosts(host) {
            if ips.iter().all(|i| i.is_unspecified()) {
                return Err(io::Error::new(io::ErrorKind::PermissionDenied, "blocked in the hosts file"));
            }
            return Ok(ips);
        }
        // The same adapter on another network may get other answers.
        let key = (format!("{}{}{:?}", link.id, link.ip, link.gateway_mac), host.to_ascii_lowercase());
        if let Some((until, ips)) = self.cache.lock().get(&key) {
            if *until > Instant::now() {
                return Ok(ips.clone());
            }
        }
        let mut found = self.lookup(link, mode, host, A).await;
        if matches!(&found, Ok(a) if a.ips.is_empty()) && link.ip6.is_some() {
            if let Ok(six) = self.lookup(link, mode, host, AAAA).await {
                if !six.ips.is_empty() {
                    found = Ok(six);
                }
            }
        }
        let (mut ips, ttl) = match found {
            Ok(a) if !a.ips.is_empty() && a.ips.iter().all(|i| i.is_unspecified()) => {
                return Err(io::Error::new(io::ErrorKind::PermissionDenied, "refused by the DNS filter"));
            }
            Ok(a) if !a.ips.is_empty() => (a.ips, a.ttl),
            Ok(a) if mode == DnsMode::Quad9 && a.code == 3 => {
                // Quad9 answers "no such name" for names on its malware list.
                return Err(io::Error::new(io::ErrorKind::PermissionDenied, "refused by the DNS filter, or no such name"));
            }
            Ok(_) => return Err(io::Error::new(io::ErrorKind::NotFound, "no such name")),
            // Never quietly fall back to plain DNS when encrypted DNS was asked for.
            Err(e) if mode != DnsMode::Network => return Err(e),
            Err(_) => {
                let sys: Vec<IpAddr> = tokio::net::lookup_host((host, 0)).await?.map(|a| a.ip()).collect();
                let mut v4: Vec<_> = sys.iter().copied().filter(IpAddr::is_ipv4).collect();
                if v4.is_empty() && link.ip6.is_some() {
                    v4 = sys;
                }
                (v4, 60)
            }
        };
        // Only the hosts file may point a name at this computer itself. A website must not be able to.
        ips.retain(|i| !i.is_loopback());
        if ips.is_empty() {
            return Err(io::Error::new(io::ErrorKind::NotFound, "no such name"));
        }
        let mut cache = self.cache.lock();
        if cache.len() > 4000 {
            let now = Instant::now();
            cache.retain(|_, (t, _)| *t > now);
        }
        cache.insert(key, (Instant::now() + Duration::from_secs(ttl.clamp(20, 1800) as u64), ips.clone()));
        Ok(ips)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hosts_file_names() {
        let m = read_hosts("# mine\n127.0.0.1 localhost My.Test\n::1 localhost\n0.0.0.0 ads.example # no ads\nnonsense here\n");
        assert_eq!(m["my.test"], [IpAddr::from([127, 0, 0, 1])]);
        assert_eq!(m["localhost"].len(), 2);
        assert!(m["ads.example"].iter().all(|i| i.is_unspecified()) && m.len() == 3);
    }
    fn reply(code: u8, answers: &[(u16, &[u8])]) -> Vec<u8> {
        let mut m = question(7, "a.example.com", A).unwrap();
        m[2] = 0x81;
        m[3] = 0x80 | code;
        m[7] = answers.len() as u8;
        for (k, d) in answers {
            m.extend([0xC0, 12]);
            m.extend(k.to_be_bytes());
            m.extend([0, 1, 0, 0, 0, 90]);
            m.extend((d.len() as u16).to_be_bytes());
            m.extend(*d);
        }
        m
    }
    #[test]
    fn reads_answers_past_a_cname() {
        let a = parse(&reply(0, &[(5, &[1, b'x', 0]), (A, &[1, 2, 3, 4])]), 7).unwrap();
        assert_eq!(a, Answer { ips: vec!["1.2.3.4".parse().unwrap()], ttl: 90, code: 0 });
    }
    #[test]
    fn ignores_foreign_and_broken_replies() {
        let r = reply(3, &[]);
        assert_eq!(parse(&r, 7).unwrap().code, 3);
        assert_eq!(parse(&r, 8), None, "wrong id");
        let full = reply(0, &[(A, &[1, 2, 3, 4])]);
        for cut in 0..full.len() {
            let _ = parse(&full[..cut], 7); // must never panic
        }
    }
    #[test]
    fn refuses_names_that_do_not_fit() {
        assert!(question(1, "ok.example", A).is_some());
        assert!(question(1, "a..b", A).is_none());
        assert!(question(1, &"x".repeat(64), A).is_none());
        assert!(question(1, &["abcdefgh"; 40].join("."), A).is_none());
    }
}
