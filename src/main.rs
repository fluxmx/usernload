mod config;
mod model;
mod net;
mod nfs;
mod ui;
use clap::{Parser, ValueEnum};
use model::Monitor;
use std::{
    io::{self, IsTerminal},
    time::Duration,
};

#[derive(Clone, Copy, Debug, PartialEq, ValueEnum)]
enum Sort {
    Down,
    Up,
    Connections,
    User,
}
#[derive(Clone, Copy, Debug, PartialEq, ValueEnum)]
enum Order {
    Asc,
    Desc,
}
#[derive(Clone, Copy, Debug, PartialEq, ValueEnum)]
enum Scale {
    Shared,
    Auto,
    Log,
}

fn uid_minimum() -> u32 {
    std::fs::read_to_string("/etc/login.defs")
        .unwrap_or_default()
        .lines()
        .find_map(|line| {
            let mut parts = line.split_whitespace();
            if parts.next()? == "UID_MIN" {
                parts.next()?.parse().ok()
            } else {
                None
            }
        })
        .unwrap_or(1000)
}
#[derive(Parser, Debug)]
#[command(version, about)]
struct Args {
    /// Filter by interface local addresses
    #[arg(short, long)]
    interface: Option<String>,
    /// Seconds between samples (0.25 to 60)
    #[arg(short = 't', long, default_value_t = 1.)]
    interval: f64,
    /// Rolling average window in whole seconds (at least 1)
    #[arg(short = 'a', long = "average", value_name = "SECONDS", default_value_t = 300, value_parser = clap::value_parser!(u32).range(1..))]
    average: u32,
    /// Samples retained per user (1 to 3600)
    #[arg(long, default_value_t = 60)]
    history: usize,
    #[arg(short, long, value_enum, default_value = "user")]
    sort: Sort,
    /// Default: names ascending, numbers descending
    #[arg(long, value_enum)]
    order: Option<Order>,
    /// First regular user ID
    #[arg(long,default_value_t=uid_minimum())]
    uid_min: u32,
    /// Seconds to retain disconnected rows
    #[arg(long, default_value_t = 15.)]
    hold: f64,
    /// History scale
    #[arg(long, value_enum, default_value = "shared")]
    scale: Scale,
    /// EMA time constant in seconds, 0 for raw
    #[arg(long, default_value_t = 3.)]
    smooth: f64,
    /// Fixed download scale in bytes/s, 0 for peak hold
    #[arg(long, default_value_t = 0.)]
    rx_max: f64,
    /// Fixed upload scale in bytes/s, 0 for peak hold
    #[arg(long, default_value_t = 0.)]
    tx_max: f64,
    /// Include local peers (implicit on lo)
    #[arg(long)]
    include_local: bool,
    /// Display bits per second
    #[arg(short, long)]
    bits: bool,
    /// Highlight current UID
    #[arg(long, conflicts_with = "no_highlight")]
    highlight: bool,
    #[arg(long, hide = true)]
    no_highlight: bool,
    /// Alias for --highlight
    #[arg(value_parser=["highlight"])]
    highlight_cmd: Option<String>,
    /// Use ASCII graphs and logo
    #[arg(long)]
    ascii: bool,
    /// Put active users first within each group
    #[arg(long)]
    active_first: bool,
    /// Leave NFS connections under their original UID
    #[arg(long)]
    no_nfs: bool,
    /// Disable terminal mouse capture
    #[arg(long)]
    no_mouse: bool,
    /// Ignore saved interactive preferences
    #[arg(long)]
    no_config: bool,
    /// Print one sampling interval and exit
    #[arg(long)]
    once: bool,
}
impl Args {
    fn desc(&self) -> bool {
        self.order
            .map_or(self.sort != Sort::User, |o| o == Order::Desc)
    }
    fn delay(&self) -> Duration {
        Duration::from_secs_f64(self.interval)
    }
    fn validate(&self) -> io::Result<()> {
        if !(0.25..=60.).contains(&self.interval) || !(1..=3600).contains(&self.history) {
            return Err(io::Error::other(
                "interval must be 0.25..60 and history must be 1..3600",
            ));
        }
        if [self.hold, self.smooth, self.rx_max, self.tx_max]
            .iter()
            .any(|n| !n.is_finite() || *n < 0.)
        {
            return Err(io::Error::other(
                "hold, smoothing and limits must be nonnegative and finite",
            ));
        }
        Ok(())
    }
}
fn speed(mut value: f64, bits: bool) -> String {
    let units = if bits {
        value *= 8.;
        ["bps", "kbps", "Mbps", "Gbps", "Tbps"]
    } else {
        ["B/s", "KB/s", "MB/s", "GB/s", "TB/s"]
    };
    let mut i = 0;
    while value >= 999.995 && i < 4 {
        value /= 1000.;
        i += 1
    }
    format!("{value:.2} {}", units[i])
}
fn clock() -> String {
    // SAFETY: localtime_r fills the provided tm on success.
    unsafe {
        let t = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        if libc::localtime_r(&t, &mut tm).is_null() {
            return String::new();
        }
        let time = format!("{:02}:{:02}:{:02}", tm.tm_hour, tm.tm_min, tm.tm_sec);
        format!(
            "{:04}-{:02}-{:02} {time}",
            1900 + tm.tm_year,
            1 + tm.tm_mon,
            tm.tm_mday
        )
    }
}
fn report(m: &Monitor, a: &Args) {
    let v = m.active();
    let fmt = |n| speed(n, a.bits);
    println!(
        "{} {} NIC RX {} TX {}",
        clock(),
        m.devices.names[m.index],
        fmt(v.nic[0]),
        fmt(v.nic[1])
    );
    println!("{:<18} {:>13} {:>13} {:>7}", "USER", "DOWN", "UP", "CONN");
    let line = |name: &str, r: &model::Row| {
        println!(
            "{name:<18} {:>13} {:>13} {:>7}",
            fmt(r.rate[0]),
            fmt(r.rate[1]),
            r.count
        )
    };
    for (label, ids) in ["SYSTEM", "USERS"].into_iter().zip(v.groups(a, "", false)) {
        println!("-- {label} ({})", ids.len());
        for id in ids {
            let row = &v.rows[&id];
            line(&row.name, row)
        }
    }
    line("TOTAL TCP", &v.total)
}
fn run() -> io::Result<()> {
    let mut a = config::load()?;
    a.validate()?;
    a.highlight |= a.highlight_cmd.is_some();
    a.ascii |= !["LC_ALL", "LC_CTYPE", "LANG"]
        .iter()
        .filter_map(|k| std::env::var(k).ok())
        .find(|s| !s.is_empty())
        .unwrap_or_default()
        .to_ascii_uppercase()
        .contains("UTF");
    let mut m = Monitor::new(&a)?;
    if a.once || !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        m.sample(&a, false)?;
        std::thread::sleep(a.delay());
        m.sample(&a, false)?;
        report(&m, &a);
        Ok(())
    } else {
        ui::interactive(&mut m, &mut a)
    }
}
fn main() {
    // Stable identifier for the installer, including stripped release binaries.
    std::hint::black_box(b"usernload standalone Rust CLI");
    if let Err(e) = run() {
        eprintln!("usernload: {e}");
        std::process::exit(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cli_and_limits() {
        assert_eq!(Args::parse_from(["usernload"]).average, 300);
        assert_eq!(Args::parse_from(["usernload", "--average", "1"]).average, 1);
        assert!(Args::try_parse_from(["usernload", "-a", "0"]).is_err());
        for args in [
            ["-t", "0"],
            ["-t", "NaN"],
            ["--history", "3601"],
            ["--tx-max", "inf"],
        ] {
            assert!(Args::parse_from(["usernload", args[0], args[1]])
                .validate()
                .is_err());
        }
        assert!(Args::try_parse_from(["usernload", "--highlight", "--no-highlight"]).is_err());
        assert!(Args::parse_from(["usernload", "highlight"])
            .highlight_cmd
            .is_some());
        assert!(Args::parse_from(["usernload", "--sort", "down"]).desc());
        assert!(!Args::parse_from(["usernload", "--sort", "user"]).desc());
        assert_eq!(speed(1000., false), "1.00 KB/s");
        assert_eq!(speed(125000., true), "1.00 Mbps");
    }
}
