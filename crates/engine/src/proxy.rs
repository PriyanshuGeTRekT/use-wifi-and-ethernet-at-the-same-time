//! The local entry point: one port that speaks SOCKS5, SOCKS4a and HTTP proxy. Only this computer can reach it.
use crate::{
    apps::App,
    engine::{now_ms, Conn, Engine, LinkState, Refused, BLOCKED, CLOSED, FAILED},
    net, sysproxy,
};
use std::{
    collections::HashMap,
    io,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
    sync::{atomic::AtomicU64, atomic::Ordering::Relaxed, Arc},
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    net::{TcpListener, TcpStream, UdpSocket},
};
use tokio_util::sync::CancellationToken;

fn bad(s: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, s.to_string())
}

impl Engine {
    /// Opens the local port and, if asked to, points the system proxy at it.
    pub async fn fuse_on(self: &Arc<Self>) -> anyhow::Result<u16> {
        let _turn = self.switching.lock().await;
        if self.running.lock().is_some() {
            return Ok(self.bound.load(Relaxed) as u16);
        }
        let e = self.clone();
        let _ = tokio::task::spawn_blocking(move || e.refresh_walls()).await;
        let cfg = self.config();
        let mut tries = 0;
        let l = loop {
            match TcpListener::bind((Ipv4Addr::LOCALHOST, cfg.port)).await {
                Ok(l) => break l,
                // Right after switching off, our own old port may need a moment to close.
                Err(_) if tries < 10 => {
                    tries += 1;
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
                // Something else has the usual port. Any free one will do.
                Err(_) => break TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?,
            }
        };
        let port = l.local_addr()?.port();
        let stop = CancellationToken::new();
        *self.running.lock() = Some(stop.clone());
        self.bound.store(port as u32, Relaxed);
        self.since.store(now_ms(), Relaxed);
        let e = self.clone();
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = stop.cancelled() => break,
                    r = l.accept() => match r {
                        Ok((s, from)) => {
                            let e = e.clone();
                            tokio::spawn(async move { let _ = e.serve(s, from).await; });
                        }
                        Err(_) => tokio::time::sleep(Duration::from_millis(50)).await,
                    }
                }
            }
        });
        if cfg.system_proxy {
            // Where LaneFuse can't set the proxy, the port still works for programs that are pointed at it.
            match tokio::task::spawn_blocking(move || if sysproxy::available() { sysproxy::enable(port).map(|_| true) } else { Ok(false) }).await? {
                Ok(set) => self.proxy_on.store(set, Relaxed),
                Err(e) => {
                    self.close_port();
                    return Err(e);
                }
            }
        }
        tokio::spawn(self.clone().learn());
        Ok(port)
    }

    /// Puts the system proxy back first, so nothing is ever pointed at a closed port.
    /// Connections that are still busy may finish.
    pub async fn fuse_off(self: &Arc<Self>) {
        let _turn = self.switching.lock().await;
        let e = self.clone();
        let _ = tokio::task::spawn_blocking(move || e.let_go()).await;
        self.close_port();
    }
    /// Puts the system proxy back if this LaneFuse set it. For the moment the program ends.
    pub fn let_go(&self) {
        if self.proxy_on.swap(false, Relaxed) {
            for _ in 0..3 {
                if sysproxy::restore_of(self.bound.load(Relaxed) as u16).is_ok() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(300));
            }
        }
    }
    fn close_port(&self) {
        if let Some(s) = self.running.lock().take() {
            s.cancel();
        }
        self.since.store(0, Relaxed);
        self.bound.store(0, Relaxed);
    }

    async fn serve(self: Arc<Self>, s: TcpStream, from: SocketAddr) -> io::Result<()> {
        s.set_nodelay(true)?;
        let e = self.clone();
        let app = tokio::task::spawn_blocking(move || e.owner_of(from)).await.unwrap_or_default();
        let hello = tokio::time::timeout(Duration::from_secs(30), async {
            let mut first = [0u8; 1];
            s.peek(&mut first).await.map(|n| (n, first[0]))
        });
        match hello.await.map_err(|_| io::Error::from(io::ErrorKind::TimedOut))?? {
            (0, _) => Ok(()),
            (_, 5) => self.socks5(s, app).await,
            (_, 4) => self.socks4(s, app).await,
            _ => self.http(s, app).await,
        }
    }

    // ------------------------------------------------------------------ SOCKS

    async fn socks5(&self, mut s: TcpStream, app: App) -> io::Result<()> {
        let mut h = [0u8; 2];
        s.read_exact(&mut h).await?;
        let mut methods = vec![0u8; h[1] as usize];
        s.read_exact(&mut methods).await?;
        if !methods.contains(&0) {
            return s.write_all(&[5, 0xFF]).await;
        }
        s.write_all(&[5, 0]).await?;
        let mut r = [0u8; 3];
        s.read_exact(&mut r).await?;
        let (host, port) = read_address(&mut s).await?;
        let reply = |code: u8| [5, code, 0, 1, 0, 0, 0, 0, 0, 0];
        match r[1] {
            1 => {
                let (up, conn, link) = match self.open(app, &host, port).await {
                    Ok(x) => x,
                    Err(e) => return s.write_all(&reply(if matches!(e, Refused::Blocked) { 2 } else { 4 })).await,
                };
                if let Err(e) = s.write_all(&reply(0)).await {
                    self.finish(&conn, CLOSED);
                    return Err(e);
                }
                self.relay(s, up, conn, link).await;
                Ok(())
            }
            3 => self.udp(s, app).await,
            _ => s.write_all(&reply(7)).await,
        }
    }

    async fn socks4(&self, mut s: TcpStream, app: App) -> io::Result<()> {
        let mut h = [0u8; 8];
        s.read_exact(&mut h).await?;
        read_until_zero(&mut s).await?; // user id, not used
        let port = u16::from_be_bytes([h[2], h[3]]);
        let host = if h[4..7] == [0, 0, 0] && h[7] != 0 {
            String::from_utf8(read_until_zero(&mut s).await?).map_err(|_| bad("host name"))?
        } else {
            Ipv4Addr::new(h[4], h[5], h[6], h[7]).to_string()
        };
        if h[1] != 1 {
            return s.write_all(&[0, 91, 0, 0, 0, 0, 0, 0]).await;
        }
        match self.open(app, &host, port).await {
            Ok((up, conn, link)) => {
                if let Err(e) = s.write_all(&[0, 90, 0, 0, 0, 0, 0, 0]).await {
                    self.finish(&conn, CLOSED);
                    return Err(e);
                }
                self.relay(s, up, conn, link).await;
                Ok(())
            }
            Err(_) => s.write_all(&[0, 91, 0, 0, 0, 0, 0, 0]).await,
        }
    }

    // ------------------------------------------------------------------ HTTP proxy

    async fn http(&self, mut s: TcpStream, app: App) -> io::Result<()> {
        let mut head = Vec::with_capacity(1024);
        let end = loop {
            let mut buf = [0u8; 4096];
            let n = tokio::time::timeout(Duration::from_secs(30), s.read(&mut buf)).await.map_err(|_| io::Error::from(io::ErrorKind::TimedOut))??;
            if n == 0 {
                return Ok(());
            }
            head.extend(&buf[..n]);
            if let Some(p) = head.windows(4).position(|w| w == b"\r\n\r\n") {
                break p + 4;
            }
            if head.len() > 64 * 1024 {
                return s.write_all(b"HTTP/1.1 431 Request Header Fields Too Large\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await;
            }
        };
        let rest = head.split_off(end);
        let Some(req) = parse_head(&head) else {
            // A web page poking at the port, or someone opening it in a browser. There is nothing here for them.
            return s.write_all(b"HTTP/1.1 400 Bad Request\r\nContent-Type: text/plain\r\nContent-Length: 31\r\nConnection: close\r\n\r\nThis is LaneFuse's local proxy.").await;
        };
        let (mut up, conn, link) = match self.open(app, &req.host, req.port).await {
            Ok(x) => x,
            Err(e) => {
                let (line, body) = match e {
                    Refused::Blocked => ("403 Forbidden", "Blocked by a rule in LaneFuse.".to_string()),
                    Refused::Failed(e) => ("502 Bad Gateway", format!("LaneFuse could not reach this site: {e}")),
                };
                let r = format!("HTTP/1.1 {line}\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
                return s.write_all(r.as_bytes()).await;
            }
        };
        let first = match req.forward {
            None => s.write_all(b"HTTP/1.1 200 Connection established\r\n\r\n").await.map(|_| rest),
            Some(mut h) => {
                h.extend(rest);
                Ok(h)
            }
        };
        let sent = match first {
            Ok(f) if !f.is_empty() => up.write_all(&f).await.map(|_| f.len()),
            Ok(_) => Ok(0),
            Err(e) => Err(e),
        };
        match sent {
            Ok(n) => {
                conn.tx.fetch_add(n as u64, Relaxed);
                self.relay(s, up, conn, link).await;
                Ok(())
            }
            Err(e) => {
                self.finish(&conn, FAILED);
                Err(e)
            }
        }
    }

    // ------------------------------------------------------------------ moving bytes

    async fn open(&self, app: App, host: &str, port: u16) -> Result<(TcpStream, Arc<Conn>, Option<Arc<LinkState>>), Refused> {
        if port == self.bound.load(Relaxed) as u16 && host.parse::<IpAddr>().map(|i| i.is_loopback()).unwrap_or(host == "localhost") {
            return Err(Refused::Failed(bad("that is this proxy itself")));
        }
        let (conn, order) = self.admit(app, host, port, false)?;
        // Printers, routers and other machines on the local network are not on "the internet":
        // the system knows best which adapter reaches them.
        if near(host) {
            conn.link.lock().clear();
            let r = tokio::time::timeout(Duration::from_secs(8), TcpStream::connect((host, port))).await;
            return match r.unwrap_or_else(|_| Err(io::ErrorKind::TimedOut.into())) {
                Ok(s) => Ok((s, conn, None)),
                Err(e) => {
                    self.finish(&conn, FAILED);
                    Err(e.into())
                }
            };
        }
        let r = tokio::select! {
            r = self.dial(&conn, &order) => r,
            _ = conn.stop.cancelled() => Err(io::ErrorKind::ConnectionAborted.into()),
        };
        match r {
            Ok((s, l)) => Ok((s, conn, l)),
            Err(e) if e.kind() == io::ErrorKind::PermissionDenied => {
                self.finish(&conn, BLOCKED);
                Err(Refused::Blocked)
            }
            Err(e) => {
                self.finish(&conn, FAILED);
                Err(e.into())
            }
        }
    }

    async fn relay(&self, client: TcpStream, up: TcpStream, conn: Arc<Conn>, link: Option<Arc<LinkState>>) {
        let alive = link.as_ref().map(|l| self.alive(l)).unwrap_or_default();
        let none = AtomicU64::new(0);
        let (rx, tx) = link.as_ref().map(|l| (&l.rx, &l.tx)).unwrap_or((&none, &none));
        let (cr, cw) = client.into_split();
        let (ur, uw) = up.into_split();
        let sending = copy(cr, uw, [&conn.tx, tx]);
        let receiving = copy(ur, cw, [&conn.rx, rx]);
        tokio::pin!(sending, receiving);
        let (mut sent, mut received) = (false, false);
        let (mut quiet, mut was) = (0, 0);
        let mut minute = tokio::time::interval(Duration::from_secs(60));
        minute.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay); // or a long connection would count them all at once
        while !(sent && received) {
            tokio::select! {
                r = &mut sending, if !sent => { sent = true; if r.is_err() { break } }
                r = &mut receiving, if !received => { received = true; if r.is_err() { break } }
                _ = conn.stop.cancelled() => break,
                _ = alive.cancelled() => break,
                // Once one side is finished the other normally follows; don't keep a forgotten half open forever.
                _ = minute.tick(), if sent || received => {
                    let now = conn.rx.load(Relaxed) + conn.tx.load(Relaxed);
                    quiet = if now == was { quiet + 1 } else { 0 };
                    was = now;
                    if quiet >= 10 { break }
                }
            }
        }
        self.finish(&conn, CLOSED);
    }

    // ------------------------------------------------------------------ UDP (calls, games, QUIC)

    async fn udp(&self, mut control: TcpStream, app: App) -> io::Result<()> {
        let local = Arc::new(UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await?);
        let port = local.local_addr()?.port().to_be_bytes();
        control.write_all(&[5, 0, 0, 1, 127, 0, 0, 1, port[0], port[1]]).await?;
        // A destination that failed is left alone for a moment instead of being asked with every packet.
        let mut flows: HashMap<(String, u16), Result<Flow, Instant>> = HashMap::new();
        let mut sweep = tokio::time::interval(Duration::from_secs(20));
        let ended = CancellationToken::new();
        let mut buf = vec![0u8; 65_536];
        let mut ctl = [0u8; 16];
        loop {
            let (n, from) = tokio::select! {
                r = control.read(&mut ctl) => match r { Ok(0) | Err(_) => break, Ok(_) => continue },
                // Windows reports "port unreachable" from an earlier packet here. It is not the end.
                r = local.recv_from(&mut buf) => match r { Ok(x) => x, Err(_) => continue },
                _ = sweep.tick() => {
                    flows.retain(|_, f| match f {
                        Ok((_, _, c)) if c.stop.is_cancelled() => { self.finish(c, CLOSED); false }
                        Ok(_) => true,
                        Err(until) => *until > Instant::now(),
                    });
                    continue;
                }
            };
            // Fragments (third byte) are not supported, as in most SOCKS servers.
            if n < 10 || buf[2] != 0 {
                continue;
            }
            let Some((host, port, at)) = address(&buf[3..n]) else { continue };
            let key = (host, port);
            let ended_one = matches!(flows.get(&key), Some(Ok((_, _, c))) if c.stop.is_cancelled());
            if ended_one {
                if let Some(Ok((_, _, c))) = flows.remove(&key) {
                    self.finish(&c, CLOSED);
                }
            }
            if flows.get(&key).is_none_or(|f| matches!(f, Err(until) if *until < Instant::now())) {
                if flows.len() > 512 {
                    for (_, _, c) in flows.drain().filter_map(|(_, f)| f.ok()) {
                        c.stop.cancel();
                        self.finish(&c, CLOSED);
                    }
                }
                let flow = self.udp_flow(&app, &key.0, key.1, &local, from, &ended).await;
                flows.insert(key.clone(), flow.ok_or_else(|| Instant::now() + Duration::from_secs(5)));
            }
            if let Some(Ok((s, to, c))) = flows.get(&key) {
                if let Ok(sent) = s.send_to(&buf[3 + at..n], *to).await {
                    c.tx.fetch_add(sent as u64, Relaxed);
                    if let Some(l) = self.link(&c.link.lock()) {
                        l.tx.fetch_add(sent as u64, Relaxed);
                    }
                }
            }
        }
        ended.cancel();
        for (_, _, c) in flows.into_values().filter_map(Result::ok) {
            self.finish(&c, CLOSED);
        }
        Ok(())
    }

    async fn udp_flow(&self, app: &App, host: &str, port: u16, local: &Arc<UdpSocket>, client: SocketAddr, ended: &CancellationToken) -> Option<Flow> {
        let (conn, order) = self.admit(app.clone(), host, port, true).ok()?;
        let mode = self.config().dns;
        for id in &order {
            let Some(link) = self.link(id) else { continue };
            let info = link.info();
            let Ok(ips) = self.resolver.resolve(&info, mode, host).await else { continue };
            let Some(ip) = ips.into_iter().find(|i| i.is_ipv4() || info.ip6.is_some() || net::is_local(*i)) else { continue };
            // The system knows best which adapter reaches the local network.
            let near = net::is_local(ip);
            let any: SocketAddr = if ip.is_ipv6() { (Ipv6Addr::UNSPECIFIED, 0).into() } else { (Ipv4Addr::UNSPECIFIED, 0).into() };
            let Ok(s) = (if near { UdpSocket::bind(any).await } else { net::udp(&info, ip.is_ipv6()) }) else { continue };
            let s = Arc::new(s);
            *conn.link.lock() = if near { String::new() } else { id.clone() };
            *conn.ip.lock() = Some(ip);
            let (r, local, c, ended, alive) = (s.clone(), local.clone(), conn.clone(), ended.clone(), if near { CancellationToken::new() } else { self.alive(&link) });
            tokio::spawn(async move {
                let mut buf = vec![0u8; 65_536 + 32];
                loop {
                    let got = tokio::select! {
                        g = tokio::time::timeout(Duration::from_secs(180), r.recv_from(&mut buf[32..])) => g,
                        _ = ended.cancelled() => break,
                        _ = c.stop.cancelled() => break,
                        _ = alive.cancelled() => break,
                    };
                    let (n, from) = match got {
                        Ok(Ok(x)) => x,
                        Ok(Err(_)) => continue,
                        Err(_) => break,
                    };
                    c.rx.fetch_add(n as u64, Relaxed);
                    if !near {
                        link.rx.fetch_add(n as u64, Relaxed);
                    }
                    let h = udp_header(from);
                    let at = 32 - h.len();
                    buf[at..32].copy_from_slice(&h);
                    let _ = local.send_to(&buf[at..32 + n], client).await;
                }
                c.stop.cancel();
            });
            return Some((s, SocketAddr::new(ip, port), conn));
        }
        self.finish(&conn, FAILED);
        None
    }
}

