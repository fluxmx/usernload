use super::*;
use crate::{
    model::{Snapshot, View},
    net::{Devices, Key as SocketKey},
};
use clap::Parser;

fn fixture() -> (Args, Monitor) {
    let a = Args::parse_from([
        "usernload",
        "-i",
        "eth0",
        "--smooth",
        "1",
        "--uid-min",
        "1000",
    ]);
    let devices = Devices {
        names: vec!["all".into(), "eth0".into(), "lo".into()],
        owners: Default::default(),
    };
    let m = Monitor {
        devices,
        views: (0..3).map(|_| View::default()).collect(),
        index: 1,
        samples: 0,
        processes: Default::default(),
        diag: true,
        quality: Default::default(),
        process_time: None,
    };
    (a, m)
}
fn synthetic(m: &mut Monitor, a: &Args, t: u64, start: Instant, counters: &mut Snapshot) {
    let names = [(0, "root"), (1001, "alice"), (1002, "bob")];
    for (j, (uid, _)) in names.iter().enumerate() {
        let count = [2, 11, 4][j];
        for k in 0..count {
            let key = SocketKey {
                uid: *uid,
                cookie: k.to_string(),
                local: format!("192.0.2.1:{}", 51000 + 100 * j + k),
                remote: format!("203.0.113.{}:443", 1 + k),
            };
            m.quality.insert(
                key.clone(),
                crate::net::Quality {
                    rtt_ms: Some(4.2 + 1.3 * k as f64),
                    retrans_pct: Some(if k == 10 { 0.27 } else { 0. }),
                },
            );
            m.processes
                .insert(key.clone(), format!("{}/worker", 2200 + j));
            let pair = counters.entry(key).or_default();
            let t = t as f64;
            let down = [5., 70., 28.][j]
                * (1. + 0.41 * (t * 0.55 + j as f64 * 2.).sin() + 0.17 * (t * 1.3).sin());
            let up = [130., 4., 35.][j] * (1. + 0.46 * (t * 0.71 - j as f64 * 2.).sin());
            pair[0] += (down * 1e6 * (k + 1) as f64 * 2. / (count * (count + 1)) as f64) as u64;
            pair[1] += (up * 1e6 * (count - k) as f64 * 2. / (count * (count + 1)) as f64) as u64;
        }
    }
    let nic = std::array::from_fn(|i| {
        (counters.values().map(|p| p[i]).sum::<u64>() as f64 * 1.04) as u64
    });
    let v = &mut m.views[m.index];
    v.update(start + Duration::from_secs(t), counters.clone(), nic, a);
    for (uid, name) in names {
        if let Some(row) = v.rows.get_mut(&RowId::from(uid)) {
            row.name = name.into();
            row.group = usize::from(uid > 0);
        }
    }
    m.samples += 1;
}
fn text(s: &Screen) -> String {
    s.lines
        .iter()
        .map(|r| r.iter().map(|c| c.0).collect::<String>())
        .collect::<Vec<_>>()
        .join("\n")
}
#[test]
fn demo_frames() {
    let (mut a, mut m) = fixture();
    let mut state = State::default();
    let start = Instant::now();
    let mut counters = Snapshot::new();
    let mut frames = Vec::new();
    m.views[1].servers=std::sync::Arc::new(crate::nfs::Servers::parse(
        "1 2 - nfs4 nas:/a rw,proto=tcp,addr=192.0.2.11\n1 3 - nfs4 nas:/b rw,proto=tcp,addr=192.0.2.12",""));
    for t in 0..78 {
        for (server, rx) in [(11, 34_000_000), (12, 21_000_000)] {
            let key = SocketKey {
                uid: 0,
                cookie: format!("nfs{server}"),
                local: format!("192.0.2.1:8{server}"),
                remote: format!("192.0.2.{server}:2049"),
            };
            let pair = counters.entry(key).or_default();
            pair[0] += rx * (4 + t % 5) / 5;
            pair[1] += rx / 40;
        }
        synthetic(&mut m, &a, t, start, &mut counters);
        if t < 30 {
            continue;
        }
        match t {
            72 => {
                state.key(Key::Esc, &mut m, &mut a);
                state.key(Key::Down, &mut m, &mut a);
                state.key(Key::Enter, &mut m, &mut a);
            }
            66 => {
                state.key(Key::Tab, &mut m, &mut a);
            }
            34 | 37 => {
                state.key(Key::Char('t'), &mut m, &mut a);
                if t == 37 {
                    state.key(Key::Char('/'), &mut m, &mut a);
                }
            }
            38..=40 => {
                state.key(
                    Key::Char(['a', 'l', 'i'][(t - 38) as usize]),
                    &mut m,
                    &mut a,
                );
            }
            42 | 45 => {
                state.key(Key::Enter, &mut m, &mut a);
            }
            43 => {
                state.key(Key::Down, &mut m, &mut a);
            }
            54 => {
                for k in [Key::Esc, Key::Esc, Key::Char('b')] {
                    state.key(k, &mut m, &mut a);
                }
            }
            60 => {
                state.key(Key::Char('b'), &mut m, &mut a);
                state.key(Key::Char('?'), &mut m, &mut a);
            }
            _ => (),
        }
        let mut screen = Screen::new(116, 26);
        state.draw(
            &mut screen,
            &m,
            &a,
            &format!("2026-01-05 12:{:02}:{:02}", t / 60, t % 60),
            "demo",
        );
        let label = match t {
            30..=33 => "DOWN AVG",
            34..=36 => "SESSION",
            37..=41 => "Type name",
            42..=44 => "/ali",
            45..=53 => "PID / PROCESS",
            54..=59 => "bps",
            60..=71 => "Keyboard shortcuts",
            _ => "NFS servers",
        };
        assert!(text(&screen).contains(label));
        if state.detail && state.uid != Some(NFS) {
            assert!(text(&screen).contains("203.0.113.11:443"));
            assert!(text(&screen).contains("2201/worker"));
        }
        frames.push(screen.lines);
    }
    assert_eq!(frames.len(), 48);
    if let Some(path) = std::env::var_os("USERNLOAD_DEMO_FRAMES") {
        serde_json::to_writer(std::fs::File::create(path).unwrap(), &frames).unwrap();
    }
}
#[test]
fn sizes_and_keys() {
    let (mut a, mut m) = fixture();
    let mut state = State::default();
    let t = Instant::now();
    let mut c = Snapshot::new();
    for i in 0..2 {
        synthetic(&mut m, &a, i, t, &mut c)
    }
    for (w, h) in [
        (1, 1),
        (63, 10),
        (64, 11),
        (64, 17),
        (84, 15),
        (149, 20),
        (150, 16),
        (200, 48),
    ] {
        for detail in [false, true] {
            for ascii in [false, true] {
                a.ascii = ascii;
                state.detail = detail;
                state.uid = Some(1001);
                state.help = true;
                let mut s = Screen::new(w, h);
                state.draw(&mut s, &m, &a, "2026-01-05 12:00:00", "demo");
                let output = text(&s);
                if w >= 64 {
                    assert!(output.contains("Keyboard shortcuts"));
                    assert!(output.contains("Cycle / reverse sort"));
                    assert!(output.contains("Interval x0.5 / x2"));
                    if h >= 17 {
                        assert!(
                            output.contains(if a.ascii { "^#" } else { "▄███▄" })
                                || ascii && output.contains("###")
                        )
                    }
                    if a.ascii {
                        assert!(output.is_ascii())
                    }
                }
            }
        }
    }
    state = State::default();
    for k in "durcmbthga".chars() {
        assert!(state.key(Key::Char(k), &mut m, &mut a))
    }
    assert_eq!(a.sort, Sort::Connections);
    assert!(a.bits && a.highlight && state.expanded && state.active);
    state.key(Key::Right, &mut m, &mut a);
    assert_eq!(m.index, 2);
    state.key(Key::Left, &mut m, &mut a);
    assert_eq!(m.index, 1);
    state.key(Key::Char(' '), &mut m, &mut a);
    assert!(state.paused);
    state.key(Key::Char(' '), &mut m, &mut a);
    assert!(!state.paused);
}

