// Discover TCP destinations from this process's mount and network namespaces.
// Never resolve a hostname or touch a mount path during sampling.
use crate::net::Key;
use std::{
    collections::HashSet,
    fs,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
};

#[derive(Default, Debug)]
pub struct Servers(HashSet<SocketAddr>);

fn addr(text: &str) -> Option<IpAddr> {
    text.trim_matches(['[', ']'])
        .split('%')
        .next()?
        .parse::<IpAddr>()
        .ok()
        .map(|a| a.to_canonical())
}
fn option<'a>(options: &'a str, name: &str) -> Option<&'a str> {
    options
        .split(',')
        .filter_map(|s| s.split_once('='))
        .find(|(k, _)| *k == name)
        .map(|(_, v)| v)
}
fn kernel_server(line: &str) -> Option<SocketAddr> {
    let mut cols = line.split_whitespace();
    cols.next()?;
    let host = cols.next()?;
    let port = u16::from_str_radix(cols.next()?, 16).ok()?;
    let ip = match host.len() {
        8 => IpAddr::V4(Ipv4Addr::from(u32::from_str_radix(host, 16).ok()?)),
        32 => IpAddr::V6(Ipv6Addr::from(u128::from_str_radix(host, 16).ok()?)),
        _ => addr(host)?,
    };
    (port != 0).then(|| SocketAddr::new(ip.to_canonical(), port))
}

impl Servers {
    pub fn discover() -> Self {
        let Ok(mounts) = fs::read("/proc/self/mountinfo") else {
            return Self::default();
        };
        let servers = fs::read_to_string("/proc/fs/nfsfs/servers").unwrap_or_default();
        Self::parse(&String::from_utf8_lossy(&mounts), &servers)
    }

    pub fn parse(mounts: &str, servers: &str) -> Self {
        let known: HashSet<_> = servers.lines().filter_map(kernel_server).collect();
        let mut targets = HashSet::new();
        for line in mounts.lines() {
            let Some((_, fs)) = line.split_once(" - ") else {
                continue;
            };
            let mut fields = fs.split_whitespace();
            let (Some(kind @ ("nfs" | "nfs4")), Some(source), Some(opts)) =
                (fields.next(), fields.next(), fields.next())
            else {
                continue;
            };
            if !matches!(option(opts, "proto"), Some("tcp" | "tcp6")) {
                continue;
            }
            let Some(ip) = option(opts, "addr")
                .and_then(addr)
                .or_else(|| addr(source.split_once(":/")?.0))
            else {
                continue;
            };
            if let Some(port) = option(opts, "port")
                .and_then(|s| s.parse::<u16>().ok())
                .filter(|p| *p != 0)
            {
                targets.insert(SocketAddr::new(ip, port));
                continue;
            }
            // NFSv4 defaults to 2049. For v3 the RPC port may be dynamic.
            let matching: Vec<_> = known.iter().filter(|ep| ep.ip() == ip).copied().collect();
            if matching.is_empty() {
                if kind == "nfs4" || option(opts, "vers").is_some_and(|v| v.starts_with('4')) {
                    targets.insert(SocketAddr::new(ip, 2049));
                }
            } else {
                targets.extend(matching);
            }
        }
        Self(targets)
    }

    pub fn endpoint(&self, key: &Key) -> Option<SocketAddr> {
        if key.uid != 0 || self.0.is_empty() {
            return None;
        }
        let (host, port) = key.remote.rsplit_once(':')?;
        let ep = SocketAddr::new(addr(host)?, port.parse().ok()?);
        self.0.contains(&ep).then_some(ep)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn matches_only_mounted_tcp_endpoints() {
        let mounts = "1 2 - nfs4 nas:/vol rw,proto=tcp,addr=192.0.2.1
1 3 - nfs4 nas:/other rw,proto=tcp,addr=192.0.2.1
1 4 - nfs data:/a rw,vers=3,proto=tcp,addr=192.0.2.2
1 5 - nfs4 [2001:db8::1]:/b rw,proto=tcp6,port=2050
1 6 - nfs backup:/other rw,proto=udp,addr=192.0.2.3
1 7 - nfs4 server:/data rw,proto=rdma,addr=192.0.2.4
1 8 - ext4 /dev/fake rw";
        let s = Servers::parse(
            mounts,
            "NV SERVER PORT USE HOSTNAME\nv3 c0000202 9c40 1 data\nv3 c0000203 801 1 backup",
        );
        assert_eq!(s.0.len(), 3);
        let mut k = Key {
            uid: 0,
            local: String::new(),
            cookie: String::new(),
            remote: String::new(),
        };
        for endpoint in [
            "192.0.2.1:2049",
            "[::ffff:192.0.2.1]:2049",
            "192.0.2.2:40000",
            "[2001:db8::1]:2050",
        ] {
            k.remote = endpoint.into();
            assert!(s.endpoint(&k).is_some());
        }
        for endpoint in [
            "192.0.2.2:2049",
            "192.0.2.3:2049",
            "192.0.2.4:2049",
            "192.0.2.1:22",
        ] {
            k.remote = endpoint.into();
            assert!(s.endpoint(&k).is_none());
        }
        k.remote = "192.0.2.1:2049".into();
        k.uid = 1001;
        assert!(s.endpoint(&k).is_none());
        assert!(Servers::parse("", "v4 c0000201 801 1 nas").0.is_empty());
    }
}
