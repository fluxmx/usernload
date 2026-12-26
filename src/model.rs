use crate::{
    net::{self, Bytes, Devices, Key},
    Args, Scale, Sort,
};
use std::{
    collections::{HashMap, VecDeque},
    ffi::CStr,
    io,
    time::{Duration, Instant},
};
pub type Rate = [f64; 2];
// Synthetic rows must never collide with any Linux UID.
pub type RowId = u64;
pub const TOTAL: RowId = u64::MAX;
pub const NFS: RowId = TOTAL - 1;
use crate::nfs::Servers;
use std::sync::Arc;
pub type Snapshot = HashMap<Key, Bytes>;
fn delta(a: Bytes, b: Bytes) -> Bytes {
    [a[0].saturating_sub(b[0]), a[1].saturating_sub(b[1])]
}
fn rate(bytes: Bytes, dt: f64) -> Rate {
    bytes.map(|n| n as f64 / dt)
}
fn scale(x: f64) -> f64 {
    if x <= 0.0 {
        return 0.0;
    }
    let base = 10f64.powf(x.log10().floor());
    for n in [1., 2., 5., 10.] {
        if n * base >= x {
            return n * base;
        }
    }
    x
}
pub fn username(uid: u32) -> String {
    // SAFETY: getpwuid_r writes into the supplied struct and buffer. Copy
    // pw_name before the buffer is dropped, only on a successful lookup.
    let mut buf = vec![0u8; 16384];
    unsafe {
        let mut entry: libc::passwd = std::mem::zeroed();
        let mut result = std::ptr::null_mut();
        if libc::getpwuid_r(
            uid,
            &mut entry,
            buf.as_mut_ptr().cast(),
            buf.len(),
            &mut result,
        ) == 0
            && !result.is_null()
        {
            return CStr::from_ptr(entry.pw_name)
                .to_string_lossy()
                .chars()
                .filter(|c| !c.is_control())
                .collect();
        }
    }
    uid.to_string()
}
// All rows in a view share the same observation time. Merge adjacent
// intervals but leave gaps where monitoring was paused.
#[derive(Default)]
struct Coverage(VecDeque<(Instant, Instant)>);
impl Coverage {
    fn observe(&mut self, before: Instant, now: Instant, window: Duration) -> f64 {
        if let Some((_, end)) = self.0.back_mut().filter(|(_, end)| *end == before) {
            *end = now;
        } else {
            self.0.push_back((before, now));
        }
        while self.0.front().is_some_and(|&(_, end)| now - end >= window) {
            self.0.pop_front();
        }
        self.0
            .iter()
            .map(|&(start, end)| ((now - start).min(window) - (now - end)).as_secs_f64())
            .sum()
    }
}

#[derive(Default)]
struct RollingBytes {
    samples: VecDeque<(Instant, Instant, Bytes)>,
    sum: [u128; 2],
}
impl RollingBytes {
    fn update(
        &mut self,
        before: Instant,
        now: Instant,
        bytes: Bytes,
        seconds: f64,
        window: Duration,
    ) -> Rate {
        if bytes != [0, 0] {
            self.samples.push_back((before, now, bytes));
            for (sum, b) in self.sum.iter_mut().zip(bytes) {
                *sum += u128::from(b);
            }
        }
        while self
            .samples
            .front()
            .is_some_and(|&(_, end, _)| now - end >= window)
        {
            let (_, _, old) = self.samples.pop_front().unwrap();
            for (sum, b) in self.sum.iter_mut().zip(old) {
                *sum -= u128::from(b);
            }
        }
        let Some(&(start, end, first)) = self.samples.front() else {
            return [0.; 2];
        };
        // Only the oldest interval can straddle the window boundary.
        let fraction = (now - start).saturating_sub(window).as_secs_f64()
            / (end - start).as_secs_f64().max(1e-9);
        std::array::from_fn(|i| {
            (self.sum[i] as f64 - first[i] as f64 * fraction) / seconds.max(1e-9)
        })
    }
}