#[test]
fn mouse_and_network_columns() {
    let (mut a, mut m) = fixture();
    let now = Instant::now();
    let mut counters = Snapshot::new();
    for i in 0..2 {
        synthetic(&mut m, &a, i, now, &mut counters);
    }
    let mut state = State::default();
    let mut s = Screen::new(116, 23);
    state.draw(&mut s, &m, &a, "2026-01-05 12:00:00", "demo");
    assert!(text(&s).contains("DOWN%"));
    let click = |column, row| MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column,
        row,
        modifiers: KeyModifiers::NONE,
    };
    state.mouse(click(29, 3), &mut m, &mut a);
    assert_eq!(a.sort, Sort::Down);
    assert!(a.desc());
    state.mouse(click(29, 3), &mut m, &mut a);
    assert!(!a.desc());
    state.draw(&mut s, &m, &a, "2026-01-05 12:00:00", "demo");
    let y = state.hits.iter().find(|hit| hit.3 == 1001).unwrap().0 as u16;
    state.mouse(click(4, y), &mut m, &mut a);
    assert_eq!(state.uid, Some(1001));
    state.mouse(click(4, y), &mut m, &mut a);
    assert!(state.detail);
    for w in [64, 84, 105, 106, 116, 160] {
        let mut s = Screen::new(w, 23);
        state.latency = true;
        state.draw(&mut s, &m, &a, "2026-01-05 12:00:00", "demo");
        let output = text(&s);
        assert!(output.contains("RTT ms") && output.contains("0.27"));
        assert!(output.contains("203.0.113.11:443"));
    }
    state.mouse(
        MouseEvent {
            kind: MouseEventKind::ScrollDown,
            ..click(1, 1)
        },
        &mut m,
        &mut a,
    );
    assert_eq!(state.scroll, 1);
    state.mouse(
        MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Right),
            ..click(1, 1)
        },
        &mut m,
        &mut a,
    );
    assert!(!state.detail);
    assert!(!m.active().nic_graph(0, 8, &a).trim().is_empty());
}

