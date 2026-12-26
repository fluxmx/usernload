const HELP_LOGO: [[&str; 3]; 5] = [
    [
        "▄▄        ▄  ",
        "                    ",
        "      █                █",
    ],
    [
        "██ ▄██▄ ▄███▄",
        "▄  ▄  ▄▄▄  ▄▄▄  ▄▄▄ ",
        "▄▄▄▄  █  ▄▄▄   ▄▄▄  ▄▄▄█",
    ],
    [
        "██  ▀▀    █  ",
        "█  █ █▄▄  █▄▄▄█ █▀  ",
        "█▀  █ █ █   █  ▄▄█ █   █",
    ],
    [
        "██   ▄ ▄█ █  ",
        "█  █  ▄▄█ █▄▄▄  █   ",
        "█   █ █ █   █ █  █ █   █",
    ],
    [
        " ▀█▄▄▄▄▄▄█▀  ",
        " ▀▀▀ ▀▀▀   ▀▀▀  ▀   ",
        "▀   ▀ ▀  ▀▀▀   ▀▀▀  ▀▀▀▀",
    ],
];
const SHORTCUTS: [[&str; 4]; 9] = [
    ["Left/Right", "Change interface", "n", "Sort by user"],
    ["Up/Down j/k", "Select or scroll", "d / u", "Sort down / up"],
    ["Tab", "Switch group", "c", "Sort connections"],
    ["Enter", "Details / back", "s / r", "Cycle / reverse sort"],
    ["h", "Highlight self", "m", "Cycle graph scale"],
    ["b", "Bytes / bits", "g", "Recalculate scale"],
    ["t", "Toggle stats", "[ / ]", "Interval x0.5 / x2"],
    ["Space", "Pause / resume", "Esc", "Back / clear"],
    ["/", "Filter name/UID", "a", "Active only"],
];
use crate::{
    clock,
    model::{self, Monitor, RowId, Stats, NFS, TOTAL},
    speed, Args, Order, Scale, Sort,
};
use crossterm::{
    cursor::{Hide, Show},
    event::{
        self, Event, KeyCode as Key, KeyEventKind, KeyModifiers, MouseButton, MouseEvent,
        MouseEventKind,
    },
    execute,
    terminal::{self, EnterAlternateScreen, LeaveAlternateScreen},
};
use std::{
    io::{self, Write},
    time::{Duration, Instant},
};

