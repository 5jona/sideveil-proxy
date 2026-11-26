//! Direct `SO_MARK`-bypassed UDP/TCP DNS resolver for [`super::BypassRelay`].
//!
//! Resolves subscription hostnames directly against public IPv4 resolvers using sockets marked
//! with `MIHOMO_BYPASS_MARK` (`0x00200000`) and filters out Fake-IP ranges (`198.18.0.0/15` and
//! `fc00::/18`) so direct fallback never dials a Fake-IP blackhole.

use std::io;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::atomic::{AtomicU16, Ordering};
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpSocket, UdpSocket};

#[cfg(any(target_os = "linux", target_os = "android"))]
use super::apply_bypass_mark_fd;
use super::dns_wire::{QTYPE_A, QTYPE_AAAA, build_dns_query, is_truncated, parse_dns_response};

const DIRECT_DNS_SERVERS: &[SocketAddr] = &[
    SocketAddr::new(IpAddr::V4(Ipv4Addr::new(223, 5, 5, 5)), 53),
    SocketAddr::new(IpAddr::V4(Ipv4Addr::new(119, 29, 29, 29)), 53),
];
const DNS_QUERY_TIMEOUT: Duration = Duration::from_secs(2);

static NEXT_TXID: AtomicU16 = AtomicU16::new(0x4156);

/// Returns `true` when `ip` falls inside Mihomo's IPv4 (`198.18.0.0/15`) or IPv6 (`fc00::/18`) Fake-IP pool.
pub(super) const fn is_fake_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let [a, b, _, _] = v4.octets();
            a == 198 && (b & 0xfe) == 18
        }
        IpAddr::V6(v6) => {
            let segs = v6.segments();
            segs[0] == 0xfc00 && (segs[1] & 0xc000) == 0
        }
    }
}

/// Resolves `authority` (`host:port` or `[ipv6]:port`) to real non-Fake-IP socket addresses
/// using direct `SO_MARK`-marked UDP/TCP DNS queries.
pub(super) async fn resolve_marked(authority: &str) -> io::Result<Vec<SocketAddr>> {
    resolve_marked_with_servers(authority, DIRECT_DNS_SERVERS).await
}

pub(super) async fn resolve_marked_with_servers(
    authority: &str,
    servers: &[SocketAddr],
) -> io::Result<Vec<SocketAddr>> {
    let (host, port) = split_authority(authority)?;
    if let Ok(ip) = host.parse::<IpAddr>() {
        if is_fake_ip(ip) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "refusing direct dial to Fake-IP literal",
            ));
        }
        return Ok(vec![SocketAddr::new(ip, port)]);
    }
    if host.eq_ignore_ascii_case("localhost") {
        return Ok(vec![
            SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port),
            SocketAddr::new(IpAddr::V6(Ipv6Addr::LOCALHOST), port),
        ]);
    }

    let mut addrs = Vec::new();
    for &server in servers {
        let (a_res, aaaa_res) = tokio::join!(
            query_server_marked(server, host, QTYPE_A),
            query_server_marked(server, host, QTYPE_AAAA),
        );
        for ips in [a_res, aaaa_res].into_iter().flatten() {
            for ip in ips {
                if !is_fake_ip(ip) {
                    let sa = SocketAddr::new(ip, port);
                    if !addrs.contains(&sa) {
                        addrs.push(sa);
                    }
                }
            }
        }
        if !addrs.is_empty() {
            return Ok(addrs);
        }
    }

    Err(io::Error::new(
        io::ErrorKind::AddrNotAvailable,
        "direct marked DNS lookup returned no valid addresses",
    ))
}

fn split_authority(authority: &str) -> io::Result<(&str, u16)> {
    let trimmed = authority.trim();
    if let Some(rest) = trimmed.strip_prefix('[') {
        let (host, port_str) = rest
            .split_once("]:")
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "invalid IPv6 authority"))?;
        let port = port_str
            .parse::<u16>()
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "invalid port"))?;
        return Ok((host, port));
    }
    let (host, port_str) = trimmed
        .rsplit_once(':')
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "missing port in authority"))?;
    if host.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "empty host in authority",
        ));
    }
    let port = port_str
        .parse::<u16>()
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "invalid port"))?;
    Ok((host, port))
}

async fn query_server_marked(
    server: SocketAddr,
    host: &str,
    qtype: u16,
) -> io::Result<Vec<IpAddr>> {
    let txid = NEXT_TXID.fetch_add(1, Ordering::Relaxed);
    let query = build_dns_query(txid, host, qtype)?;
    match query_udp_marked(server, &query).await {
        Ok(resp) if !is_truncated(&resp) => parse_dns_response(&resp, txid, qtype),
        _ => {
            let resp = query_tcp_marked(server, &query).await?;
            parse_dns_response(&resp, txid, qtype)
        }
    }
}

async fn query_udp_marked(server: SocketAddr, query: &[u8]) -> io::Result<Vec<u8>> {
    let bind_addr = if server.is_ipv4() {
        "0.0.0.0:0"
    } else {
        "[::]:0"
    };
    let sock = UdpSocket::bind(bind_addr).await?;
    #[cfg(any(target_os = "linux", target_os = "android"))]
    {
        use std::os::fd::AsRawFd;
        apply_bypass_mark_fd(sock.as_raw_fd());
    }
    sock.connect(server).await?;
    sock.send(query).await?;
    let mut buf = vec![0u8; 1500];
    let n = tokio::time::timeout(DNS_QUERY_TIMEOUT, sock.recv(&mut buf))
        .await
        .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "UDP DNS timed out"))??;
    buf.truncate(n);
    Ok(buf)
}

async fn query_tcp_marked(server: SocketAddr, query: &[u8]) -> io::Result<Vec<u8>> {
    let socket = if server.is_ipv4() {
        TcpSocket::new_v4()?
    } else {
        TcpSocket::new_v6()?
    };
    #[cfg(any(target_os = "linux", target_os = "android"))]
    {
        use std::os::fd::AsRawFd;
        apply_bypass_mark_fd(socket.as_raw_fd());
    }
    let mut stream = tokio::time::timeout(DNS_QUERY_TIMEOUT, socket.connect(server))
        .await
        .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "TCP DNS connect timed out"))??;
    let len = u16::try_from(query.len())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "DNS query too large"))?;
    stream.write_all(&len.to_be_bytes()).await?;
    stream.write_all(query).await?;

    let mut len_buf = [0u8; 2];
    tokio::time::timeout(DNS_QUERY_TIMEOUT, stream.read_exact(&mut len_buf))
        .await
        .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "TCP DNS read timed out"))??;
    let resp_len = usize::from(u16::from_be_bytes(len_buf));
    if resp_len < 12 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "DNS response shorter than header",
        ));
    }
    let mut resp = vec![0u8; resp_len];
    tokio::time::timeout(DNS_QUERY_TIMEOUT, stream.read_exact(&mut resp))
        .await
        .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "TCP DNS body timed out"))??;
    Ok(resp)
}