#[test]
fn escape_clears_group_marker() {
    let (mut a, mut m) = fixture();
    let t = Instant::now();
    let mut c = Snapshot::new();
    for i in 0..2 {
        synthetic(&mut m, &a, i, t, &mut c)
    }
    let mut state = State::default();
    let draw = |state: &mut State, m: &Monitor, a: &Args| {
        let mut s = Screen::new(116, 26);
        state.draw(&mut s, m, a, "2026-01-05 12:00:00", "demo");
        text(&s)
    };
    for key in [Key::Down, Key::Up] {
        let screen = draw(&mut state, &m, &a);
        assert!(!screen.contains("> SYSTEM") && !screen.contains("> USERS"));
        state.key(key, &mut m, &mut a);
        assert!(draw(&mut state, &m, &a).contains(if key == Key::Down {
            "> SYSTEM"
        } else {
            "> USERS"
        }));
        assert!(state.key(Key::Esc, &mut m, &mut a));
        assert_eq!(state.uid, None);
    }
    for k in [
        Key::Char('/'),
        Key::Char('a'),
        Key::Enter,
        Key::Down,
        Key::Enter,
        Key::Esc,
    ] {
        assert!(state.key(k, &mut m, &mut a));
    }
    assert!(!state.detail && state.uid.is_none());
    assert!(!draw(&mut state, &m, &a).contains("> USERS"));
    state.key(Key::Down, &mut m, &mut a);
    state.key(Key::Esc, &mut m, &mut a);
    assert!(state.query.is_empty() && state.uid.is_none());
    for _ in 0..3 {
        assert!(state.key(Key::Esc, &mut m, &mut a));
    }
    assert!(!state.key(Key::Char('q'), &mut m, &mut a));
}