#[derive(Default)]
pub struct Stats {
    pub avg: Rate,
    window: RollingBytes,
    pub low: Rate,
    pub high: Rate,
    pub total: [u128; 2],
    pub seen: bool,
}
impl Stats {
    fn observe(&mut self, before: Instant, now: Instant, b: Bytes, seconds: f64, window: Duration) {
        self.avg = self.window.update(before, now, b, seconds, window);
    }
    fn add(&mut self, b: Bytes, r: Rate) {
        for i in 0..2 {
            if !self.seen || self.low[i] > r[i] {
                self.low[i] = r[i]
            }
            self.high[i] = self.high[i].max(r[i]);
            self.total[i] += b[i] as u128;
        }
        self.seen = true
    }
}
#[derive(Default)]
pub struct Row {
    pub rate: Rate,
    pub count: usize,
    pub stats: Stats,
    pub hist: VecDeque<Rate>,
    limits: Rate,
    last: Option<Instant>,
    pub name: String,
    pub group: usize,
}
impl Row {
    fn add(&mut self, b: Bytes, n: usize, dt: f64, a: &Args) {
        self.rate = rate(b, dt);
        self.count = n;
        self.stats.add(b, self.rate);
        let mut point = self.rate;
        let alpha = if a.smooth > 0. {
            1. - (-dt / a.smooth).exp()
        } else {
            1.
        };
        for (i, fixed) in [a.rx_max, a.tx_max].into_iter().enumerate() {
            if let Some(prev) = self.hist.back() {
                if prev[i] > 0. && point[i] > 0. {
                    point[i] = prev[i] * (1. - alpha) + point[i] * alpha
                }
            }
            if fixed > 0. {
                self.limits[i] = fixed
            } else if point[i] > self.limits[i] {
                self.limits[i] = scale(point[i])
            }
        }
        if self.hist.len() >= a.history {
            self.hist.pop_front();
        }
        self.hist.push_back(point);
    }
}
#[derive(Default)]
pub struct View {
    pub elapsed: Duration,
    pub rows: HashMap<RowId, Row>,
    pub total: Row,
    pub nic: Rate,
    pub servers: Arc<Servers>,
    pub group_rates: [Rate; 2],
    pub nic_history: Row,
    pub links: HashMap<Key, Rate>,
    prev: Option<(Instant, Snapshot, Bytes)>,
    shared: [Rate; 2],
    coverage: Coverage,
}
impl View {
    pub fn owner(&self, key: &Key) -> RowId {
        if self.servers.endpoint(key).is_some() {
            NFS
        } else {
            key.uid.into()
        }
    }
    pub fn nfs_rates(&self) -> Vec<(std::net::SocketAddr, Rate, usize)> {
        let mut servers = std::collections::BTreeMap::new();
        for (key, r) in &self.links {
            if let Some(ep) = self.servers.endpoint(key) {
                let (rates, n) = servers.entry(ep).or_insert(([0.; 2], 0));
                for i in 0..2 {
                    rates[i] += r[i]
                }
                *n += 1;
            }
        }
        servers
            .into_iter()
            .map(|(ep, (rates, n))| (ep, rates, n))
            .collect()
    }
    pub fn visible_users(&self) -> usize {
        self.rows.values().filter(|r| r.last.is_some()).count()
    }
    pub fn update(&mut self, now: Instant, current: Snapshot, nic: Bytes, a: &Args) {
        let Some((before, old, old_nic)) = self.prev.replace((now, current, nic)) else {
            return;
        };
        let dt = (now - before).as_secs_f64().max(1e-9);
        self.elapsed += now - before;
        let window = Duration::from_secs(a.average.into());
        let seconds = self.coverage.observe(before, now, window);
        let b = delta(nic, old_nic);
        self.nic_history
            .stats
            .observe(before, now, b, seconds, window);
        self.nic = rate(b, dt);
        self.nic_history.add(b, 0, dt, a);
        self.links.clear();
        let mut amounts: HashMap<RowId, (Bytes, usize)> = HashMap::new();
        let mut total = [0; 2];
        for (key, &value) in &self.prev.as_ref().unwrap().1 {
            let diff = delta(value, *old.get(key).unwrap_or(&[0, 0]));
            self.links.insert(key.clone(), rate(diff, dt));
            let id = self.owner(key);
            let (sum, count) = amounts.entry(id).or_default();
            for i in 0..2 {
                sum[i] += diff[i];
                total[i] += diff[i]
            }
            *count += 1;
            self.rows
                .entry(id)
                .or_insert_with(|| {
                    if id == NFS {
                        return Row {
                            name: "NFS".into(),
                            ..Row::default()
                        };
                    }
                    let name = username(key.uid);
                    let group =
                        usize::from(key.uid != 0 && key.uid >= a.uid_min && name != "nobody");
                    Row {
                        name,
                        group,
                        ..Row::default()
                    }
                })
                .last = Some(now);
        }
        self.total
            .stats
            .observe(before, now, total, seconds, window);
        self.total.add(total, self.links.len(), dt, a);
        self.group_rates = [[0.; 2]; 2];
        for (&uid, row) in &mut self.rows {
            let (b, n) = amounts.remove(&uid).unwrap_or_default();
            row.stats.observe(before, now, b, seconds, window);
            let Some(last) = row.last else { continue };
            if (now - last).as_secs_f64() > a.hold {
                row.last = None;
                row.hist.clear();
                row.limits = [0.; 2];
                row.rate = [0.; 2];
                row.count = 0;
                continue;
            }
            row.add(b, n, dt, a);
            for i in 0..2 {
                self.group_rates[row.group][i] += row.rate[i];
                self.shared[row.group][i] = self.shared[row.group][i].max(row.limits[i])
            }
        }
    }
    pub fn reset(&mut self, a: &Args) {
        self.shared = [[0.; 2]; 2];
        for (i, fixed) in [a.rx_max, a.tx_max].into_iter().enumerate() {
            self.nic_history.limits[i] = if fixed > 0. {
                fixed
            } else {
                scale(
                    self.nic_history
                        .hist
                        .iter()
                        .map(|p| p[i])
                        .fold(0., f64::max),
                )
            };
        }
        for (uid, row) in self
            .rows
            .iter_mut()
            .map(|(&k, v)| (k, v))
            .chain(std::iter::once((TOTAL, &mut self.total)))
        {
            for (i, fixed) in [a.rx_max, a.tx_max].into_iter().enumerate() {
                row.limits[i] = if fixed > 0. {
                    fixed
                } else {
                    scale(row.hist.iter().map(|p| p[i]).fold(0., f64::max))
                };
                if uid != TOTAL {
                    self.shared[row.group][i] = self.shared[row.group][i].max(row.limits[i])
                }
            }
        }
    }
    pub fn graph(&self, uid: RowId, i: usize, width: usize, a: &Args) -> String {
        let row = if uid == TOTAL {
            &self.total
        } else if let Some(r) = self.rows.get(&uid) {
            r
        } else {
            return String::new();
        };
        let limit = if uid == TOTAL || a.scale == Scale::Auto {
            row.limits[i]
        } else {
            self.shared[row.group][i]
        };
        Self::spark(row, i, width, limit, a)
    }
    pub fn nic_graph(&self, i: usize, width: usize, a: &Args) -> String {
        Self::spark(&self.nic_history, i, width, self.nic_history.limits[i], a)
    }
    fn spark(row: &Row, i: usize, width: usize, limit: f64, a: &Args) -> String {
        let transform = |x: f64| if a.scale == Scale::Log { x.ln_1p() } else { x };
        let glyphs = if a.ascii {
            "._:-=+*#@"
        } else {
            "·▁▂▃▄▅▆▇█"
        };
        let mut s = " ".repeat(width.saturating_sub(row.hist.len()));
        for p in row.hist.iter().skip(row.hist.len().saturating_sub(width)) {
            let level = if p[i] <= 0. {
                0
            } else {
                ((transform(p[i]) / transform(limit) * 8.).ceil() as usize).clamp(1, 8)
            };
            s.push(glyphs.chars().nth(level).unwrap())
        }
        s
    }
    pub fn groups(&self, a: &Args, query: &str, active: bool) -> [Vec<RowId>; 2] {
        let mut groups = [vec![], vec![]];
        let q = query.to_lowercase();
        for (&uid, r) in &self.rows {
            if r.last.is_none()
                || active && r.rate == [0., 0.]
                || !q.is_empty()
                    && !r.name.to_lowercase().contains(&q)
                    && (uid == NFS || uid.to_string() != q)
            {
                continue;
            }
            groups[r.group].push(uid)
        }
        for group in &mut groups {
            group.sort_by(|x, y| {
                let (l, r) = (&self.rows[x], &self.rows[y]);
                if a.active_first {
                    let priority = (l.rate == [0., 0.]).cmp(&(r.rate == [0., 0.]));
                    if !priority.is_eq() {
                        return priority;
                    }
                }
                let name = || {
                    l.name
                        .to_lowercase()
                        .cmp(&r.name.to_lowercase())
                        .then(x.cmp(y))
                };
                let order = match a.sort {
                    Sort::User => name(),
                    Sort::Connections => l.count.cmp(&r.count),
                    Sort::Down => l.rate[0].total_cmp(&r.rate[0]),
                    Sort::Up => l.rate[1].total_cmp(&r.rate[1]),
                };
                (if a.desc() { order.reverse() } else { order }).then_with(name)
            });
        }
        groups
    }
}
pub struct Monitor {
    pub devices: Devices,
    pub views: Vec<View>,
    pub index: usize,
    pub samples: usize,
    pub processes: HashMap<Key, String>,
    pub diag: bool,
    pub quality: HashMap<Key, net::Quality>,
    pub process_time: Option<Instant>,
}
impl Monitor {
    pub fn new(a: &Args) -> io::Result<Self> {
        let devices = Devices::read()?;
        let index = if let Some(name) = &a.interface {
            devices
                .names
                .iter()
                .skip(1)
                .position(|n| n == name)
                .map(|i| i + 1)
                .ok_or_else(|| {
                    io::Error::other(format!(
                        "Unknown interface. Available: {}",
                        devices.names[1..].join(", ")
                    ))
                })?
        } else {
            0
        };
        let views = devices.names.iter().map(|_| View::default()).collect();
        Ok(Self {
            devices,
            index,
            views,
            samples: 0,
            processes: HashMap::new(),
            diag: true,
            quality: HashMap::new(),
            process_time: None,
        })
    }
    pub fn active(&self) -> &View {
        &self.views[self.index]
    }
    pub fn resume(&mut self) {
        for v in &mut self.views {
            v.prev = None
        }
    }
    fn refresh(&mut self, dev: Devices) {
        let old = &self.devices.names;
        self.index = dev
            .names
            .iter()
            .position(|n| n == &old[self.index])
            .unwrap_or(0);
        self.views = dev
            .names
            .iter()
            .map(|n| {
                old.iter()
                    .position(|k| k == n)
                    .map(|i| std::mem::take(&mut self.views[i]))
                    .unwrap_or_default()
            })
            .collect();
        self.devices = dev;
    }
    pub fn request(&self, a: &Args, detail: bool) -> Request {
        Request {
            devices: self.devices.clone(),
            refresh: self.samples > 0 && self.samples.is_multiple_of(30),
            include_local: a.include_local,
            detect_nfs: !a.no_nfs && self.samples.is_multiple_of(30),
            diag: self.diag,
            processes: detail && self.process_time.is_none_or(|t| t.elapsed().as_secs() >= 5),
        }
    }
    pub fn sample(&mut self, a: &Args, detail: bool) -> io::Result<()> {
        let batch = self.request(a, detail).collect()?;
        self.apply(batch, a);
        Ok(())
    }
    pub fn apply(&mut self, batch: Batch, a: &Args) {
        let Batch {
            servers,
            devices,
            connections,
            diag,
            processes,
            now,
            counters,
        } = batch;
        if let Some(dev) = devices {
            self.refresh(dev)
        }
        self.diag = diag;
        if processes {
            self.processes.clear();
            self.process_time = Some(now)
        }
        self.quality.clear();
        let mut snapshots = vec![Snapshot::new(); self.views.len()];
        for c in connections {
            self.quality.insert(c.key.clone(), c.quality);
            let visible = a.include_local
                || !(c.dst.is_loopback() || self.devices.owners.contains_key(&c.dst));
            if let Some(proc) = c.process {
                self.processes.insert(c.key.clone(), proc);
            }
            if visible {
                snapshots[0].insert(c.key.clone(), c.bytes);
            }
            if let Some(ids) = self.devices.owners.get(&c.src) {
                for &i in ids {
                    if visible || self.devices.names[i] == "lo" {
                        snapshots[i].insert(c.key.clone(), c.bytes);
                    }
                }
            }
        }
        self.processes
            .retain(|key, _| self.quality.contains_key(key));
        for ((v, s), b) in self.views.iter_mut().zip(snapshots).zip(counters) {
            if let Some(servers) = &servers {
                v.servers = Arc::clone(servers)
            }
            v.update(now, s, b, a)
        }
        self.samples += 1;
    }
}

