//! Which link should a new connection use?
use crate::config::{Mode, Role};

/// What the choice depends on. Kept free of I/O so it can be tested with plain numbers.
#[derive(Clone, Debug)]
pub struct Candidate {
    pub id: String,
    pub role: Role,
    pub up: bool,
    pub capped: bool,
    pub is_default: bool,
    /// Connections that are new or moving data right now.
    pub busy: u32,
    /// What the link can carry, in bytes per second.
    pub capacity: f64,
    pub rtt_ms: Option<f32>,
}

/// Ids to try, best first. `turn` advances once per connection and drives the "even" mode.
pub fn order(mode: Mode, turn: usize, links: &[Candidate]) -> Vec<String> {
    let allowed: Vec<&Candidate> = links.iter().filter(|l| !l.capped).collect();
    // If every probe fails, the probes may be what is blocked. Trying beats giving up.
    let any_up = allowed.iter().any(|l| l.up);
    let live: Vec<&Candidate> = allowed.into_iter().filter(|l| l.up || !any_up).collect();
    let (mut main, mut spare): (Vec<_>, Vec<_>) = live.into_iter().partition(|l| l.role == Role::Always);
    for group in [&mut main, &mut spare] {
        let score = |l: &Candidate| match mode {
            Mode::Fastest => (l.busy as f64 + 1.0) / l.capacity.max(1.0),
            Mode::LowLatency => l.rtt_ms.unwrap_or(9999.0) as f64,
            Mode::Failover => !l.is_default as u8 as f64,
            Mode::Even => 0.0,
        };
        group.sort_by(|a, b| score(a).total_cmp(&score(b)));
        if mode == Mode::Even && !group.is_empty() {
            let n = group.len();
            group.rotate_left(turn % n);
        }
    }
    main.into_iter().chain(spare).map(|l| l.id.clone()).collect()
}

/// "www.shop.example.co.uk" -> "example.co.uk". Good enough to group a site's own hosts.
pub fn site(host: &str) -> String {
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    if host.parse::<std::net::IpAddr>().is_ok() {
        return host;
    }
    let p: Vec<&str> = host.split('.').collect();
    let n = p.len();
    let second = ["co", "com", "net", "org", "gov", "ac", "edu", "gob", "nic", "res", "ne", "or"];
    let take = if n >= 3 && p[n - 1].len() == 2 && second.contains(&p[n - 2]) { 3 } else { 2 };
    p[n.saturating_sub(take)..].join(".")
}

/// Banks, payments and sign-in pages, which may sign you out when your address changes mid-session.
pub fn is_sensitive(host: &str) -> bool {
    let h = host.to_ascii_lowercase();
    let s = site(&h);
    let in_site = ["bank", "paypal", "stripe", "razorpay", "wise.com", "revolut", "paytm", "phonepe", "coinbase", "binance", "kraken", "zerodha", "groww", "irctc"];
    if in_site.iter().any(|w| s.contains(w)) || s.split('.').any(|l| l == "gov" || l == "gob") {
        return true;
    }
    let first = ["login", "signin", "accounts", "account", "auth", "sso", "oauth", "id", "idp", "secure", "pay", "payments", "checkout", "netbanking"];
    h.split('.').next().is_some_and(|l| first.contains(&l)) && h != s
}

#[cfg(test)]
mod tests {
    use super::*;
    fn l(id: &str, busy: u32, cap: f64) -> Candidate {
        Candidate { id: id.into(), role: Role::Always, up: true, capped: false, is_default: id == "eth", busy, capacity: cap, rtt_ms: Some(10.0) }
    }

    #[test]
    fn fastest_shares_by_capacity() {
        // 16 connections over a 700 and a 100 link should land about 14 to 2.
        let (mut e, mut w) = (0, 0);
        for t in 0..16 {
            match order(Mode::Fastest, t, &[l("eth", e, 700.0), l("wifi", w, 100.0)])[0].as_str() {
                "eth" => e += 1,
                _ => w += 1,
            }
        }
        assert_eq!((e, w), (14, 2));
    }
    #[test]
    fn a_dead_or_capped_link_gets_nothing() {
        let (mut a, mut b) = (l("eth", 0, 700.0), l("wifi", 0, 100.0));
        a.up = false;
        assert_eq!(order(Mode::Fastest, 0, &[a.clone(), b.clone()]), ["wifi"]);
        b.up = false;
        assert_eq!(order(Mode::Fastest, 0, &[a.clone(), b.clone()]), ["eth", "wifi"], "all probes failing: still try");
        a.capped = true;
        assert_eq!(order(Mode::Fastest, 0, &[a, b]), ["wifi"], "a cap is never ignored");
    }
    #[test]
    fn backup_links_come_last_in_every_mode() {
        let mut phone = l("phone", 0, 9000.0);
        phone.role = Role::Backup;
        phone.rtt_ms = Some(1.0);
        for m in [Mode::Fastest, Mode::Even, Mode::LowLatency, Mode::Failover] {
            for t in 0..3 {
                assert_eq!(order(m, t, &[phone.clone(), l("eth", 5, 10.0)]), ["eth", "phone"], "{m:?}");
            }
        }
    }
    #[test]
    fn other_modes() {
        let (e, mut w) = (l("eth", 9, 1.0), l("wifi", 0, 900.0));
        assert_eq!(order(Mode::Failover, 0, &[w.clone(), e.clone()])[0], "eth");
        assert_eq!(order(Mode::Even, 0, &[e.clone(), w.clone()])[0], "eth");
        assert_eq!(order(Mode::Even, 1, &[e.clone(), w.clone()])[0], "wifi");
        w.rtt_ms = Some(3.0);
        assert_eq!(order(Mode::LowLatency, 0, &[e, w])[0], "wifi");
    }
    #[test]
    fn sites_and_sign_ins() {
        assert_eq!(site("a.b.example.com"), "example.com");
        assert_eq!(site("www.example.co.uk"), "example.co.uk");
        assert_eq!(site("localhost"), "localhost");
        assert_eq!(site("1.2.3.4"), "1.2.3.4");
        for h in ["netbanking.hdfcbank.com", "www.paypal.com", "accounts.google.com", "login.microsoftonline.com", "www.incometax.gov.in", "onlinesbi.bank.in"] {
            assert!(is_sensitive(h), "{h}");
        }
        for h in ["www.youtube.com", "cdn.steamcontent.com", "speed.cloudflare.com", "id.com", "video.example.com"] {
            assert!(!is_sensitive(h), "{h}");
        }
    }
}