/// One UDP destination: our socket, its address and the entry in the list of connections.
type Flow = (Arc<UdpSocket>, SocketAddr, Arc<Conn>);

/// Names and addresses of the local network.
fn near(host: &str) -> bool {
    match host.parse::<IpAddr>() {
        Ok(ip) => net::is_local(ip),
        Err(_) => !host.contains('.') || [".local", ".lan", ".home", ".internal", ".home.arpa"].iter().any(|s| host.ends_with(s)),
    }
}

async fn copy<R: AsyncRead + Unpin, W: AsyncWrite + Unpin>(mut r: R, mut w: W, count: [&AtomicU64; 2]) -> io::Result<()> {
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = r.read(&mut buf).await?;
        if n == 0 {
            return w.shutdown().await;
        }
        w.write_all(&buf[..n]).await?;
        count[0].fetch_add(n as u64, Relaxed);
        count[1].fetch_add(n as u64, Relaxed);
    }
}

async fn read_until_zero(s: &mut TcpStream) -> io::Result<Vec<u8>> {
    let mut out = vec![];
    loop {
        match s.read_u8().await? {
            0 => return Ok(out),
            _ if out.len() > 255 => return Err(bad("too long")),
            b => out.push(b),
        }
    }
}

async fn read_address(s: &mut TcpStream) -> io::Result<(String, u16)> {
    let host = match s.read_u8().await? {
        1 => {
            let mut a = [0u8; 4];
            s.read_exact(&mut a).await?;
            IpAddr::from(a).to_string()
        }
        4 => {
            let mut a = [0u8; 16];
            s.read_exact(&mut a).await?;
            IpAddr::from(a).to_string()
        }
        3 => {
            let mut a = vec![0u8; s.read_u8().await? as usize];
            s.read_exact(&mut a).await?;
            String::from_utf8(a).map_err(|_| bad("host name"))?
        }
        _ => return Err(bad("address type")),
    };
    Ok((host, s.read_u16().await?))
}

