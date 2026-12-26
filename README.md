<h1 align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/brand/logo-dark.svg">
    <source media="(prefers-color-scheme: light)" srcset="docs/brand/logo-light.svg">
    <img src="docs/brand/logo-light.svg" alt="usernload" width="440">
  </picture>
</h1>

<p align="center">
  <a href="https://github.com/fluxmx/usernload/releases/latest"><img alt="GitHub Release" src="https://img.shields.io/github/v/release/fluxmx/usernload?color=0969da"></a>
  <a href="LICENSE"><img alt="License MIT" src="https://img.shields.io/badge/license-MIT-238636"></a>
  <a href="Cargo.toml"><img alt="Rust" src="https://img.shields.io/badge/Rust-Linux-b7410e"></a>
  <a href="https://github.com/fluxmx/usernload/actions/workflows/tests.yml"><img alt="Linux tests" src="https://github.com/fluxmx/usernload/actions/workflows/tests.yml/badge.svg?branch=main"></a>
</p>

<p align="center">English · <a href="README.zh-CN.md">简体中文</a></p>

See which Linux users are sending and receiving TCP traffic. Follow each user's live history, switch interfaces, and inspect individual connections from the terminal. The monitor keeps samples in memory and discards them on exit.

![Simulated TCP traffic, selecting Alice, inspecting connections and switching to bits per second](https://github.com/fluxmx/usernload/releases/latest/download/demo.gif)

## Install

The Rust build runs on Linux with iproute2 (`ip` and `ss`) and a mounted sysfs. Prebuilt x86-64 and ARM64 executables require neither Python nor Rust. Run as a regular user. Your network namespace and permissions determine what you can see.

### Build the Rust version from source

On a build host with stable Rust and Cargo, run `cargo build --locked --release`. Run `target/release/usernload` directly or use `bash install.sh` to build and install it. Cargo may need network access for dependencies.

### Install a published release

This runs the latest published installer. Starting with v2.0.0, it installs a native Linux executable. An existing standalone Python installation in the same location can be upgraded in place.

```sh
curl -fsSL https://github.com/fluxmx/usernload/releases/latest/download/install.sh | bash
```

To pin a release, use its tag in the URL. For example, to install v2.1.0:

```sh
curl -fsSL https://github.com/fluxmx/usernload/releases/download/v2.1.0/install.sh | bash
```

The Rust release installer selects `usernload-linux-x86_64` or `usernload-linux-aarch64` using `uname -m` and verifies SHA256 before installing.

The installer writes to `~/.local/bin/usernload`. If needed, add `export PATH="$HOME/.local/bin:$PATH"` to your shell profile and open a new terminal. Run `usernload` to start. For a custom destination set `USERNLOAD_BIN_DIR` on the **bash** side of the pipe.

Repeat the latest-release command to upgrade. Set `USERNLOAD_REF` to a stable tag on the bash side to override the version, using a release with matching binary assets. Branch names are no longer accepted. The installer checks the candidate before replacing an existing installation. It refuses symlinks and files without the standalone marker. To uninstall, run `bash install.sh --uninstall` in the checkout or use the following command.

```sh
curl -fsSL https://github.com/fluxmx/usernload/releases/latest/download/install.sh | bash -s -- --uninstall
```

## Quick start

```sh
usernload                          # All non-loopback interfaces, updated every second
usernload -i eth0 -t 0.5           # Find interface names with ip -br addr
usernload -b --sort down           # Bits per second, busiest receivers first
usernload -a 60                   # Average over the last minute
usernload --scale log --history 90
usernload --rx-max 30000000 --tx-max 5000000
usernload --highlight              # Also available as usernload highlight
usernload --ascii                  # Use ASCII history bars
usernload --include-local          # Include local TCP peers
usernload --bits --once            # Print one sampling interval and exit
usernload --help
```

The interactive view needs at least 64 columns and 11 rows. Start with the **DOWN** and **UP** columns, then select a user with the arrow keys and press **Enter**. The connection list is sorted by combined throughput. At 84 columns or more it also shows process IDs and names when available. Check for sensitive endpoints and usernames before sharing screenshots.

Group headers sum rates for all matching users, including rows outside the screen. Filters leave **TOTAL TCP**, NIC counters and history unchanged.

## Reading the live display

The top line of rates shows RX and TX history from 72 columns onward. **DOWN%** and **UP%** use separate download and upload totals for SYSTEM and USERS on the current interface. Filtering and scrolling leave these denominators unchanged. TOTAL TCP counts all sockets once and has no group percentage. A dash indicates an unavailable value. Shares appear from 102 columns. With statistics expanded at 176–189 columns, press **t** to restore the share columns.

Details show smoothed TCP round-trip time in milliseconds and **RETX%**, the fraction of bytes sent on that connection that were retransmitted over its lifetime. This is not a packet loss measurement. Below 106 columns press **l** to switch between rates and these measurements. The sampler runs in the background and refreshes process names at most once every five seconds in details.

Click a column header to sort, then click it again to reverse. Click a row to select it and click again for details. Right-click to return. Scroll the wheel to move through users or connections. Start with `--no-mouse` to leave mouse handling to the terminal.

Press **W** to save sorting, active-first ordering, units, highlighting, graph scale and interval in `$XDG_CONFIG_HOME/usernload/preferences.json` (default `~/.config/usernload/preferences.json`). Only interactive sessions load these settings. Explicit options take precedence. Use `--no-config` to ignore them. No connection or traffic data is saved.

### NFS and selection

At startup and every 30 samples, usernload reads `/proc/self/mountinfo` and, when available, `/proc/fs/nfsfs/servers`. UID 0 TCP sockets matching mounted NFS server addresses and ports appear in **SYSTEM → NFS**. Multiple mounts can share a socket. Select NFS and press **Enter** for totals per server endpoint, then **e** to switch between servers and individual sockets. Use `--no-nfs` for the original UID grouping.

This is an endpoint-based estimate. It cannot distinguish an unrelated root connection to the same service or identify the user behind a shared mount. Unrecognized connections stay under their original UID.

**USER ↑** indicates ascending name order. **r** reverses it. **>** marks the group of the selected row only. **Esc** clears selection when leaving details. **Enter** returns with the selection intact.

## Keyboard controls

| Key | Action |
| --- | --- |
| `?` | Open or close the shortcut overlay from either view. Esc closes it. Sampling continues unless paused. |
| ← / → | Cycle through all interfaces, individual devices and loopback |
| ↑ / ↓ or k / j | Select a user or scroll through connections |
| `/` | Filter the overview by part of a username or exact UID. Enter applies the filter. Esc clears it. |
| a | Toggle users with nonzero download or upload in the latest sample |
| p | Put active rows first within each group, preserving the chosen sort within each set. Also available as `--active-first`. |
| l | Switch rates and latency in narrow details |
| W | Save interactive preferences |
| Tab | Switch groups, or turn the page while help is open |
| Enter | Open or close details. With no selection, prefer the first regular user |
| h | Toggle highlighting of your own UID (off by default) |
| n / d / u / c | Sort by name, download, upload or connection count |
| s / r | Cycle sort fields or reverse the current order |
| b | Switch between decimal bytes/s and bits/s |
| t | Hide or show session statistics without resetting counters |
| m / g | Cycle graph scales or recalculate limits from retained history |
| [ / ] | Halve or double the sampling interval (0.25–60 seconds) |
| Space | Pause or resume sampling |
| Esc | Return from details or clear filters and selection. Repeated presses keep the overview open. |
| q or Ctrl+C | Quit. While typing a filter, q enters text and Ctrl+C quits. |

**SYSTEM** stays above **USERS**. Each group sorts independently, initially by name. Root, nobody and UIDs below `UID_MIN` in `/etc/login.defs` go into SYSTEM. The fallback is 1000. Override it with `--uid-min`. Disconnected rows stay visible for 15 seconds by default. Use `--hold 0` to remove them immediately.

## Reading the history

Each column represents one sample, newest on the right. A space means no sample, `·` means zero and `▁` is the smallest positive bar. ASCII mode uses `.` and `_`. Numeric rates use raw samples. Only the graphs smooth consecutive positive values, with a default time constant of three seconds. Zero clears the bar immediately. Use `--smooth 0` to disable smoothing.

| Scale | How to compare bars |
| --- | --- |
| `shared` (default) | Compare users within the same group on a linear scale |
| `auto` | Follow changes over time for each user on an independent linear scale |
| `log` | See small and large flows together using log(1 + bytes/s) within each group |

Each interface tracks upload and download separately. In shared and log modes, SYSTEM, USERS and TOTAL TCP have independent limits. Heavy NFS traffic in SYSTEM therefore leaves the USERS scale unchanged. Compare numbers across groups.

Automatic limits rise in 1, 2, 5 steps per decade and stay high until you press **g**. Fixed limits from `--rx-max` and `--tx-max` always use bytes/s, even in bits mode. Values above the limit fill the bar.

## Session statistics

The overview groups TCP sockets by UID and shows one row per user. Press **t** to expand MIN, MAX, TOTAL and the session summary. At 176 columns or more, the extra user statistics fit on the same line. Narrower terminals display them below each user if at least 15 rows fit. Press **Enter** on a selected user for details.

- **DOWN AVG** and **UP AVG** show average download and upload rates over a rolling window. Use `-a SECONDS` or `--average SECONDS` to set its length in positive whole seconds (default 300). Press **?** then **Tab** to check the current window. Each rate divides observed bytes by monitored time in that window. Idle time counts, paused time does not. During startup, only elapsed monitoring time counts. A sample crossing the window boundary contributes proportionally. Smoothing and graph length do not affect AVG.

- **MIN** and **MAX** track the lowest and highest unsmoothed interval averages, including zero while the user is visible or retained. The first snapshot establishes a baseline. A 100 MB burst over 0.25 seconds followed by 0.75 seconds of silence averages 100 MB/s over the full second. A shorter, aligned sample measures 400 MB/s. Frequent sampling increases the cost of running `ss`.
- **TOTAL** adds observed byte increments. The timer to the left of the local date shows the monitored time since the first sample (TOTAL HH:MM:SS, or +HH:MM:SS on narrow screens). After 24 hours it shows days and whole hours, for example `2day03h`. It stays in decimal bytes when you press **b**. Switching interfaces, sorting, hiding statistics or temporarily losing a user row preserves totals. Paused time is excluded. Resuming establishes a new baseline.

## What the numbers cover

**NIC** reads interface RX/TX counters from `/sys/class/net`. These include UDP and protocol overhead. Bridges, tunnels and virtual devices can count the same traffic more than once in the aggregate. Select a single interface to narrow the scope.

**TOTAL TCP** sums changes in byte counters for established sockets. The overview reads TCP counters directly from Linux via SOCK_DIAG. If a dump fails, the monitor switches to `ss` for the rest of the session. The detail view uses `ss -p` for process names. Rates use elapsed monotonic time. Newly observed connections contribute their first visible counters. Short-lived sockets and the last bytes before a connection closes can escape sampling. UDP and QUIC are outside this view. Use these estimates for troubleshooting, not billing.

Socket ownership may differ from the account that initiated a job. A shared proxy may own the connections, and kernel NFS traffic can appear under root when detection is unavailable or disabled. Local destinations are excluded by default except on loopback. Interface filtering uses local socket addresses, so VPNs, policy routing and asymmetric routes can produce differences from interface counters.

## Development

Run `cargo test --locked` and `bash tests/install.sh`. On Linux with SOCK_DIAG available, run `cargo test live_backends -- --ignored --nocapture` to compare live samples with `ss`.

To regenerate the animation, install Cargo, Python 3, Pillow and DejaVu Sans Mono, then run `bash docs/build-demo.sh`. The renderer uses synthetic data. The script validates each frame and writes `docs/demo.gif`, which Git ignores. GitHub Actions builds the GIF from each stable tag and uploads it as a release asset. The README shows the latest stable demo.

### Publishing a stable release

Update the package version in `Cargo.toml` and refresh `Cargo.lock`. Optionally write `docs/releases/vX.Y.Z.md`. Commit the changes and push one new tag for the release. For example, for version 2.0.2:

```sh
git tag -a v2.0.2 -m "usernload v2.0.2"
git push origin refs/tags/v2.0.2
```

Updating an existing stable tag can synchronize its release notes when the latest commit leaves Rust sources, dependencies, installer and demo unchanged. Published assets stay in place.

Only a new stable tag such as `v2.0.2` triggers publication. All tests must pass and the version must match the tag. GitHub Actions publishes the standalone files and SHA256SUMS, marks the release as Latest and generates release notes if the Markdown file is absent. Branch pushes, pull requests and manual test runs cannot publish.

## License

[MIT](LICENSE) © 2026 fluxmx