// Capture slow kernel and subprocess reads off the UI thread. The UI alone
// owns history, selection, and scales, so an in-flight sample cannot undo a key.
pub struct Request {
    devices: Devices,
    refresh: bool,
    include_local: bool,
    detect_nfs: bool,
    diag: bool,
    processes: bool,
}
pub struct Batch {
    servers: Option<Arc<Servers>>,
    devices: Option<Devices>,
    connections: Vec<net::Connection>,
    diag: bool,
    processes: bool,
    now: Instant,
    counters: Vec<Bytes>,
}
impl Request {
    pub fn collect(mut self) -> io::Result<Batch> {
        if self.refresh {
            self.devices = Devices::read()?
        }
        let servers = self.detect_nfs.then(|| Arc::new(Servers::discover()));
        let connections = net::read(self.processes, &mut self.diag)?;
        let counters = self.devices.counters(self.include_local)?;
        Ok(Batch {
            servers,
            devices: self.refresh.then_some(self.devices),
            connections,
            diag: self.diag,
            processes: self.processes,
            now: Instant::now(),
            counters,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;
    use std::time::Duration;
    fn snap(rx: u64, tx: u64) -> Snapshot {
        HashMap::from([(
            Key {
                uid: 1001,
                cookie: "a".into(),
                local: "a".into(),
                remote: "b".into(),
            },
            [rx, tx],
        )])
    }
    #[test]
    fn custom_average_window_applies_to_all_counters() {
        let a = Args::parse_from(["usernload", "-a", "6"]);
        let mut v = View::default();
        let start = Instant::now();
        let at = |s| start + Duration::from_secs(s);
        v.update(at(0), snap(0, 0), [0, 0], &a);
        v.update(at(10), snap(1000, 200), [2000, 400], &a);
        assert_eq!(v.total.stats.avg, [100., 20.]);
        v.update(at(13), snap(1000, 200), [2000, 400], &a);
        assert_eq!(v.total.stats.avg, [50., 10.]);
        assert_eq!(v.rows[&1001].stats.avg, [50., 10.]);
        assert_eq!(v.nic_history.stats.avg, [100., 20.]);
        v.update(at(16), snap(1000, 200), [2000, 400], &a);
        assert_eq!(v.total.stats.avg, [0., 0.]);
    }
    #[test]
    fn avg_uses_bytes_and_elapsed_time_across_unequal_intervals() {
        let a = Args::parse_from(["usernload", "--history", "1", "--smooth", "90"]);
        let mut v = View::default();
        let start = Instant::now();
        let at = |s| start + Duration::from_secs(s);
        v.update(at(0), snap(0, 0), [0, 0], &a);
        v.update(at(10), snap(1000, 200), [2000, 400], &a);
        v.update(at(50), snap(1000, 1000), [2000, 2000], &a);
        assert_eq!(v.total.stats.avg, [20., 20.]);
        assert_eq!(v.total.hist.len(), 1);
        v.update(at(305), snap(1000, 1000), [2000, 2000], &a);
        // At t=305, only the second half of the first burst belongs to AVG.
        assert_eq!(v.total.stats.avg, [500. / 300., 3.]);
        assert_eq!(v.rows[&1001].stats.avg, v.total.stats.avg);
        assert_eq!(v.nic_history.stats.avg, [1000. / 300., 6.]);
        v.update(at(350), snap(1000, 1000), [2000, 2000], &a);
        assert_eq!(v.total.stats.avg, [0., 0.]);
        assert!(v.total.stats.window.samples.is_empty());
    }
    #[test]
    fn avg_excludes_pause_and_ages_out_hidden_users() {
        let a = Args::parse_from(["usernload", "--hold", "0"]);
        let mut v = View::default();
        let start = Instant::now();
        let at = |s| start + Duration::from_secs(s);
        v.update(at(0), snap(0, 0), [0, 0], &a);
        v.update(at(10), snap(100, 0), [0, 0], &a);
        v.prev = None;
        v.update(at(110), snap(500, 900), [0, 0], &a);
        v.update(at(120), snap(500, 1000), [0, 0], &a);
        assert_eq!(v.elapsed, Duration::from_secs(20));
        assert_eq!(v.total.stats.avg, [5., 5.]);
        v.update(at(121), Snapshot::new(), [0, 0], &a);
        v.update(at(430), Snapshot::new(), [0, 0], &a);
        assert!(v.rows[&1001].stats.window.samples.is_empty());
        v.update(at(431), snap(300, 0), [0, 0], &a);
        assert_eq!(v.rows[&1001].stats.avg, [1., 0.]);
    }
    #[test]
    fn intervals_and_resume() {
        let mut a = Args::parse_from(["usernload", "--hold", "1"]);
        a.uid_min = 1000;
        let mut v = View::default();
        let t = Instant::now();
        let at = |n| t + Duration::from_secs(n);
        v.update(t, snap(100, 40), [100, 50], &a);
        v.update(at(2), snap(500, 20), [900, 60], &a);
        assert_eq!(v.total.rate, [200., 0.]);
        assert_eq!(v.nic, [400., 5.]);
        assert_eq!(v.total.stats.total, [400, 0]);
        v.update(at(3), Snapshot::new(), [900, 60], &a);
        assert_eq!(v.visible_users(), 1);
        assert_eq!(v.rows[&1001].count, 0);
        v.update(at(4), Snapshot::new(), [900, 60], &a);
        assert_eq!(v.visible_users(), 0);
        v.update(at(5), snap(50, 90), [900, 60], &a);
        assert_eq!(v.rows[&1001].stats.total, [450, 90]);
        v.prev = None;
        v.update(at(9), snap(800, 500), [900, 60], &a);
        v.update(at(10), snap(801, 503), [900, 60], &a);
        assert_eq!(v.total.stats.total, [451, 93]);
        assert_eq!(v.total.stats.high, [200., 90.]);
    }
    #[test]
    fn peaks_and_ema() {
        let mut a = Args::parse_from(["usernload", "--history", "2", "--tx-max", "250"]);
        let mut v = View::default();
        let t = Instant::now();
        for (i, n) in [0, 300, 301, 301, 303].into_iter().enumerate() {
            v.update(t + Duration::from_secs(i as u64), snap(n, 0), [0, 0], &a)
        }
        assert_eq!(v.total.limits, [500., 250.]);
        assert_eq!(v.total.hist.len(), 2);
        assert_eq!(v.total.hist[1], [2., 0.]);
        v.reset(&a);
        assert_eq!(v.total.limits, [2., 250.]);
        assert_eq!(v.graph(TOTAL, 0, 3, &a), " ·█");
        a.ascii = true;
        assert_eq!(v.graph(TOTAL, 0, 2, &a), ".@");
    }
    #[test]
    fn sorting_and_filter() {
        let mut a = Args::parse_from(["usernload"]);
        let mut v = View::default();
        for (id, name, down) in [(1010, "zoe", 0.), (1001, "Amy", 1.)] {
            v.rows.insert(
                id,
                Row {
                    name: name.into(),
                    group: 1,
                    rate: [down, 0.],
                    last: Some(Instant::now()),
                    ..Default::default()
                },
            );
        }
        assert_eq!(v.groups(&a, "", false)[1], [1001, 1010]);
        a.order = Some(crate::Order::Desc);
        assert_eq!(v.groups(&a, "", false)[1], [1010, 1001]);
        a.active_first = true;
        assert_eq!(v.groups(&a, "", false)[1], [1001, 1010]);
        assert_eq!(v.groups(&a, "AM", true)[1], [1001]);
        assert_eq!(v.groups(&a, "1010", false)[1], [1010]);
        assert!(v.groups(&a, "1010", true)[1].is_empty());
    }
}

#[cfg(test)]
mod classification_tests {
    use super::*;
    use clap::Parser;
    use std::time::Duration;
    #[test]
    fn shared_servers_and_accounting() {
        let a = Args::parse_from(["usernload", "--uid-min", "1000"]);
        let mut v = View::default();
        let t = Instant::now();
        let data = |factor| {
            [
                (0, "192.0.2.2:2049", 20, 2),
                (0, "192.0.2.2:2049", 40, 8),
                (0, "192.0.2.3:3050", 15, 15),
                (0, "192.0.2.2:22", 25, 75),
                (1001, "192.0.2.2:2049", 10, 16),
                (1002, "192.0.2.1:443", 30, 4),
            ]
            .into_iter()
            .enumerate()
            .map(|(i, (uid, peer, rx, tx))| {
                (
                    Key {
                        uid,
                        remote: peer.into(),
                        local: "host:1".into(),
                        cookie: i.to_string(),
                    },
                    [rx * factor, tx * factor],
                )
            })
            .collect()
        };
        v.update(t, data(1u64), [0, 0], &a);
        v.servers=Arc::new(Servers::parse("0 1 - nfs4 data:/x rw,proto=tcp,addr=192.0.2.2\n0 2 - nfs4 data:/y rw,proto=tcp,addr=192.0.2.3,port=3050",""));
        v.update(t + Duration::from_secs(1), data(2), [0, 0], &a);
        assert_eq!(v.group_rates, [[100., 100.], [40., 20.]]);
        assert_eq!(v.rows[&0].rate, [25., 75.]);
        assert_eq!(v.rows[&NFS].rate, [75., 25.]);
        assert_eq!(v.rows[&NFS].count, 3);
        assert_eq!(v.nfs_rates().len(), 2);
        assert_eq!(v.nfs_rates()[0].1, [60., 10.]);
        assert_eq!(v.total.rate, [140., 120.]);
        v.servers = Arc::default();
        v.update(t + Duration::from_secs(2), data(3), [0, 0], &a);
        assert_eq!(v.rows[&0].rate, [100., 100.]);
        assert_eq!(v.total.stats.total, [280, 240]);
    }
}
