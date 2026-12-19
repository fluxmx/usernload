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
  <a href="pyproject.toml"><img alt="Python 3.9+" src="https://img.shields.io/badge/python-3.9%2B-3776AB"></a>
  <a href="https://github.com/fluxmx/usernload/actions/workflows/tests.yml"><img alt="Linux tests" src="https://github.com/fluxmx/usernload/actions/workflows/tests.yml/badge.svg?branch=main"></a>
</p>

<p align="center">English · <a href="README.zh-CN.md">简体中文</a></p>

See which Linux users are sending and receiving TCP traffic. Follow each user's live history, switch interfaces, and inspect individual connections from the terminal. The monitor keeps samples in memory and discards them on exit.

![Simulated TCP traffic, selecting Alice, inspecting connections and switching to bits per second](https://github.com/fluxmx/usernload/releases/latest/download/demo.gif)

## Install

You need Linux, Python 3.9+ with curses, the `ip` and `ss` commands from iproute2, and a mounted sysfs. No third-party Python packages are required at runtime. Run as a regular user. Your network namespace and permissions determine what you can see.

### Install with curl

Run this as your own user if you trust the repository. This runs the installer from the latest stable GitHub Release. It downloads the matching program from that release and checks its SHA256 digest before execution.

```sh
curl -fsSL https://github.com/fluxmx/usernload/releases/latest/download/install.sh | bash
```

To pin a release, use its tag in the URL. For example, to install v1.0.0:

```sh
curl -fsSL https://github.com/fluxmx/usernload/releases/download/v1.0.0/install.sh | bash
```

To inspect the source first, clone the repository, review `install.sh` and `usernload.py`, then run `bash install.sh` from the checkout. Local installation uses the adjacent Python file without downloading it.

The installer writes to `~/.local/bin/usernload`. If needed, add `export PATH="$HOME/.local/bin:$PATH"` to your shell profile and open a new terminal. Run `usernload` to start. For a custom destination set `USERNLOAD_BIN_DIR` on the **bash** side of the pipe.

Repeat the latest-release command to upgrade. Set `USERNLOAD_REF` to a stable tag on the bash side to override the version, including older releases. Branch names are no longer accepted. The installer checks the candidate before replacing an existing installation. It refuses symlinks and files without the standalone marker. To uninstall, run `bash install.sh --uninstall` in the checkout or use the following command.

```sh
curl -fsSL https://github.com/fluxmx/usernload/releases/latest/download/install.sh | bash -s -- --uninstall
```

You can also run `python3 -m pip install .` in a virtual environment. The build requires setuptools 61 or later. Use pip to uninstall that version.

## Quick start

```sh
usernload                          # All non-loopback interfaces, updated every second
usernload -i eth0 -t 0.5           # Find interface names with ip -br addr
usernload -b --sort down           # Bits per second, busiest receivers first
usernload --scale log --history 90
usernload --rx-max 30000000 --tx-max 5000000
usernload --highlight              # Also available as usernload highlight
usernload --ascii                  # Use ASCII history bars
usernload --include-local          # Include local TCP peers
usernload --bits --once            # Print one sampling interval and exit
usernload --help
```

The interactive view needs at least 64 columns and 11 rows. Start with the **DOWN** and **UP** columns, then select a user with the arrow keys and press **Enter**. The connection list is sorted by combined throughput. At 84 columns or more it also shows process IDs and names when available. Check for sensitive endpoints and usernames before sharing screenshots.

## Keyboard controls

| Key | Action |
| --- | --- |
| `?` | Open or close the shortcut overlay from either view. Esc closes it. Sampling continues unless paused. |
| ← / → | Cycle through all interfaces, individual devices and loopback |
| ↑ / ↓ or k / j | Select a user or scroll through connections |
| Tab | Jump to the first user in the other group |
| Enter | Open or close details. With no selection, prefer the first regular user |
| h | Toggle highlighting of your own UID (off by default) |
| n / d / u / c | Sort by name, download, upload or connection count |
| s / r | Cycle sort fields or reverse the current order |
| b | Switch between decimal bytes/s and bits/s |
| t | Hide or show session statistics without resetting counters |
| m / g | Cycle graph scales or recalculate limits from retained history |
| [ / ] | Halve or double the sampling interval (0.25–60 seconds) |
| Space | Pause or resume sampling |
| Esc | Leave details, clear selection, then quit |
| q | Quit immediately |

**SYSTEM** stays above **USERS**. Each group sorts independently, initially by name. Root, nobody and UIDs below `UID_MIN` in `/etc/login.defs` go into SYSTEM. The fallback is 1000. Override it with `--uid-min`. Disconnected rows stay visible for 15 seconds by default. Use `--hold 0` to remove them immediately.

## Reading the history

Each column represents one sample, newest on the right. A space means no sample, `·` means zero and `▁` is the smallest positive bar. ASCII mode uses `.` and `_`. Numeric rates use raw samples. Only the graphs smooth consecutive positive values, with a default time constant of three seconds. Zero clears the bar immediately. Use `--smooth 0` to disable smoothing.

| Scale | How to compare bars |
| --- | --- |
| `shared` (default) | Compare users within the same group on a linear scale |
| `auto` | Follow changes over time for each user on an independent linear scale |
| `log` | See small and large flows together using log(1 + bytes/s) within each group |

Each interface tracks upload and download separately. In shared and log modes, SYSTEM, USERS and TOTAL TCP have independent limits. Heavy NFS traffic attributed to root therefore leaves the USERS scale unchanged. Compare numbers across groups.

Automatic limits rise in 1, 2, 5 steps per decade and stay high until you press **g**. Fixed limits from `--rx-max` and `--tx-max` always use bytes/s, even in bits mode. Values above the limit fill the bar.

## Session statistics

Every user row aggregates TCP sockets by UID. At 150 columns or more, each row includes download and upload statistics. Narrower terminals show them underneath each name if at least 15 rows fit. On smaller screens press **Enter** for details. The NIC and TCP summary needs 16 rows in wide mode or 20 in narrow mode.

- **MIN** and **MAX** track the lowest and highest unsmoothed interval averages, including zero while the user is visible or retained. The first snapshot establishes a baseline. A 100 MB burst over 0.25 seconds followed by 0.75 seconds of silence averages 100 MB/s over the full second. A shorter, aligned sample measures 400 MB/s. Frequent sampling increases the cost of running `ss`.
- **TOTAL** adds observed byte increments. It stays in decimal bytes when you press **b**. Switching interfaces, sorting, hiding statistics or temporarily losing a user row preserves totals. Paused time is excluded. Resuming establishes a new baseline.

## What the numbers cover

**NIC** reads interface RX/TX counters from `/sys/class/net`. These include UDP and protocol overhead. Bridges, tunnels and virtual devices can count the same traffic more than once in the aggregate. Select a single interface to narrow the scope.

**TOTAL TCP** sums changes in byte counters for established sockets reported by `ss`. Rates use elapsed monotonic time. Newly observed connections contribute their first visible counters. Short-lived sockets and the last bytes before a connection closes can escape sampling. UDP and QUIC are outside this view. Use these estimates for troubleshooting, not billing.

Socket ownership may differ from the account that initiated a job. A shared proxy may own the connections, and kernel NFS traffic can appear under root. Local destinations are excluded by default except on loopback. Interface filtering uses local socket addresses, so VPNs, policy routing and asymmetric routes can produce differences from interface counters.

## Development

Run `python3 -m unittest -v` from the project root. GitHub Actions tests Python 3.9 through 3.14 on Linux and checks the installed command outside the source tree.

To regenerate the animation, install Pillow and DejaVu Sans Mono, then run `bash docs/build-demo.sh`. The renderer uses synthetic data. The script validates each frame and writes `docs/demo.gif`, which Git ignores. GitHub Actions builds the GIF from each stable tag and uploads it as a release asset. The README shows the latest stable demo.

### Publishing a stable release

Update `__version__` in `usernload.py` and `version` in `pyproject.toml` to the same value. Optionally write `docs/releases/vX.Y.Z.md`. Commit and push the changes, then create and push one new tag for that commit. For example, for version 1.0.1:

```sh
git tag -a v1.0.1 -m "usernload v1.0.1"
git push origin refs/tags/v1.0.1
```

Only a new stable tag such as `v1.0.1` triggers publication. All six Python test jobs must pass and the version must match the tag. GitHub Actions publishes the standalone files and SHA256SUMS, marks the release as Latest and generates release notes if the Markdown file is absent. Branch pushes, pull requests and manual test runs cannot publish.

## License

[MIT](LICENSE) © 2026 fluxmx
