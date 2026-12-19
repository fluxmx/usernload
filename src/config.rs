// Preferences are opt-in and never include traffic, account, or endpoint data.
use crate::Args;
use clap::{parser::ValueSource, CommandFactory, FromArgMatches, Parser};
use serde_json::{json, Value};
use std::{
    env, fs,
    io::{self, IsTerminal},
    path::{Path, PathBuf},
};

fn path() -> io::Result<PathBuf> {
    let base = env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| env::var_os("HOME").map(|p| PathBuf::from(p).join(".config")))
        .ok_or_else(|| io::Error::other("no home directory"))?;
    Ok(base.join("usernload/preferences.json"))
}
pub fn load() -> io::Result<Args> {
    let matches = Args::command().get_matches();
    let mut a = Args::from_arg_matches(&matches).unwrap_or_else(|e| e.exit());
    if a.once || a.no_config || !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        return Ok(a);
    }
    let Ok(file) = path() else { return Ok(a) };
    match fs::read(&file) {
        Ok(data) => apply(&mut a, &matches, serde_json::from_slice(&data)?).map_err(|e| {
            io::Error::other(format!(
                "{}: {e} (use --no-config to bypass)",
                file.display()
            ))
        })?,
        Err(e) if e.kind() == io::ErrorKind::NotFound => (),
        Err(e) => return Err(e),
    }
    Ok(a)
}
fn apply(a: &mut Args, m: &clap::ArgMatches, v: Value) -> io::Result<()> {
    let cli = |id| m.value_source(id) == Some(ValueSource::CommandLine);
    let mut args = vec!["usernload".to_owned()];
    for (key, x) in v
        .as_object()
        .ok_or_else(|| io::Error::other("expected JSON object"))?
    {
        match key.as_str() {
            "sort" | "order" | "scale" | "interval" => args.push(format!(
                "--{key}={}",
                x.as_str()
                    .map(str::to_string)
                    .unwrap_or_else(|| x.to_string())
            )),
            "bits" | "highlight" | "active_first" if x.is_boolean() => {
                if x == true {
                    args.push(format!("--{}", key.replace('_', "-")))
                }
            }
            _ => return Err(io::Error::other(format!("invalid setting {key}"))),
        }
    }
    let saved = Args::try_parse_from(args).map_err(io::Error::other)?;
    saved.validate()?;
    if !cli("sort") {
        a.sort = saved.sort;
        if !cli("order") {
            a.order = saved.order
        }
    }
    if !cli("interval") {
        a.interval = saved.interval
    }
    if !cli("scale") {
        a.scale = saved.scale
    }
    a.bits |= saved.bits;
    a.active_first |= saved.active_first;
    if !a.no_highlight {
        a.highlight |= saved.highlight
    }
    Ok(())
}
fn settings(a: &Args) -> Value {
    json!({"sort":format!("{:?}",a.sort).to_lowercase(),"order":if a.desc(){"desc"}else{"asc"},
 "interval":a.interval,"scale":format!("{:?}",a.scale).to_lowercase(),"bits":a.bits,"highlight":a.highlight,"active_first":a.active_first})
}
pub fn save(a: &Args) -> io::Result<()> {
    write(&path()?, a)
}
fn write(file: &Path, a: &Args) -> io::Result<()> {
    use std::{io::Write, os::unix::fs::OpenOptionsExt};
    fs::create_dir_all(file.parent().unwrap())?;
    let tmp = file.with_extension(format!("tmp.{}", std::process::id()));
    let mut f = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(&tmp)?;
    let result = writeln!(f, "{}", serde_json::to_string_pretty(&settings(a))?)
        .and_then(|_| fs::rename(&tmp, file));
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}
#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;
    #[test]
    fn cli_overrides_preferences() {
        let saved = Args::parse_from([
            "usernload",
            "-s",
            "down",
            "--bits",
            "-t",
            "2",
            "--active-first",
            "--highlight",
        ]);
        let m = Args::command().get_matches_from([
            "usernload",
            "--no-highlight",
            "-s",
            "user",
            "-t",
            "0.5",
        ]);
        let mut args = Args::from_arg_matches(&m).unwrap();
        apply(&mut args, &m, settings(&saved)).unwrap();
        assert!(args.bits && args.active_first && !args.highlight && !args.desc());
        assert_eq!(args.interval, 0.5);
        assert!(apply(&mut args, &m, json!({"interval":0})).is_err());
    }
}
