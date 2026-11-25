//! Minimal RFC 1035 DNS wire-format query encoder and response parser for `A`/`AAAA` records.

use std::io;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

pub(super) const QTYPE_A: u16 = 1;
pub(super) const QTYPE_AAAA: u16 = 28;
const QCLASS_IN: u16 = 1;

pub(super) fn is_truncated(resp: &[u8]) -> bool {
    resp.len() >= 4 && (resp[2] & 0x02) != 0
}

pub(super) fn build_dns_query(txid: u16, host: &str, qtype: u16) -> io::Result<Vec<u8>> {
    let trimmed = host.trim_end_matches('.');
    if trimmed.is_empty() || trimmed.len() > 253 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "invalid hostname length",
        ));
    }
    let mut buf = Vec::with_capacity(trimmed.len() + 18);
    buf.extend_from_slice(&txid.to_be_bytes());
    buf.extend_from_slice(&[0x01, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00]);
    for label in trimmed.split('.') {
        let len = label.len();
        if len == 0 || len > 63 || !label.is_ascii() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "invalid DNS label",
            ));
        }
        buf.push(len as u8);
        buf.extend_from_slice(label.as_bytes());
    }
    buf.push(0);
    buf.extend_from_slice(&qtype.to_be_bytes());
    buf.extend_from_slice(&QCLASS_IN.to_be_bytes());
    Ok(buf)
}

pub(super) fn parse_dns_response(
    resp: &[u8],
    expected_txid: u16,
    expected_qtype: u16,
) -> io::Result<Vec<IpAddr>> {
    if resp.len() < 12 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "short DNS header",
        ));
    }
    let txid = u16::from_be_bytes([resp[0], resp[1]]);
    if txid != expected_txid || (resp[2] & 0x80) == 0 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "DNS txid/QR mismatch",
        ));
    }
    let rcode = resp[3] & 0x0f;
    if rcode != 0 {
        return Ok(Vec::new());
    }
    let qdcount = u16::from_be_bytes([resp[4], resp[5]]);
    let ancount = u16::from_be_bytes([resp[6], resp[7]]);

    let mut offset = 12usize;
    for _ in 0..qdcount {
        offset = skip_dns_name(resp, offset)?;
        offset = offset
            .checked_add(4)
            .filter(|&end| end <= resp.len())
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "truncated DNS question"))?;
    }

    let mut ips = Vec::new();
    for _ in 0..ancount {
        offset = skip_dns_name(resp, offset)?;
        if offset + 10 > resp.len() {
            break;
        }
        let rtype = u16::from_be_bytes([resp[offset], resp[offset + 1]]);
        let rclass = u16::from_be_bytes([resp[offset + 2], resp[offset + 3]]);
        let rdlen = usize::from(u16::from_be_bytes([resp[offset + 8], resp[offset + 9]]));
        offset += 10;
        if offset + rdlen > resp.len() {
            break;
        }
        let rdata = &resp[offset..offset + rdlen];
        offset += rdlen;
        if rclass != QCLASS_IN || rtype != expected_qtype {
            continue;
        }
        if rtype == QTYPE_A && rdlen == 4 {
            ips.push(IpAddr::V4(Ipv4Addr::new(
                rdata[0], rdata[1], rdata[2], rdata[3],
            )));
        } else if rtype == QTYPE_AAAA
            && rdlen == 16
            && let Ok(octets) = <[u8; 16]>::try_from(rdata)
        {
            ips.push(IpAddr::V6(Ipv6Addr::from(octets)));
        }
    }
    Ok(ips)
}

fn skip_dns_name(packet: &[u8], mut offset: usize) -> io::Result<usize> {
    let mut jumps = 0u8;
    while offset < packet.len() {
        let len = packet[offset];
        if len == 0 {
            return Ok(offset + 1);
        }
        if (len & 0xc0) == 0xc0 {
            if offset + 2 > packet.len() {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "truncated pointer",
                ));
            }
            return Ok(offset + 2);
        }
        if (len & 0xc0) != 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "invalid label tag",
            ));
        }
        offset = offset
            .checked_add(1 + usize::from(len))
            .filter(|&end| end <= packet.len())
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "label out of bounds"))?;
        jumps = jumps.saturating_add(1);
        if jumps > 128 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "DNS name too long",
            ));
        }
    }
    Err(io::Error::new(
        io::ErrorKind::InvalidData,
        "unterminated DNS name",
    ))
}