#[test]
fn shares_use_full_group_even_when_filtered() {
    let (a, mut m) = fixture();
    let t = Instant::now();
    let mut counters = Snapshot::new();
    for i in 0..2 {
        synthetic(&mut m, &a, i, t, &mut counters);
    }
    let mut state = State::default();
    let mut s = Screen::new(116, 26);
    state.draw(&mut s, &m, &a, "2026-01-05 12:00:00", "demo");
    let screen = text(&s);
    let root = screen
        .lines()
        .find(|l| l.trim_start().starts_with("root "))
        .unwrap();
    assert_eq!(root.matches("100.0%").count(), 2);
    state.query = "alice".into();
    let mut s = Screen::new(116, 26);
    state.draw(&mut s, &m, &a, "2026-01-05 12:00:00", "demo");
    let screen = text(&s);
    let alice = screen
        .lines()
        .find(|l| l.trim_start().starts_with("alice "))
        .unwrap();
    for i in 0..2 {
        let rates = &m.active().rows;
        let share = 100. * rates[&1001].rate[i] / (rates[&1001].rate[i] + rates[&1002].rate[i]);
        assert!(alice.contains(&format!("{share:.1}%")));
    }
    assert!(!screen
        .lines()
        .find(|l| l.contains("TOTAL TCP"))
        .unwrap()
        .contains('%'));
}

#[test]
fn total_time_switches_to_days() {
    for (seconds, expected) in [
        (0, "00:00:00"),
        (86399, "23:59:59"),
        (86400, "1day00h"),
        (12 * 86400 + 3 * 3600 + 59, "12day03h"),
    ] {
        assert_eq!(total_time(Duration::from_secs(seconds)), expected);
    }
}

#[test]
fn timestamp_and_version_stay_visible_at_top_right() {
    let (a, mut m) = fixture();
    let version = concat!("v", env!("CARGO_PKG_VERSION"));
    m.views[1].elapsed = Duration::from_secs(90061);
    for (w, name) in [
        (64, "eth0"),
        (64, "long-interface0"),
        (116, "eth0"),
        (116, "long-interface0"),
    ] {
        m.devices.names[1] = name.into();
        for (samples, paused, status) in [
            (0, false, "sampling"),
            (2, false, "LIVE"),
            (2, true, "PAUSED"),
        ] {
            m.samples = samples;
            for detail in [false, true] {
                let mut state = State {
                    uid: Some(1001),
                    detail,
                    paused,
                    ..State::default()
                };
                let mut screen = Screen::new(w, 24);
                state.draw(&mut screen, &m, &a, "2026-01-05 12:00:00", "demo");
                let output = text(&screen);
                let header = output.lines().next().unwrap();
                assert_eq!(header.find(version), Some(w - version.len() - 2));
                assert!(header.contains(&format!("2026-01-05 12:00:00  {status}  {version}")));
                assert!(header.contains("2/3"));
                if w == 64 {
                    assert!(header.contains("+1day01h  2026-01-05"));
                    assert!(header.contains(if name == "eth0" { "eth0" } else { "long-" }));
                } else {
                    assert!(header.contains("TOTAL 1day01h  2026-01-05"));
                    assert!(header.contains(name));
                    assert!(header.starts_with(" usernload"));
                }
            }
        }
    }
}

#[test]
fn compact_overview_and_expanded_statistics() {
    let (mut a, mut m) = fixture();
    let t = Instant::now();
    let mut c = Snapshot::new();
    for i in 0..3 {
        synthetic(&mut m, &a, i, t, &mut c)
    }
    for w in [64, 70, 71, 80, 102, 116, 150, 176, 190, 220] {
        let mut state = State::default();
        let mut s = Screen::new(w, 32);
        state.draw(&mut s, &m, &a, "2026-01-05 12:00:00", "demo");
        let screen = text(&s);
        for label in ["DOWN AVG", "UP AVG", "TOTAL TCP", "CONN", "alice", "bob"] {
            assert!(screen.contains(label), "{w}: {label}")
        }
        assert!(!screen.contains("MIN") && !screen.contains("SESSION"));
        let line = screen
            .lines()
            .find(|l| l.trim_start().starts_with("alice "))
            .unwrap();
        for avg in m.active().rows[&1001].stats.avg {
            assert!(line.contains(&speed(avg, false)))
        }
        state.key(Key::Char('t'), &mut m, &mut a);
        let mut s = Screen::new(w, 32);
        state.draw(&mut s, &m, &a, "2026-01-05 12:00:00", "demo");
        let expanded = text(&s);
        for label in ["AVG", "SESSION", "MIN", "MAX", "TOTAL"] {
            assert!(expanded.contains(label))
        }
    }
}
