use std::{
    collections::HashMap,
    fs,
    io::{self, Error, ErrorKind},
    net::{IpAddr, Ipv4Addr, Ipv6Addr},
    os::fd::{AsRawFd, FromRawFd, OwnedFd},
    process::Command,
};

pub type Bytes = [u64; 2];
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Key {
    pub uid: u32,
    pub cookie: String,
    pub local: String,
    pub remote: String,
}
#[derive(Default, Clone, Copy, Debug)]
pub struct Quality {
    pub rtt_ms: Option<f64>,
    pub retrans_pct: Option<f64>,
}
impl Quality {
    fn new(rtt: Option<f64>, sent: Option<u64>, retrans: Option<u64>) -> Self {
        let retrans_pct = sent
            .filter(|&n| n > 0)
            .zip(retrans)
            .map(|(s, r)| 100. * r as f64 / s as f64);
        Self {
            rtt_ms: rtt.filter(|x| x.is_finite() && *x > 0.),
            retrans_pct,
        }
    }
}
pub struct Connection {
    pub quality: Quality,
    pub key: Key,
    pub bytes: Bytes,
    pub src: IpAddr,
    pub dst: IpAddr,
    pub process: Option<String>,
}
#[derive(Clone)]
pub struct Devices {
    pub names: Vec<String>,
    pub owners: HashMap<IpAddr, Vec<usize>>,
}
fn invalid() -> Error {
    Error::new(ErrorKind::InvalidData, "invalid network data")
}
fn command(name: &str, args: &[&str]) -> io::Result<String> {
    let out = Command::new(name)
        .args(args)
        .output()
        .map_err(|e| Error::new(e.kind(), format!("{name}: {e}")))?;
    if !out.status.success() {
        return Err(Error::other(format!(
            "{name}: {}",
            String::from_utf8_lossy(&out.stderr)
        )));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}
fn ip(s: &str) -> Option<IpAddr> {
    Some(
        s.trim_matches(['[', ']'])
            .split('%')
            .next()?
            .parse::<IpAddr>()
            .ok()?
            .to_canonical(),
    )
}
impl Devices {
    pub fn read() -> io::Result<Self> {
        let json: serde_json::Value =
            serde_json::from_str(&command("ip", &["-j", "address", "show"])?)?;
        let mut names = vec!["all".to_owned()];
        let mut owners: HashMap<_, Vec<usize>> = HashMap::new();
        let mut devices: Vec<_> = json.as_array().ok_or_else(invalid)?.iter().collect();
        devices.sort_by_key(|d| d["ifname"] == "lo");
        for dev in devices {
            let name = dev["ifname"].as_str().ok_or_else(invalid)?;
            if name.contains('/') || name == ".." {
                return Err(invalid());
            }
            if let Some(addrs) = dev["addr_info"].as_array() {
                for a in addrs {
                    if let Some(addr) = a["local"].as_str().and_then(ip) {
                        let ids = owners.entry(addr).or_default();
                        if !ids.contains(&names.len()) {
                            ids.push(names.len());
                        }
                    }
                }
            }
            names.push(name.into());
        }
        Ok(Self { names, owners })
    }
    pub fn counters(&self, include_local: bool) -> io::Result<Vec<Bytes>> {
        let mut out = vec![[0; 2]; self.names.len()];
        for (i, name) in self.names.iter().enumerate().skip(1) {
            for (j, dir) in ["rx", "tx"].iter().enumerate() {
                let path = format!("/sys/class/net/{name}/statistics/{dir}_bytes");
                out[i][j] = fs::read_to_string(path)?
                    .trim()
                    .parse()
                    .map_err(|_| invalid())?;
                if name != "lo" || include_local {
                    out[0][j] += out[i][j];
                }
            }
        }
        Ok(out)
    }
}
fn parse_ss(row: &str) -> Option<Connection> {
    let mut fields = row.split_ascii_whitespace().skip(2);
    let local = fields.next()?;
    let remote = fields.next()?;
    let src = ip(local.rsplit_once(':')?.0)?;
    let dst = ip(remote.rsplit_once(':')?.0)?;
    let (mut uid, mut cookie, mut inode, mut rx, mut tx, mut ack) = (0, None, None, 0, None, 0);
    let (mut rtt, mut retrans) = (None, None);
    for token in fields {
        if let Some((name, v)) = token.split_once(':') {
            match name {
                "rtt" => rtt = v.split('/').next()?.parse().ok(),
                "bytes_retrans" => retrans = v.parse().ok(),
                "uid" => uid = v.parse().ok()?,
                "sk" => cookie = Some(v),
                "ino" => inode = Some(v),
                "bytes_received" => rx = v.parse().ok()?,
                "bytes_sent" => tx = v.parse().ok(),
                "bytes_acked" => ack = v.parse().ok()?,
                _ => (),
            }
        }
    }
    let cookie = cookie.or(inode)?;
    if cookie == "0" {
        return None;
    }
    let process = row.split_once("users:((\"").and_then(|(_, rest)| {
        let (name, rest) = rest.split_once("\",pid=")?;
        let pid = rest.split(',').next()?.parse::<u32>().ok()?;
        let clean: String = name
            .chars()
            .map(|c| {
                if c.is_ascii_graphic() || c == ' ' {
                    c
                } else {
                    '?'
                }
            })
            .collect();
        Some(format!("{pid} {clean}"))
    });
    Some(Connection {
        key: Key {
            uid,
            cookie: cookie.into(),
            local: local.into(),
            remote: remote.into(),
        },
        quality: Quality::new(rtt, tx, retrans),
        bytes: [rx, tx.unwrap_or(ack)],
        src,
        dst,
        process,
    })
}
pub fn read(detail: bool, diag: &mut bool) -> io::Result<Vec<Connection>> {
    if *diag && !detail {
        match dump() {
            Ok(rows) => return Ok(rows),
            Err(_) => *diag = false,
        }
    }
    Ok(command(
        "ss",
        &[
            if detail { "-HtnOiep" } else { "-HtnOie" },
            "state",
            "established",
        ],
    )?
    .lines()
    .filter_map(parse_ss)
    .collect())
}

// Linux UAPI uses native byte order except for ports and addresses.
fn bytes<const N: usize>(b: &[u8], i: usize) -> io::Result<[u8; N]> {
    b.get(i..i + N)
        .ok_or_else(invalid)?
        .try_into()
        .map_err(|_| invalid())
}
fn u16_at(b: &[u8], i: usize) -> io::Result<u16> {
    Ok(u16::from_ne_bytes(bytes(b, i)?))
}
fn u32_at(b: &[u8], i: usize) -> io::Result<u32> {
    Ok(u32::from_ne_bytes(bytes(b, i)?))
}
fn u64_at(b: &[u8], i: usize) -> io::Result<u64> {
    Ok(u64::from_ne_bytes(bytes(b, i)?))
}
fn parse_diag(msg: &[u8]) -> io::Result<Connection> {
    // inet_diag_msg followed by 4-byte aligned rtattrs.
    let uid = u32_at(msg, 64)?;
    let cookie = format!(
        "{:x}",
        u32_at(msg, 40 + 4)? as u64 | ((u32_at(msg, 48)? as u64) << 32)
    );
    let interface = u32_at(msg, 40)?;
    let mut scope = String::new();
    if interface != 0 {
        let mut buf = [0; libc::IF_NAMESIZE];
        // SAFETY: buffer has IF_NAMESIZE bytes and is NUL terminated on success.
        unsafe {
            if libc::if_indextoname(interface, buf.as_mut_ptr()).is_null() {
                return Err(Error::last_os_error());
            }
            scope = format!(
                "%{}",
                std::ffi::CStr::from_ptr(buf.as_ptr()).to_string_lossy()
            );
        }
    }
    let endpoint = |offset, port| -> io::Result<(String, IpAddr)> {
        let port = u16::from_be_bytes(bytes(msg, port)?);
        match msg[0] as i32 {
            libc::AF_INET => {
                let a = Ipv4Addr::from(bytes::<4>(msg, offset)?);
                Ok((format!("{a}{scope}:{port}"), a.into()))
            }
            libc::AF_INET6 => {
                let a = Ipv6Addr::from(bytes::<16>(msg, offset)?);
                Ok((format!("[{a}{scope}]:{port}"), IpAddr::V6(a).to_canonical()))
            }
            _ => Err(invalid()),
        }
    };
    let (local, src) = endpoint(8, 4)?;
    let (remote, dst) = endpoint(24, 6)?;
    let mut pos = 72;
    while pos < msg.len() {
        let len = u16_at(msg, pos)? as usize;
        if len < 4 || pos + len > msg.len() {
            return Err(invalid());
        }
        if u16_at(msg, pos + 2)? == 2 {
            // INET_DIAG_INFO / tcp_info
            let info = &msg[pos + 4..pos + len];
            let rx = u64_at(info, 128)?;
            let tx = match u64_at(info, 200).unwrap_or(0) {
                0 => u64_at(info, 120)?,
                v => v,
            };
            return Ok(Connection {
                key: Key {
                    uid,
                    cookie,
                    local,
                    remote,
                },
                bytes: [rx, tx],
                src,
                dst,
                quality: Quality::new(
                    Some(u32_at(info, 68)? as f64 / 1000.),
                    u64_at(info, 200).ok(),
                    u64_at(info, 208).ok(),
                ),
                process: None,
            });
        }
        pos += (len + 3) & !3;
    }
    Err(invalid())
}
// A connected Netlink socket targets the kernel (pid 0). Only return complete
// IPv4 + IPv6 dumps, so fallback never mixes samples from two backends.
pub fn dump() -> io::Result<Vec<Connection>> {
    let mut rows = Vec::new();
    let mut buf = vec![0u8; 262144];
    // SAFETY: the returned descriptor is owned once. sockaddr_nl and timeval
    // are initialized before the syscalls and borrowed only during those calls.
    let socket = unsafe {
        let raw = libc::socket(
            libc::AF_NETLINK,
            libc::SOCK_RAW | libc::SOCK_CLOEXEC,
            libc::NETLINK_SOCK_DIAG,
        );
        if raw < 0 {
            return Err(Error::last_os_error());
        }
        let fd = OwnedFd::from_raw_fd(raw);
        let mut addr: libc::sockaddr_nl = std::mem::zeroed();
        addr.nl_family = libc::AF_NETLINK as _;
        let timeout = libc::timeval {
            tv_sec: 2,
            tv_usec: 0,
        };
        if libc::connect(
            raw,
            (&addr as *const libc::sockaddr_nl).cast(),
            std::mem::size_of_val(&addr) as _,
        ) < 0
            || libc::setsockopt(
                raw,
                libc::SOL_SOCKET,
                libc::SO_RCVTIMEO,
                (&timeout as *const libc::timeval).cast(),
                std::mem::size_of_val(&timeout) as _,
            ) < 0
        {
            return Err(Error::last_os_error());
        }
        fd
    };
    let fd = socket.as_raw_fd();
    for family in [libc::AF_INET, libc::AF_INET6] {
        // nlmsghdr + inet_diag_req_v2: SOCK_DIAG_BY_FAMILY, REQUEST|DUMP,
        // request TCP_INFO for established sockets.
        let mut req = [0u8; 72];
        req[..4].copy_from_slice(&72u32.to_ne_bytes());
        req[4..6].copy_from_slice(&20u16.to_ne_bytes());
        req[6..8].copy_from_slice(&0x301u16.to_ne_bytes());
        req[8..12].copy_from_slice(&1u32.to_ne_bytes());
        req[16..19].copy_from_slice(&[family as u8, libc::IPPROTO_TCP as u8, 2]);
        req[20..24].copy_from_slice(&2u32.to_ne_bytes());
        // SAFETY: request and response sizes match their backing allocations.
        if unsafe { libc::send(fd, req.as_ptr().cast(), req.len(), 0) } != 72 {
            return Err(Error::last_os_error());
        }
        'dump: loop {
            let n = unsafe { libc::recv(fd, buf.as_mut_ptr().cast(), buf.len(), libc::MSG_TRUNC) };
            if n <= 0 || n as usize > buf.len() {
                return Err(invalid());
            }
            let data = &buf[..n as usize];
            let mut pos = 0;
            while pos < data.len() {
                let len = u32_at(data, pos)? as usize;
                if len < 16
                    || pos + len > data.len()
                    || u32_at(data, pos + 8)? != 1
                    || u16_at(data, pos + 6)? & 0x10 != 0
                {
                    return Err(invalid());
                }
                let msg = &data[pos + 16..pos + len];
                match u16_at(data, pos + 4)? {
                    3 if msg.is_empty() || u32_at(msg, 0)? == 0 => break 'dump,
                    20 => rows.push(parse_diag(msg)?),
                    _ => return Err(invalid()),
                }
                pos += (len + 3) & !3;
            }
        }
    }
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ss_fields() {
        let r=parse_ss(r#"0 0 [::ffff:192.0.2.2]:5000 [::1]:443 users:(("worker test",pid=123,fd=5)) uid:42 ino:2 sk:de bytes_sent:70 bytes_retrans:7 rtt:2.75/0.1 bytes_acked:80 bytes_received:100"#).unwrap();
        assert_eq!(r.bytes, [100, 70]);
        assert_eq!(r.quality.rtt_ms, Some(2.75));
        assert_eq!(r.quality.retrans_pct, Some(10.));
        assert_eq!(r.key.uid, 42);
        assert_eq!(r.key.cookie, "de");
        assert_eq!(r.process.as_deref(), Some("123 worker test"));
        assert_eq!(r.src.to_string(), "192.0.2.2");
        assert!(r.dst.is_loopback());
        let root = parse_ss("0 0 127.0.0.1:4 127.0.0.2:5 ino:10 bytes_acked:50").unwrap();
        assert_eq!(root.key.uid, 0);
        assert_eq!(root.bytes, [0, 50]);
        assert_eq!(root.key.cookie, "10");
        assert!(parse_ss("0 0 127.0.0.1:4 127.0.0.2:5 ino:0").is_none());
    }
    #[test]
    fn diag_fields() {
        let mut b = [0u8; 292];
        b[0] = libc::AF_INET6 as u8;
        b[4..6].copy_from_slice(&5000u16.to_be_bytes());
        b[6..8].copy_from_slice(&443u16.to_be_bytes());
        b[8..24].copy_from_slice(&"::ffff:192.0.2.2".parse::<Ipv6Addr>().unwrap().octets());
        b[39] = 1;
        b[44..48].copy_from_slice(&10u32.to_ne_bytes());
        b[48..52].copy_from_slice(&1u32.to_ne_bytes());
        b[64..68].copy_from_slice(&42u32.to_ne_bytes());
        b[72..74].copy_from_slice(&5u16.to_ne_bytes());
        b[80..82].copy_from_slice(&212u16.to_ne_bytes());
        b[82..84].copy_from_slice(&2u16.to_ne_bytes());
        for (offset, value) in [(120, 20u64), (128, 1 << 36), (200, 30)] {
            b[84 + offset..92 + offset].copy_from_slice(&value.to_ne_bytes())
        }
        for n in 0..b.len() {
            assert!(parse_diag(&b[..n]).is_err())
        }
        let row = parse_diag(&b).unwrap();
        assert_eq!(row.bytes, [1 << 36, 30]);
        assert_eq!(
            row.key,
            parse_ss("0 0 [::ffff:192.0.2.2]:5000 [::1]:443 uid:42 sk:10000000a")
                .unwrap()
                .key
        );
        b[80..82].copy_from_slice(&140u16.to_ne_bytes());
        assert_eq!(parse_diag(&b[..220]).unwrap().bytes, [1 << 36, 20]);
    }
    #[test]
    #[ignore = "requires Linux SOCK_DIAG and iproute2"]
    fn live_backends() {
        let ss = || {
            read(false, &mut false)
                .unwrap()
                .into_iter()
                .map(|c| (c.key, c.bytes))
                .collect::<HashMap<_, _>>()
        };
        let before = ss();
        let native = dump()
            .unwrap()
            .into_iter()
            .map(|c| (c.key, c.bytes))
            .collect::<HashMap<_, _>>();
        let after = ss();
        let mut checked = 0;
        for (k, lo) in before {
            if let Some(hi) = after.get(&k) {
                let bytes = native.get(&k).expect("missing persistent socket");
                for i in 0..2 {
                    assert!((lo[i]..=hi[i]).contains(&bytes[i]))
                }
                checked += 1
            }
        }
        println!("Matched {checked} established sockets");
    }
}