/// The same address format, inside a UDP packet. Also says where the payload starts.
fn address(b: &[u8]) -> Option<(String, u16, usize)> {
    let (host, at) = match *b.first()? {
        1 => (IpAddr::from(<[u8; 4]>::try_from(b.get(1..5)?).ok()?).to_string(), 5),
        4 => (IpAddr::from(<[u8; 16]>::try_from(b.get(1..17)?).ok()?).to_string(), 17),
        3 => {
            let n = *b.get(1)? as usize;
            (String::from_utf8(b.get(2..2 + n)?.to_vec()).ok()?, 2 + n)
        }
        _ => return None,
    };
    Some((host, u16::from_be_bytes([*b.get(at)?, *b.get(at + 1)?]), at + 2))
}

fn udp_header(from: SocketAddr) -> Vec<u8> {
    let mut h = vec![0, 0, 0];
    match from.ip() {
        IpAddr::V4(a) => {
            h.push(1);
            h.extend(a.octets());
        }
        IpAddr::V6(a) => {
            h.push(4);
            h.extend(a.octets());
        }
    }
    h.extend(from.port().to_be_bytes());
    h
}

#[derive(Debug, PartialEq)]
struct Request {
    host: String,
    port: u16,
    /// The request to send on, or `None` for CONNECT, which is a plain tunnel.
    forward: Option<Vec<u8>>,
}

