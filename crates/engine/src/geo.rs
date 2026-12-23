//! Country and provider of an address, from a table inside the program. Nothing is looked up online.
//! `tools/make_geo.mjs` builds the table and documents its layout.
use std::{io::Read, net::IpAddr, sync::OnceLock};

struct Table<K> {
    starts: Vec<K>,
    values: Vec<u32>,
}
struct Geo {
    names: Vec<String>,
    country4: Table<u32>,
    country6: Table<u64>,
    org4: Table<u32>,
    org6: Table<u64>,
}

struct Cursor<'a>(&'a [u8], usize);
impl Cursor<'_> {
    fn num(&mut self) -> u64 {
        let (mut v, mut shift) = (0u64, 0);
        loop {
            let b = self.0[self.1];
            self.1 += 1;
            v |= ((b & 127) as u64) << shift;
            if b < 128 {
                return v;
            }
            shift += 7;
        }
    }
    fn table<K>(&mut self, key: impl Fn(u64) -> K) -> Table<K> {
        let n = self.num() as usize;
        let (mut starts, mut values, mut at) = (Vec::with_capacity(n), Vec::with_capacity(n), 0);
        for _ in 0..n {
            at += self.num();
            starts.push(key(at));
            values.push(self.num() as u32);
        }
        Table { starts, values }
    }
}
impl<K: Ord> Table<K> {
    fn find(&self, k: K) -> u32 {
        match self.starts.partition_point(|s| *s <= k) {
            0 => 0,
            i => self.values[i - 1],
        }
    }
}

fn geo() -> &'static Geo {
    static G: OnceLock<Geo> = OnceLock::new();
    G.get_or_init(|| {
        let mut raw = Vec::new();
        flate2::read::DeflateDecoder::new(&include_bytes!("../data/geo.bin")[..]).read_to_end(&mut raw).expect("built-in table");
        let mut c = Cursor(&raw, 0);
        let names = (0..c.num())
            .map(|_| {
                let n = c.0[c.1] as usize;
                let s = String::from_utf8_lossy(&c.0[c.1 + 1..c.1 + 1 + n]).into_owned();
                c.1 += 1 + n;
                s
            })
            .collect();
        Geo { names, country4: c.table(|k| k as u32), country6: c.table(|k| k), org4: c.table(|k| k as u32), org6: c.table(|k| k) }
    })
}

fn find(ip: IpAddr, v4: impl Fn(u32) -> u32, v6: impl Fn(u64) -> u32) -> u32 {
    if crate::net::is_local(ip) {
        return 0;
    }
    match ip {
        IpAddr::V4(a) => v4(a.into()),
        IpAddr::V6(a) => match a.to_ipv4_mapped() {
            Some(m) => v4(m.into()),
            None => v6((u128::from(a) >> 80) as u64),
        },
    }
}

/// Two-letter country code, or an empty string.
pub fn country(ip: IpAddr) -> String {
    let g = geo();
    match find(ip, |k| g.country4.find(k), |k| g.country6.find(k)) {
        0 => String::new(),
        n => [(n - 1) / 26, (n - 1) % 26].map(|c| (b'A' + c as u8) as char).iter().collect(),
    }
}

/// Who runs the network this address belongs to, for example "Cloudflare".
pub fn org(ip: IpAddr) -> String {
    let g = geo();
    match find(ip, |k| g.org4.find(k), |k| g.org6.find(k)) {
        0 => String::new(),
        n => g.names[n as usize - 1].clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn known_addresses() {
        let at = |s: &str| (country(s.parse().unwrap()), org(s.parse().unwrap()));
        assert_eq!(at("8.8.8.8"), ("US".into(), "Google".into()));
        assert_eq!(at("1.1.1.1").1, "Cloudflare");
        assert_eq!(at("2606:4700:4700::1111").1, "Cloudflare");
        assert_eq!(at("::ffff:8.8.8.8").1, "Google");
        assert_eq!(at("192.168.1.1"), (String::new(), String::new()));
        assert_eq!(at("0.0.0.1").0, "");
        let _ = at("255.255.255.254");
    }
}