const BOLD: u8 = 8;
const SELECT: u8 = 16;
const MINE: u8 = 32;
const DIR: [&str; 2] = ["DOWN", "UP"];
type Cell = (char, u8);
struct Screen {
    w: usize,
    h: usize,
    lines: Vec<Vec<Cell>>,
}
impl Screen {
    fn new(w: usize, h: usize) -> Self {
        Self {
            w,
            h,
            lines: vec![vec![(' ', 0); w]; h],
        }
    }
    fn put(&mut self, y: usize, x: usize, text: impl AsRef<str>, style: u8) {
        if y >= self.h || x >= self.w - 1 {
            return;
        }
        for (cell, ch) in self.lines[y][x..self.w - 1]
            .iter_mut()
            .zip(text.as_ref().chars())
        {
            *cell = (if ch.is_control() { '?' } else { ch }, style)
        }
    }
    fn flush(&self, old: Option<&Screen>) -> io::Result<()> {
        let mut buf = Vec::new();
        if old.is_none_or(|o| o.w != self.w || o.h != self.h) {
            write!(buf, "\x1b[2J")?
        }
        for (y, line) in self.lines.iter().enumerate() {
            if old.is_some_and(|o| o.w == self.w && o.h == self.h && o.lines[y] == *line) {
                continue;
            }
            write!(buf, "\x1b[{};1H\x1b[0m\x1b[K", y + 1)?;
            let mut prev = 0;
            let end = line
                .iter()
                .rposition(|c| *c != (' ', 0))
                .map_or(0, |n| n + 1);
            for &(ch, style) in &line[..end] {
                if prev != style {
                    let fg = [39, 36, 32, 33][(style & 3) as usize];
                    write!(buf, "\x1b[0;{fg}")?;
                    if style & BOLD != 0 {
                        write!(buf, ";1")?
                    }
                    if style & SELECT != 0 {
                        write!(buf, ";7")?
                    } else if style & MINE != 0 {
                        write!(buf, ";48;5;24")?
                    }
                    write!(buf, "m")?;
                    prev = style;
                }
                write!(buf, "{ch}")?;
            }
        }
        if !buf.is_empty() {
            let mut out = io::stdout().lock();
            out.write_all(&buf)?;
            out.write_all(b"\x1b[0m")?;
            out.flush()?
        }
        Ok(())
    }
}
fn help(s: &mut Screen, a: &Args, advanced: bool) {
    let width = 74.min(s.w - 1);
    let x = (s.w - width) / 2;
    let spare = s.h - SHORTCUTS.len() - 2;
    let banner = if spare >= 6 { 6 } else { 0 };
    let mut y = (spare - banner) / 2;
    let border = |text: &str| format!("+{text:-^n$}+", n = width - 2);
    let line = format!("|{}|", " ".repeat(width - 2));
    if banner > 0 {
        s.put(y, x, border(""), 3 | BOLD);
        for (i, [icon, user, nload]) in HELP_LOGO.iter().enumerate() {
            let row = y + i + 1;
            s.put(row, x, &line, 0);
            let mut left = x
                + (width - icon.chars().count() - 3 - user.chars().count() - nload.chars().count())
                    / 2;
            for (part, color) in [(*icon, 2), (*user, 0), (*nload, 1)] {
                let text: String = part
                    .chars()
                    .map(|c| {
                        if a.ascii {
                            match c {
                                '█' => '#',
                                '▀' => '^',
                                '▄' => '-',
                                _ => c,
                            }
                        } else {
                            c
                        }
                    })
                    .collect();
                s.put(row, left, text, color | BOLD);
                left += part.chars().count() + if color == 2 { 3 } else { 0 };
            }
        }
        y += banner;
    }
    s.put(
        y,
        x,
        border(if banner > 0 {
            " Keyboard shortcuts "
        } else {
            " usernload  |  Keyboard shortcuts "
        }),
        3 | BOLD,
    );
    let average = format!("{}s (-a SECONDS)", a.average);
    let more = [
        ["p", "Active first", "W", "Save preferences"],
        ["l", "RTT / retries", "Tab", "Help page 1"],
        ["Click", "Sort column", "Click", "Select row"],
        ["Click again", "Open details", "Right", "Back (mouse)"],
        ["Wheel", "Move / scroll", "a", "Only active users"],
        ["RX / TX", "NIC history", "%", "Group traffic share"],
        ["RTT", "Round trip (ms)", "RETX", "Retransmitted %"],
        ["--no-mouse", "Disable mouse", "e", "NFS server / socket"],
        ["--no-config", "Skip settings", "AVG", &average],
    ];
    let shortcuts = if advanced { &more } else { &SHORTCUTS };
    for (i, [k, v, k2, v2]) in shortcuts.iter().enumerate() {
        let row = y + i + 1;
        s.put(row, x, &line, 0);
        s.put(row, x + 2, k, 1 | BOLD);
        s.put(row, x + 14, v, 0);
        s.put(row, x + width / 2, k2, 1 | BOLD);
        s.put(row, x + width / 2 + 7, v2, 0);
    }
    s.put(
        y + SHORTCUTS.len() + 1,
        x,
        border(" Tab more    ? / Esc close    q or Ctrl+C quit "),
        3 | BOLD,
    );
}
fn fields(stats: Option<&Stats>, i: usize, a: &Args) -> [String; 3] {
    if let Some(r) = stats.filter(|s| s.seen) {
        [
            speed(r.low[i], a.bits),
            speed(r.high[i], a.bits),
            speed(r.total[i] as f64, false)
                .trim_end_matches("/s")
                .to_owned(),
        ]
    } else {
        std::array::from_fn(|_| "-".into())
    }
}
fn stats(s: &mut Screen, mut y: usize, rows: &[(&str, Option<&Stats>)], a: &Args) {
    s.put(
        y,
        1,
        format!(
            "{:<10}{:>13}{:>13}{:>13}{:>13}",
            "SESSION", "AVG", "MIN", "MAX", "TOTAL"
        ),
        3 | BOLD,
    );
    for (name, r) in rows {
        for (i, d) in DIR.iter().enumerate() {
            y += 1;
            let [l, h, t] = fields(*r, i, a);
            let avg = r
                .filter(|r| r.seen)
                .map(|r| speed(r.avg[i], a.bits))
                .unwrap_or_else(|| "-".into());
            s.put(
                y,
                1,
                format!(
                    "{:<10}{avg:>13}{l:>13}{h:>13}{t:>13}",
                    format!("{name} {d}")
                ),
                i as u8 + 1,
            );
        }
    }
}
#[derive(Default)]
struct State {
    uid: Option<RowId>,
    detail: bool,
    scroll: usize,
    offset: [usize; 2],
    paused: bool,
    help: bool,
    expanded: bool,
    hide_stats: bool,
    query: String,
    editing: bool,
    active: bool,
    latency: bool,
    nfs_sockets: bool,
    notice: Option<(Instant, String)>,
    hits: Vec<(usize, usize, usize, RowId)>,
    advanced: bool,
}
fn total_time(elapsed: Duration) -> String {
    let seconds = elapsed.as_secs();
    let hours = seconds / 3600;
    if hours >= 24 {
        format!("{}day{:02}h", hours / 24, hours % 24)
    } else {
        format!("{hours:02}:{:02}:{:02}", seconds / 60 % 60, seconds % 60)
    }
}

