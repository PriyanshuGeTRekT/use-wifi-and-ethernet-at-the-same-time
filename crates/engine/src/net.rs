//! Sockets that leave through one chosen link, whatever the routing table prefers.
use crate::links::LinkInfo;
use socket2::{Domain, Protocol, Socket, Type};
use std::{
    io,
    net::{IpAddr, SocketAddr},
    sync::Arc,
    time::Duration,
};
use tokio::net::{TcpSocket, TcpStream, UdpSocket};

fn attach(s: &Socket, link: &LinkInfo, v6: bool) -> io::Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawSocket;
        use windows::Win32::Networking::WinSock::*;
        // IPv4 wants the index in network byte order, IPv6 in host order.
        let (level, opt, idx) = if v6 { (IPPROTO_IPV6.0, IPV6_UNICAST_IF, link.index) } else { (IPPROTO_IP.0, IP_UNICAST_IF, link.index.to_be()) };
        let r = unsafe { setsockopt(SOCKET(s.as_raw_socket() as usize), level, opt, Some(&idx.to_ne_bytes())) };
        if r != 0 {
            return Err(io::Error::last_os_error());
        }
    }
    #[cfg(target_vendor = "apple")]
    {
        let idx = std::num::NonZeroU32::new(link.index);
        if v6 { s.bind_device_by_index_v6(idx)? } else { s.bind_device_by_index_v4(idx)? }
    }
    #[cfg(any(target_os = "linux", target_os = "android"))]
    {
        // Allowed without root since Linux 5.7. On older kernels the source address below has to do.
        let _ = s.bind_device(Some(link.id.as_bytes()));
    }
    let local: SocketAddr = match (v6, link.ip6) {
        (true, Some(a)) => (IpAddr::V6(a), 0).into(),
        (true, None) => return Err(io::Error::new(io::ErrorKind::AddrNotAvailable, "this link has no IPv6")),
        _ => (IpAddr::V4(link.ip), 0).into(),
    };
    s.bind(&local.into())
}

pub async fn connect(link: &LinkInfo, to: SocketAddr, wait: Duration) -> io::Result<TcpStream> {
    let v6 = to.is_ipv6();
    let s = Socket::new(if v6 { Domain::IPV6 } else { Domain::IPV4 }, Type::STREAM, Some(Protocol::TCP))?;
    s.set_nonblocking(true)?;
    s.set_tcp_nodelay(true)?;
    attach(&s, link, v6)?;
    let s = TcpSocket::from_std_stream(s.into());
    tokio::time::timeout(wait, s.connect(to)).await.map_err(|_| io::Error::from(io::ErrorKind::TimedOut))?
}

pub fn udp(link: &LinkInfo, v6: bool) -> io::Result<UdpSocket> {
    let s = Socket::new(if v6 { Domain::IPV6 } else { Domain::IPV4 }, Type::DGRAM, Some(Protocol::UDP))?;
    s.set_nonblocking(true)?;
    attach(&s, link, v6)?;
    UdpSocket::from_std(s.into())
}

/// A program of the system. An AppImage points libraries and settings at its own folder; the system's
/// programs must not see that, or they fail or save to the wrong place.
#[cfg(unix)]
pub(crate) fn host(program: &str) -> std::process::Command {
    let mut c = std::process::Command::new(program);
    if let Some(dir) = std::env::var_os("APPDIR").map(|d| d.to_string_lossy().into_owned()).filter(|d| !d.is_empty()) {
        for (k, v) in std::env::vars() {
            if v.contains(&dir) {
                let rest: Vec<&str> = v.split(':').filter(|p| !p.is_empty() && !p.starts_with(&dir)).collect();
                if rest.is_empty() { c.env_remove(k) } else { c.env(k, rest.join(":")) };
            }
        }
        for k in ["GIO_MODULE_DIR", "GIO_EXTRA_MODULES", "GSETTINGS_BACKEND", "GSETTINGS_SCHEMA_DIR", "LD_LIBRARY_PATH", "PYTHONHOME"] {
            c.env_remove(k);
        }
    }
    c
}

/// Addresses on the local network, which must never be sent out through another link.
pub fn is_local(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(a) => {
            let o = a.octets();
            a.is_loopback() || a.is_private() || a.is_link_local() || a.is_multicast() || a.is_broadcast() || a.is_unspecified()
                || (o[0] == 100 && (64..128).contains(&o[1]))
        }
        IpAddr::V6(a) => match a.to_ipv4_mapped() {
            Some(m) => is_local(IpAddr::V4(m)),
            None => a.is_loopback() || a.is_unspecified() || a.is_multicast() || matches!(a.segments()[0] & 0xffc0, 0xfe80) || matches!(a.segments()[0] & 0xfe00, 0xfc00),
        },
    }
}

/// TLS with the certificate roots Mozilla trusts, built in. Not the system list, so a root that
/// someone added to this computer is noticed instead of silently trusted.
pub fn tls() -> rustls::ClientConfig {
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let roots = rustls::RootCertStore { roots: webpki_roots::TLS_SERVER_ROOTS.to_vec() };
    rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .expect("built-in TLS versions")
        .with_root_certificates(roots)
        .with_no_client_auth()
}

/// An HTTP client whose requests leave through `link`.
pub fn http(link: &LinkInfo) -> reqwest::ClientBuilder {
    let b = reqwest::Client::builder()
        .tls_backend_preconfigured(tls())
        .no_proxy()
        .local_address(IpAddr::V4(link.ip))
        .connect_timeout(Duration::from_secs(8))
        .user_agent(concat!("LaneFuse/", env!("CARGO_PKG_VERSION")));
    #[cfg(not(windows))]
    let b = b.interface(&link.id);
    b
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_addresses() {
        for a in ["127.0.0.1", "192.168.1.4", "10.0.0.1", "172.16.3.3", "169.254.1.1", "100.100.1.1", "::1", "fe80::1", "fd00::1", "::ffff:192.168.0.1"] {
            assert!(is_local(a.parse().unwrap()), "{a}");
        }
        for a in ["1.1.1.1", "100.128.0.1", "172.32.0.1", "2606:4700::1111"] {
            assert!(!is_local(a.parse().unwrap()), "{a}");
        }
    }
}