fn split_host(a: &str, default: u16) -> Option<(String, u16)> {
    if let Some(r) = a.strip_prefix('[') {
        let (h, p) = r.split_once(']')?;
        let port = if p.is_empty() { default } else { p.strip_prefix(':')?.parse().ok()? };
        return Some((h.to_string(), port));
    }
    match a.rsplit_once(':') {
        Some((h, p)) if !h.is_empty() => Some((h.to_string(), p.parse().ok()?)),
        Some(_) => None,
        None if a.is_empty() => None,
        None => Some((a.to_string(), default)),
    }
}

/// Reads a proxy request. Ordinary web requests ("GET /path") are not proxy requests and give `None`.
fn parse_head(head: &[u8]) -> Option<Request> {
    let text = std::str::from_utf8(head).ok()?;
    let mut lines = text.split("\r\n");
    let mut first = lines.next()?.split(' ');
    let (method, target, version) = (first.next()?, first.next()?, first.next()?);
    if method == "CONNECT" {
        let (host, port) = split_host(target, 443)?;
        return Some(Request { host, port, forward: None });
    }
    let url = target.strip_prefix("http://")?;
    let cut = url.find(['/', '?']).unwrap_or(url.len());
    let (authority, path) = url.split_at(cut);
    let (host, port) = split_host(authority.rsplit('@').next()?, 80)?;
    let slash = if path.starts_with('/') { "" } else { "/" };
    let mut out = format!("{method} {slash}{path} {version}\r\n");
    let upgrade = text.to_ascii_lowercase().contains("\r\nupgrade:");
    for l in lines.filter(|l| !l.is_empty()) {
        let name = l.split(':').next().unwrap_or("").to_ascii_lowercase();
        if name.starts_with("proxy-") || (name == "connection" && !upgrade) || name == "keep-alive" {
            continue;
        }
        out += l;
        out += "\r\n";
    }
    // One request per connection keeps every request visible to the rules.
    out += if upgrade { "\r\n" } else { "Connection: close\r\n\r\n" };
    Some(Request { host, port, forward: Some(out.into_bytes()) })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn connect_requests() {
        let r = parse_head(b"CONNECT example.com:8443 HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
        assert_eq!((r.host.as_str(), r.port, r.forward), ("example.com", 8443, None));
        let r = parse_head(b"CONNECT [2606:4700::1111]:443 HTTP/1.1\r\n\r\n").unwrap();
        assert_eq!((r.host.as_str(), r.port), ("2606:4700::1111", 443));
    }
    #[test]
    fn plain_http_is_rewritten() {
        let r = parse_head(b"GET http://a.example:81/x?y=1 HTTP/1.1\r\nHost: a.example:81\r\nProxy-Connection: keep-alive\r\nConnection: keep-alive\r\nAccept: */*\r\n\r\n").unwrap();
        assert_eq!((r.host.as_str(), r.port), ("a.example", 81));
        assert_eq!(String::from_utf8(r.forward.unwrap()).unwrap(), "GET /x?y=1 HTTP/1.1\r\nHost: a.example:81\r\nAccept: */*\r\nConnection: close\r\n\r\n");
        let r = parse_head(b"GET http://a.example HTTP/1.1\r\n\r\n").unwrap();
        assert!(r.forward.unwrap().starts_with(b"GET / HTTP/1.1\r\n"));
    }
    #[test]
    fn web_pages_cannot_use_the_port() {
        assert_eq!(parse_head(b"GET / HTTP/1.1\r\nHost: 127.0.0.1:7799\r\n\r\n"), None);
        assert_eq!(parse_head(b"POST /x HTTP/1.1\r\n\r\n"), None);
        assert_eq!(parse_head(b"\xff\xfe\r\n\r\n"), None);
    }
    #[test]
    fn udp_addresses() {
        assert_eq!(address(&[1, 1, 2, 3, 4, 0, 53, 9]), Some(("1.2.3.4".into(), 53, 7)));
        assert_eq!(address(&[3, 2, b'a', b'b', 1, 0]), Some(("ab".into(), 256, 6)));
        assert_eq!(address(&[3, 200, b'a']), None);
        assert_eq!(address(&[]), None);
        let h = udp_header("9.8.7.6:80".parse().unwrap());
        assert_eq!(address(&h[3..]), Some(("9.8.7.6".into(), 80, 7)));
    }
}