impl State {
    fn key(&mut self, k: Key, m: &mut Monitor, a: &mut Args) -> bool {
        use Key::*;
        if self.editing {
            match k {
                Esc => {
                    self.editing = false;
                    self.query.clear()
                }
                Enter => self.editing = false,
                Backspace => {
                    self.query.pop();
                }
                Char(c) if c.is_ascii() && !c.is_control() && self.query.len() < 24 => {
                    self.query.push(c)
                }
                _ => (),
            }
            return true;
        }
        if k == Char('q') {
            return false;
        }
        if k == Char('?') {
            self.help = !self.help;
            self.advanced = false;
            return true;
        }
        if self.help {
            if k == Tab {
                self.advanced = !self.advanced;
            }
            if k == Esc {
                self.help = false;
                if !self.detail {
                    self.uid = None;
                }
            }
            return true;
        }
        let groups = m.active().groups(a, &self.query, self.active);
        let ids: Vec<RowId> = groups.iter().flatten().copied().collect();
        let pos = ids.iter().position(|&id| Some(id) == self.uid);
        match k {
            Esc => {
                if self.detail {
                    self.detail = false;
                    self.uid = None;
                    self.scroll = 0;
                } else if self.active || !self.query.is_empty() {
                    self.query.clear();
                    self.uid = None;
                    self.active = false;
                    self.offset = [0; 2]
                } else {
                    self.uid = None;
                }
            }
            Char('/' | 'a') if !self.detail => {
                self.uid = None;
                self.offset = [0; 2];
                if k == Char('/') {
                    self.editing = true
                } else {
                    self.active = !self.active
                }
            }
            Enter => {
                self.scroll = 0;
                if self.detail {
                    self.detail = false
                } else {
                    self.uid = pos
                        .map(|p| ids[p])
                        .or_else(|| groups[1].first().or(ids.first()).copied());
                    self.detail = self.uid.is_some()
                }
            }
            Left | Right => {
                self.scroll = 0;
                self.offset = [0; 2];
                let n = m.views.len();
                m.index = (m.index + if k == Right { 1 } else { n - 1 }) % n
            }
            Tab if !self.detail => {
                let g = usize::from(self.uid.is_some_and(|id| groups[0].contains(&id)));
                if let Some(&uid) = groups[g].first() {
                    self.uid = Some(uid)
                }
            }
            Up | Down | Char('j' | 'k') => {
                let down = matches!(k, Down | Char('j'));
                if self.detail {
                    self.scroll = if down {
                        self.scroll + 1
                    } else {
                        self.scroll.saturating_sub(1)
                    }
                } else if !ids.is_empty() {
                    let last = ids.len() - 1;
                    self.uid = Some(
                        ids[if down {
                            pos.map_or(0, |p| last.min(p + 1))
                        } else {
                            pos.map_or(last, |p| p.saturating_sub(1))
                        }],
                    )
                }
            }
            Char('p') => {
                a.active_first = !a.active_first;
                self.offset = [0; 2]
            }
            Char('l') if self.detail => self.latency = !self.latency,
            Char('W') => {
                let msg = match crate::config::save(a) {
                    Ok(()) => "Preferences saved".to_string(),
                    Err(e) => format!("Save failed: {e}"),
                };
                self.notice = Some((Instant::now(), msg))
            }
            Char('e') if self.uid == Some(NFS) && self.detail => {
                self.nfs_sockets = !self.nfs_sockets;
                self.scroll = 0;
            }
            Char('t') if self.detail => self.hide_stats = !self.hide_stats,
            Char('t') => self.expanded = !self.expanded,
            Char('h') => a.highlight = !a.highlight,
            Char('b') => a.bits = !a.bits,
            Char('g') => m.views[m.index].reset(a),
            Char('m') => {
                a.scale = match a.scale {
                    Scale::Shared => Scale::Auto,
                    Scale::Auto => Scale::Log,
                    Scale::Log => Scale::Shared,
                }
            }
            Char(c @ ('s' | 'u' | 'd' | 'n' | 'c')) => {
                a.sort = match c {
                    'u' => Sort::Up,
                    'd' => Sort::Down,
                    'n' => Sort::User,
                    'c' => Sort::Connections,
                    _ => match a.sort {
                        Sort::Down => Sort::Up,
                        Sort::Up => Sort::Connections,
                        Sort::Connections => Sort::User,
                        Sort::User => Sort::Down,
                    },
                };
                a.order = None;
                self.offset = [0; 2];
            }
            Char('r') => {
                a.order = Some(if a.desc() { Order::Asc } else { Order::Desc });
                self.offset = [0; 2]
            }
            Char(' ') => {
                self.paused = !self.paused;
                if !self.paused {
                    m.resume()
                }
            }
            Char('[' | ']') => {
                a.interval = (a.interval * if k == Char(']') { 2. } else { 0.5 }).clamp(0.25, 60.)
            }
            _ => (),
        }
        true
    }
    fn mouse(&mut self, ev: MouseEvent, m: &mut Monitor, a: &mut Args) {
        if self.editing || self.help || a.no_mouse {
            return;
        }
        let (x, y) = (ev.column as usize, ev.row as usize);
        match ev.kind {
            MouseEventKind::ScrollDown => {
                self.key(Key::Down, m, a);
            }
            MouseEventKind::ScrollUp => {
                self.key(Key::Up, m, a);
            }
            MouseEventKind::Down(MouseButton::Right) if self.detail => self.detail = false,
            MouseEventKind::Down(MouseButton::Left) if !self.detail => {
                if let Some(&(_, _, _, id)) = self
                    .hits
                    .iter()
                    .find(|&&(line, start, end, _)| y == line && x >= start && x < end)
                {
                    if y == 3 {
                        let field =
                            [Sort::User, Sort::Down, Sort::Up, Sort::Connections][id as usize];
                        if a.sort == field {
                            self.key(Key::Char('r'), m, a);
                        } else {
                            a.sort = field;
                            a.order = None;
                            self.offset = [0; 2];
                        }
                    } else {
                        self.detail = self.uid == Some(id);
                        self.uid = Some(id);
                        self.scroll = 0;
                    }
                }
            }
            _ => (),
        }
    }
    fn draw(&mut self, s: &mut Screen, m: &Monitor, a: &Args, time: &str, host: &str) {
        let (w, h) = (s.w, s.h);
        self.hits.clear();
        if w < 64 || h < 11 {
            s.put(0, 0, "Resize to 64 x 11 or larger. q: quit", 0);
            return;
        }
        let state = if self.paused {
            "PAUSED"
        } else if m.samples < 2 {
            "sampling"
        } else {
            "LIVE"
        };
        let version = concat!("v", env!("CARGO_PKG_VERSION"));
        let version_x = w.saturating_sub(version.len() + 2);
        let status_x = version_x.saturating_sub(state.len() + 2);
        let clock_x = status_x.saturating_sub(time.len() + 2);
        let duration = total_time(m.active().elapsed);
        let elapsed = if clock_x >= duration.len() + 30 {
            format!("TOTAL {duration}")
        } else {
            format!("+{duration}")
        };
        let elapsed_x = clock_x.saturating_sub(elapsed.len() + 2);
        let available = elapsed_x.saturating_sub(3);
        let interface = &m.devices.names[m.index];
        let position = format!("{}/{}", m.index + 1, m.views.len());
        let mut title = format!("usernload  < {interface} >  {position}");
        if title.chars().count() > available {
            title = format!("usernload <{interface}> {position}");
            if title.chars().count() > available {
                title = format!("<{interface}> {position}");
                if title.chars().count() > available {
                    let limit = available.saturating_sub(position.len() + 2);
                    title = format!("{interface:.limit$}~ {position}");
                }
            }
        } else if w >= 86 {
            let with_host = format!("{title}   {host:.16}");
            if with_host.chars().count() <= available {
                title = with_host;
            }
        }
        s.put(
            0,
            1,
            title.chars().take(available).collect::<String>(),
            1 | BOLD,
        );
        s.put(0, elapsed_x, elapsed, 2 | BOLD);
        s.put(0, clock_x, time, 3 | BOLD);
        s.put(0, status_x, state, 3 | BOLD);
        s.put(0, version_x, version, 1 | BOLD);
        if self.detail {
            self.details(s, m, a)
        } else {
            self.overview(s, m, a)
        }
        if self.help {
            help(s, a, self.advanced)
        } else if let Some((t, msg)) = &self.notice {
            if t.elapsed().as_secs() < 3 {
                s.put(h - 1, 1, format!("{msg:<w$}"), 3 | BOLD)
            }
        }
    }
    fn details(&mut self, s: &mut Screen, m: &Monitor, a: &Args) {
        let (w, h) = (s.w, s.h);
        let v = m.active();
        let uid = self.uid.unwrap();
        let row = v.rows.get(&uid);
        let name = if uid == NFS {
            "NFS".to_owned()
        } else {
            let name = row
                .map(|r| r.name.clone())
                .unwrap_or_else(|| model::username(uid as u32));
            format!("{name}   UID {uid}")
        };
        let mut entries: Vec<_> = v.links.iter().filter(|(k, _)| v.owner(k) == uid).collect();
        entries.sort_by(|(k1, b1), (k2, b2)| {
            (b2[0] + b2[1]).total_cmp(&(b1[0] + b1[1])).then(k1.cmp(k2))
        });
        let count = entries.len();
        s.put(
            1,
            1,
            format!("{name}   |   {count} TCP   |   m: {}", a.scale.label()),
            3 | BOLD,
        );
        for (i, d) in DIR.iter().enumerate() {
            let rate = row.map_or(0., |r| r.rate[i]);
            s.put(
                2 + i,
                1,
                format!("{d:<4} {:>12}", speed(rate, a.bits)),
                (i as u8 + 1) | BOLD,
            );
            s.put(
                2 + i,
                20,
                v.graph(uid, i, (w - 22).min(a.history), a),
                i as u8 + 1,
            );
        }
        let extra = if self.hide_stats {
            0
        } else {
            stats(
                s,
                4,
                &[(
                    if uid == NFS { "NFS" } else { "USER" },
                    row.map(|r| &r.stats),
                )],
                a,
            );
            3
        };
        let slots = h - 7 - extra;
        if uid == NFS && !self.nfs_sockets {
            let servers = v.nfs_rates();
            let n = servers.len();
            self.scroll = self.scroll.min(n.saturating_sub(slots));
            let range = if n == 0 {
                "no active connections".to_string()
            } else {
                format!("{}-{} / {n}", self.scroll + 1, (self.scroll + slots).min(n))
            };
            s.put(
                4 + extra,
                1,
                format!(
                    "{:-<width$}",
                    format!("NFS servers   {range}  "),
                    width = w - 3
                ),
                3,
            );
            let y = 5 + extra;
            s.put(y, 1, "SERVER:PORT", BOLD);
            s.put(y, w - 34, " CONN", BOLD);
            s.put(y, w - 27, "        DOWN", 1 | BOLD);
            s.put(y, w - 14, "          UP", 2 | BOLD);
            for (i, (ep, rates, count)) in servers.iter().skip(self.scroll).take(slots).enumerate()
            {
                let y = y + 1 + i;
                let mut label = ep.to_string();
                if label.len() > w - 36 {
                    label = format!("{}...{}", &label[..10], &label[label.len() - (w - 49)..]);
                }
                s.put(y, 1, label, 0);
                s.put(y, w - 34, format!("{count:>5}"), 0);
                s.put(y, w - 27, format!("{:>12}", speed(rates[0], a.bits)), 1);
                s.put(y, w - 14, format!("{:>12}", speed(rates[1], a.bits)), 2);
            }
            s.put(
                h - 1,
                1,
                "Esc back  e sockets  j/k scroll  b units  ? help  q quit",
                3,
            );
            return;
        }
        self.scroll = self.scroll.min(count.saturating_sub(slots));
        let label = if count > 0 {
            format!(
                "{}-{} / {count}",
                self.scroll + 1,
                (self.scroll + slots).min(count)
            )
        } else {
            "no active sockets".into()
        };
        s.put(
            4 + extra,
            1,
            format!(
                "{:-<n$}",
                format!("TCP by total rate   {label}  "),
                n = w - 3
            ),
            3,
        );
        let pid = if w >= 84 { 25.min(w - 70) } else { 0 };
        let both = w >= 106;
        let peer = w - 37 - pid - if both { 20 } else { 0 };
        let qx = if both { w - 47 } else { w - 27 };
        let show_q = both || self.latency;
        let y = 5 + extra;
        s.put(y, 1, "L.PORT", BOLD);
        s.put(y, 9, "REMOTE ENDPOINT", BOLD);
        if pid > 0 {
            s.put(y, 9 + peer, "PID / PROCESS", BOLD)
        }
        if show_q {
            s.put(y, qx, "    RTT ms     RETX%", 3 | BOLD);
        }
        if both || !self.latency {
            for (i, dir) in DIR.iter().enumerate() {
                s.put(
                    y,
                    w - 27 + 13 * i,
                    format!("{dir:>12}"),
                    (i as u8 + 1) | BOLD,
                )
            }
        }
        for (idx, (key, r)) in entries.iter().skip(self.scroll).take(slots).enumerate() {
            let y = y + idx + 1;
            let port = key.local.rsplit(':').next().unwrap_or("-");
            s.put(y, 1, format!("{port:>6}"), 0);
            let remote = &key.remote;
            if remote.chars().count() >= peer {
                let prefix: String = remote.chars().take(9).collect();
                let suffix: String = remote
                    .chars()
                    .skip(remote.chars().count() - (peer - 13))
                    .collect();
                s.put(y, 9, format!("{prefix}...{suffix}"), 0)
            } else {
                s.put(y, 9, remote, 0)
            }
            if pid > 0 {
                s.put(
                    y,
                    9 + peer,
                    m.processes
                        .get(*key)
                        .map_or("-", String::as_str)
                        .chars()
                        .take(pid - 1)
                        .collect::<String>(),
                    0,
                )
            }
            if show_q {
                let q = m.quality.get(*key).copied().unwrap_or_default();
                let fmt =
                    |x: Option<f64>| x.map(|v| format!("{v:.2}")).unwrap_or_else(|| "-".into());
                s.put(
                    y,
                    qx,
                    format!("{:>10}{:>10}", fmt(q.rtt_ms), fmt(q.retrans_pct)),
                    3,
                );
            }
            if both || !self.latency {
                for i in 0..2 {
                    s.put(
                        y,
                        w - 27 + 13 * i,
                        format!("{:>12}", speed(r[i], a.bits)),
                        i as u8 + 1,
                    )
                }
            }
        }
        s.put(
            h - 1,
            1,
            if uid == NFS {
                "Esc back  e servers  j/k scroll  l rates/RTT  ? help  q quit"
            } else if !both {
                "Esc back  j/k scroll  l rates/RTT  b units  ? help  q quit"
            } else if w >= 74 {
                "Esc/Enter back  j/k scroll  < > NIC  b units  t stats  ? help  q quit"
            } else {
                "Esc back  j/k scroll  < > NIC  b units  ? help  q quit"
            },
            3,
        )
    }
    fn overview(&mut self, s: &mut Screen, m: &Monitor, a: &Args) {
        let v = m.active();
        let (w, h) = (s.w, s.h);
        let name = (w / 6).clamp(10, 22).min(w - 55);
        let step = if w < 71 { 12 } else { 13 };
        let field = step - 1;
        let dx = name + 1;
        let ux = dx + step;
        let avg_x = ux + step;
        let cx = avg_x + 2 * step;
        let wide = self.expanded && w >= 176;
        let stacked = self.expanded && !wide && h >= 15;
        let stride = if stacked { 3 } else { 1 };
        let shares = w >= 102 && (!wide || w >= 190);
        let stats_x = cx + 7 + if shares { 14 } else { 0 };
        for (i, (start, end)) in [(1, dx), (dx, ux), (ux, avg_x), (cx, cx + 6)]
            .into_iter()
            .enumerate()
        {
            self.hits.push((3, start, end, i as RowId));
        }
        if shares {
            s.put(3, cx + 6, "  DOWN%", 1 | BOLD);
            s.put(3, cx + 13, "    UP%", 2 | BOLD);
        }
        let gx = stats_x + if wide { 80 } else { 0 };
        let width = a.history.min(w.saturating_sub(gx + 4) / 2);
        let width = if width >= 4 { width } else { 0 };
        let tx = gx + width + 2;
        let fmt = |x| speed(x, a.bits);
        s.put(1, 1, "NIC", BOLD);
        s.put(1, 6, format!("RX {:>12}", fmt(v.nic[0])), 1 | BOLD);
        s.put(1, 24, format!("TX {:>12}", fmt(v.nic[1])), 2 | BOLD);
        s.put(1, 42, format!("every {}s", a.interval), 0);
        if w >= 72 {
            let hist = a.history.min((w - 62) / 2);
            for (i, d) in ["RX", "TX"].iter().enumerate() {
                let x = 54 + i * (hist + 5);
                s.put(1, x, d, (i as u8 + 1) | BOLD);
                s.put(1, x + 3, v.nic_graph(i, hist, a), i as u8 + 1);
            }
        }
        let groups = v.groups(a, &self.query, self.active);
        let filtering = self.active || self.editing || !self.query.is_empty();
        if filtering {
            let label = if self.active { "ACTIVE" } else { "ALL" };
            let suffix = if self.editing { "_" } else { "" };
            s.put(
                2,
                1,
                format!(
                    "{label}  /{}{suffix}  {}/{} users",
                    self.query,
                    groups[0].len() + groups[1].len(),
                    v.visible_users()
                ),
                3 | BOLD,
            )
        } else if self.expanded {
            let limits = match (a.rx_max > 0., a.tx_max > 0.) {
                (true, true) => " fixed",
                (false, false) => "",
                _ => " mixed",
            };
            let smooth = if a.smooth == 0. {
                "raw".into()
            } else {
                format!("EMA {}s", a.smooth)
            };
            s.put(
                2,
                1,
                format!(
                    "TCP {} {} | m: {}{limits} | {width} pts  {smooth}",
                    format!("{:?}", a.sort).to_lowercase(),
                    if a.desc() { "desc" } else { "asc" },
                    a.scale.label()
                ),
                0,
            );
        }
        if a.active_first {
            s.put(2, w - 15, " ACTIVE FIRST", 3 | BOLD);
        }
        for (x, label, sort, color) in [
            (1, "USER", Sort::User, 0),
            (dx, "DOWN", Sort::Down, 1),
            (ux, "UP", Sort::Up, 2),
            (cx, "CONN", Sort::Connections, 0),
        ] {
            let mark = if a.sort != sort {
                ""
            } else {
                match (a.ascii, a.desc()) {
                    (true, true) => "v",
                    (true, false) => "^",
                    (false, true) => "↓",
                    _ => "↑",
                }
            };
            let n = if x == 1 {
                0
            } else if x == cx {
                5
            } else {
                field
            };
            s.put(
                3,
                x,
                format!("{:>n$}", format!("{label}{mark}")),
                color | BOLD,
            );
        }
        for (i, d) in DIR.iter().enumerate() {
            s.put(
                3,
                avg_x + i * step,
                format!("{:>field$}", format!("{d} AVG")),
                (i as u8 + 1) | BOLD,
            );
            if wide {
                for (j, key) in ["MIN", "MAX", "TOTAL"].iter().enumerate() {
                    s.put(
                        3,
                        stats_x + 39 * i + 13 * j,
                        format!("{:>13}", format!("{d} {key}")),
                        (i as u8 + 1) | BOLD,
                    )
                }
            }
            let text = if width >= 12 {
                format!("{d} HISTORY")
            } else {
                d.to_string()
            };
            s.put(
                3,
                [gx, tx][i],
                &text[..width.min(text.len())],
                (i as u8 + 1) | BOLD,
            )
        }
        let my_uid = unsafe { libc::getuid() };
        let selected = self.uid;
        let row = |s: &mut Screen, y: usize, uid: RowId| {
            let total = uid == TOTAL;
            let r = if total { &v.total } else { &v.rows[&uid] };
            let mine = a.highlight && uid == RowId::from(my_uid);
            let style = if total {
                BOLD
            } else if selected == Some(uid) {
                SELECT
            } else if mine {
                MINE | BOLD
            } else {
                0
            };
            if style & (SELECT | MINE) != 0 {
                s.put(y, 0, " ".repeat(w - 1), style)
            }
            let label = if total { "TOTAL TCP" } else { &r.name };
            s.put(
                y,
                1,
                label.chars().take(name).collect::<String>(),
                style | if total { 3 } else { 0 },
            );
            s.put(y, cx, format!("{:>5}", r.count), style);
            for (i, d) in DIR.iter().enumerate() {
                let color = style | (i as u8 + 1);
                if shares && !total {
                    let denominator = v.group_rates[r.group][i];
                    let amount = if denominator > 0. {
                        format!("{:.1}%", 100. * r.rate[i] / denominator)
                    } else {
                        "-".into()
                    };
                    s.put(y, cx + 6 + 7 * i, format!("{amount:>7}"), color);
                }
                s.put(y, [dx, ux][i], format!("{:>field$}", fmt(r.rate[i])), color);
                let avg = if r.stats.seen {
                    fmt(r.stats.avg[i])
                } else {
                    "-".into()
                };
                s.put(y, avg_x + i * step, format!("{avg:>field$}"), color);
                s.put(y, [gx, tx][i], v.graph(uid, i, width, a), color);
                if wide || stacked && !total {
                    let [l, h, t] = fields(Some(&r.stats), i, a);
                    if wide {
                        s.put(y, stats_x + i * 39, format!("{l:>13}{h:>13}{t:>13}"), color)
                    } else {
                        let line = format!("  {d:<4}  MIN {l:>12}  MAX {h:>12}  TOTAL {t:>12}");
                        s.put(y + i + 1, 0, format!("{line:<n$}", n = w - 1), color)
                    }
                }
            }
        };
        let focus = self
            .uid
            .and_then(|uid| groups.iter().position(|g| g.contains(&uid)));
        let extra = if self.expanded && h >= 14 + 2 * stride {
            stats(
                s,
                h - 8,
                &[
                    ("NIC", Some(&v.nic_history.stats)),
                    ("TCP", Some(&v.total.stats)),
                ],
                a,
            );
            5
        } else {
            0
        };
        let space = (h - 9 - extra) / stride;
        let system = groups[0]
            .len()
            .min(1.max(space / 3).max(space.saturating_sub(groups[1].len())));
        let mut y = 4;
        for (idx, group) in groups.iter().enumerate() {
            let slots = if idx == 0 { system } else { space - system };
            let start = &mut self.offset[idx];
            if let Some(pos) = group.iter().position(|&id| Some(id) == self.uid) {
                *start = (*start).min(pos).max((pos + 1).saturating_sub(slots))
            }
            *start = (*start).min(group.len().saturating_sub(slots));
            let mut title = format!(
                "{}{}  {}",
                if focus == Some(idx) { "> " } else { "  " },
                ["SYSTEM", "USERS"][idx],
                group.len()
            );
            if group.len() > slots {
                title.push_str(&format!("   {}-{}", *start + 1, *start + slots))
            }
            let show = !group.is_empty() && w >= title.len() + 42;
            s.put(
                y,
                1,
                format!("{:-<n$}", title + "  ", n = w - 3),
                if focus == Some(idx) { 3 } else { 0 },
            );
            if show {
                for (i, d) in DIR.iter().enumerate() {
                    let sum = group.iter().map(|u| v.rows[u].rate[i]).sum();
                    s.put(
                        y,
                        w - 40 + 19 * i,
                        format!(" {d:>4} {:>12} ", fmt(sum)),
                        (i as u8 + 1) | BOLD,
                    )
                }
            }
            y += 1;
            for &uid in group.iter().skip(*start).take(slots) {
                for line in y..y + stride {
                    self.hits.push((line, 0, w, uid));
                }
                row(s, y, uid);
                y += stride
            }
        }
        s.put(h - 3, 1, "-".repeat(w - 3), 0);
        row(s, h - 2, TOTAL);
        let full = "Left/Right NIC  j/k select  Enter details  t stats  / filter  ? help  q quit";
        s.put(
            h - 1,
            1,
            if self.editing {
                "Type name or UID    Enter apply    Esc clear"
            } else if filtering {
                "Enter details  / filter  a active  Esc clear  ? help  q quit"
            } else if w < full.len() + 3 {
                "j/k select  Enter view  t stats  / filter  ? help  q quit"
            } else {
                full
            },
            3,
        )
    }
}
impl Scale {
    fn label(self) -> &'static str {
        match self {
            Scale::Auto => "auto",
            Scale::Shared => "shared",
            Scale::Log => "log",
        }
    }
}
struct Terminal(bool);
impl Drop for Terminal {
    fn drop(&mut self) {
        if self.0 {
            let _ = execute!(io::stdout(), event::DisableMouseCapture);
        }
        let _ = execute!(io::stdout(), Show, LeaveAlternateScreen);
        let _ = terminal::disable_raw_mode();
    }
}
pub fn interactive(m: &mut Monitor, a: &mut Args) -> io::Result<()> {
    let host = std::fs::read_to_string("/proc/sys/kernel/hostname").unwrap_or_default();
    let host = host.trim().split('.').next().unwrap_or("");
    terminal::enable_raw_mode()?;
    let _terminal = Terminal(!a.no_mouse);
    execute!(io::stdout(), EnterAlternateScreen, Hide)?;
    if !a.no_mouse {
        // Button presses and wheel only. Avoid continuous motion events.
        io::stdout().write_all(b"\x1b[?1000h\x1b[?1006h")?;
    }
    use std::sync::mpsc;
    let (requests, worker) = mpsc::sync_channel::<model::Request>(1);
    let (sender, results) = mpsc::channel();
    std::thread::spawn(move || {
        for request in worker {
            if sender.send(request.collect()).is_err() {
                break;
            }
        }
    });
    let mut state = State::default();
    let mut due = Instant::now();
    let mut previous = None;
    let mut pending = false;
    let mut discard = false;
    let mut redraw = true;
    loop {
        if pending {
            match results.try_recv() {
                Ok(result) => {
                    pending = false;
                    if !discard {
                        m.apply(result?, a);
                        redraw = true;
                    }
                    discard = false;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    return Err(io::Error::other("sampling thread stopped"))
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        let now = Instant::now();
        if !state.paused && !pending && now >= due {
            requests
                .send(m.request(a, state.detail))
                .map_err(|_| io::Error::other("sampling thread stopped"))?;
            pending = true;
            due = now + a.delay();
        }
        if state
            .notice
            .as_ref()
            .is_some_and(|(t, _)| t.elapsed() >= Duration::from_secs(3))
        {
            state.notice = None;
            redraw = true;
        }
        if redraw {
            let (w, h) = terminal::size()?;
            let mut screen = Screen::new(w as usize, h as usize);
            state.draw(&mut screen, m, a, &clock(), host);
            screen.flush(previous.as_ref())?;
            previous = Some(screen);
            redraw = false;
        }
        let wait = if pending {
            Duration::from_millis(20)
        } else if state.paused {
            Duration::from_secs(1)
        } else {
            due.saturating_duration_since(Instant::now())
                .min(Duration::from_secs(1))
        };
        if !event::poll(wait)? {
            continue;
        }
        let was_paused = state.paused;
        let was_detail = state.detail;
        let interval = a.interval;
        match event::read()? {
            Event::Key(ev) if ev.kind != KeyEventKind::Release => {
                if ev.modifiers.contains(KeyModifiers::CONTROL) && ev.code == Key::Char('c')
                    || !state.key(ev.code, m, a)
                {
                    break;
                }
            }
            Event::Mouse(ev) => state.mouse(ev, m, a),
            Event::Resize(_, _) => previous = None,
            _ => continue,
        }
        redraw = true;
        if state.paused && pending {
            discard = true
        }
        if was_paused && !state.paused
            || interval != a.interval
            || !was_detail && state.detail && m.process_time.is_none()
        {
            due = Instant::now()
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
