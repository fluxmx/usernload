#!/usr/bin/env python3
# usernload standalone CLI
"""Live per-user TCP throughput for Linux, without a privileged packet capture."""
import argparse
import collections
import curses
import functools
import ipaddress
import json
import locale
import math
import os
import pwd
import re
import socket
import struct
import subprocess
import sys
import time
from pathlib import Path

__version__ = "1.0.0"
FIELDS = re.compile(r'\b(uid|ino|sk|bytes_received|bytes_sent|bytes_acked):([\da-fA-F]+)\b')
SORTS = ("down", "up", "connections", "user")


def command(*args):
    p = subprocess.run(args, capture_output=True, text=True, timeout=8)
    if p.returncode:
        raise RuntimeError(p.stderr.strip() or f"{args[0]} exited {p.returncode}")
    return p.stdout


@functools.lru_cache(maxsize=4096)
def address_info(value):
    ip = ipaddress.ip_address(value.strip("[]").split("%")[0])
    ip = getattr(ip, "ipv4_mapped", None) or ip
    return str(ip), ip.is_loopback


def address(value):
    return address_info(value)[0]


def interfaces():
    return {item["ifname"]: {address(a["local"]) for a in item.get("addr_info", [])
                             if "local" in a}
            for item in json.loads(command("ip", "-j", "address", "show"))}


def record_process(key, details, processes):
    proc = re.search(r'users:\(\("([^"]+)",pid=(\d+)', details)
    if proc:
        name = re.sub(r'[^ -~]', '?', proc[1])
        processes[key] = f"{proc[2]} {name}"


def connections(text):
    """Match by local IP, using the stable socket cookie rather than a PID."""
    for row in text.splitlines():
        parts = row.split(None, 4)
        if len(parts) < 5:
            continue
        try:
            src, _ = address_info(parts[2].rsplit(":", 1)[0])
            dst, loopback = address_info(parts[3].rsplit(":", 1)[0])
        except ValueError:
            continue
        fields = dict(FIELDS.findall(parts[4]))
        uid = int(fields.get("uid", 0))  # iproute2 omits uid:0
        cookie = fields.get("sk") or fields.get("ino")
        if not cookie or cookie == "0":
            continue
        key = (uid, cookie, parts[2], parts[3])
        pair = (int(fields.get("bytes_received", 0)),
                int(fields.get("bytes_sent", fields.get("bytes_acked", 0))))
        yield key, pair, src, dst, loopback, parts[4]


# Linux UAPI: inet_diag_msg followed by aligned netlink attributes.
def diag_connection(msg):
    if len(msg) < 72:
        raise ValueError("short inet_diag_msg")
    family = msg[0]
    if family not in (socket.AF_INET, socket.AF_INET6):
        raise ValueError("unexpected address family")
    size = 4 if family == socket.AF_INET else 16
    sport, dport = struct.unpack_from("!HH", msg, 4)
    interface, low, high = struct.unpack_from("=III", msg, 40)
    uid, = struct.unpack_from("=I", msg, 64)
    cookie = f"{high << 32 | low:x}"

    def endpoint(offset, port):
        host = socket.inet_ntop(family, msg[offset:offset+size])
        ip, loopback = address_info(host)
        if interface:
            host += "%" + socket.if_indextoname(interface)
        if size == 16:
            host = f"[{host}]"
        return f"{host}:{port}", ip, loopback

    pos = 72
    while pos + 4 <= len(msg):
        length, kind = struct.unpack_from("=HH", msg, pos)
        if length < 4 or pos + length > len(msg):
            raise ValueError("bad inet_diag attribute")
        if kind == 2 and length >= 140:  # INET_DIAG_INFO, struct tcp_info
            acked, rx = struct.unpack_from("=QQ", msg, pos + 4 + 120)
            sent = struct.unpack_from("=Q", msg, pos + 4 + 200)[0] if length >= 212 else 0
            local, src, _ = endpoint(8, sport)
            remote, dst, loopback = endpoint(24, dport)
            return (uid, cookie, local, remote), (rx, sent or acked), src, dst, loopback, None
        pos += (length + 3) & ~3
    raise ValueError("TCP counters unavailable")


def diag_dump(sock, family):
    # SOCK_DIAG_BY_FAMILY, NLM_F_REQUEST | NLM_F_DUMP, TCP_ESTABLISHED
    request = struct.pack("=IHHIIBBBBI48x", 72, 20, 0x301, 1, 0,
                          family, socket.IPPROTO_TCP, 2, 0, 1 << 1)
    sock.sendto(request, (0, 0))
    while True:
        data, _, flags, sender = sock.recvmsg(262144)
        if sender[0] or flags & socket.MSG_TRUNC or not data:
            raise ValueError("invalid netlink datagram")
        pos = 0
        while pos < len(data):
            length, kind, flags, seq, _ = struct.unpack_from("=IHHII", data, pos)
            if length < 16 or pos + length > len(data) or seq != 1 or flags & 0x10:
                raise ValueError("incomplete netlink dump")
            msg = data[pos+16:pos+length]
            if kind == 3:  # NLMSG_DONE
                if msg and struct.unpack_from("=i", msg)[0]:
                    raise ValueError("failed netlink dump")
                return
            if kind != 20:
                raise ValueError("unexpected netlink reply")
            yield diag_connection(msg)
            pos += (length + 3) & ~3


def diag_connections():
    # Materialize both families before updating any view. A partial dump
    # must be discarded in full if we switch to ss.
    with socket.socket(socket.AF_NETLINK, socket.SOCK_RAW, 4) as sock:  # NETLINK_SOCK_DIAG
        sock.settimeout(2)
        return [row for family in (socket.AF_INET, socket.AF_INET6)
                for row in diag_dump(sock, family)]


def snapshot(text, devices, interface=None, include_local=False, processes=None):
    local = set().union(*devices.values())
    selected = devices[interface] if interface else None
    result = {}
    for key, pair, src, dst, loopback, details in connections(text):
        if selected is not None and src not in selected:
            continue
        if not include_local and (dst in local or loopback):
            continue
        result[key] = pair
        if processes is not None:
            record_process(key, details, processes)
    return result


def nic_totals(names):
    rx = tx = 0
    for name in names:
        path = Path("/sys/class/net") / name / "statistics"
        rx += int((path / "rx_bytes").read_text())
        tx += int((path / "tx_bytes").read_text())
    return rx, tx


def byte_delta(old, new):
    return tuple(max(0, b-a) for a, b in zip(old, new))


def rates(previous, current, seconds, links=None, byte_counts=None):
    counts = collections.defaultdict(lambda: [0, 0, 0])
    for key, pair in current.items():
        down, up = byte_delta(previous.get(key, (0, 0)), pair)
        if links is not None:
            links[key] = down/seconds, up/seconds
        row = counts[key[0]]
        row[0] += down
        row[1] += up
        row[2] += 1
    if byte_counts is not None:
        byte_counts.update(counts)
    return {uid: [rx/seconds, tx/seconds, n] for uid, (rx, tx, n) in counts.items()}


class Stats:
    """Unsmoothened interval rates and exact observed byte increments."""
    def __init__(self):
        self.low = [math.inf, math.inf]
        self.high = [0, 0]
        self.total = [0, 0]

    def add(self, amounts, elapsed):
        for i in range(2):
            rate = amounts[i] / elapsed
            self.low[i] = min(self.low[i], rate)
            self.high[i] = max(self.high[i], rate)
            self.total[i] += amounts[i]


@functools.lru_cache(maxsize=4096)
def username(uid):
    try:
        return pwd.getpwuid(uid).pw_name
    except KeyError:
        return str(uid)


def speed(n, bits=False):
    """Format bytes per second without altering samples or graph limits."""
    if bits:
        n *= 8
    units = ("bps", "kbps", "Mbps", "Gbps", "Tbps") if bits else (
        "B/s", "KB/s", "MB/s", "GB/s", "TB/s")
    for suffix in units:
        if n < 999.995 or suffix == units[-1]:
            break
        n /= 1000
    return f"{n:.2f} {suffix}"


SCALES = ("shared", "auto", "log")


def spark(series, width, ascii_only=False, limit=0, logarithmic=False):
    values = list(series)[-width:]
    peak = limit or max(values, default=0) or 1
    levels = " _:-=+*#@" if ascii_only else " ▁▂▃▄▅▆▇█"
    ceiling = math.log1p(peak) if logarithmic else peak

    def glyph(x):
        if not x:
            return "." if ascii_only else "·"
        fraction = (math.log1p(x) if logarithmic else x) / ceiling
        return levels[max(1, math.ceil(min(1, fraction)*8))]

    return "".join(map(glyph, values)).rjust(width)


def uid_minimum():
    try:
        for line in Path("/etc/login.defs").read_text().splitlines():
            parts = line.split()
            if parts and parts[0] == "UID_MIN":
                return int(parts[1])
    except (OSError, ValueError, IndexError):
        pass
    return 1000


def scale_for(value):
    if value <= 0:
        return 0
    step = 10 ** math.floor(math.log10(value))
    return next(m * step for m in (1, 2, 5, 10) if m * step >= value)


class View:
    """Counters, stable graph scales and recent users for one interface."""
    def __init__(self, args):
        self.args = args
        self.previous = None
        self.rows = {}
        self.links = {}
        self.history = {}
        self.last_seen = {}
        self.scales = {}
        self.shared = {"system": [0, 0], "users": [0, 0]}
        self.nic_stats = Stats()
        self.stats = {None: Stats()}
        self.nic = (0., 0.)
        self.total = (0., 0., 0)

    def update(self, now, current, counters):
        old = self.previous
        self.previous = now, current, counters
        if old is None:
            return
        before, prev, old_nic = old
        elapsed = now-before
        self.links = {}
        amounts = {}
        self.rows = rates(prev, current, elapsed, self.links, amounts)
        amounts[None] = tuple(sum(pair[i] for pair in amounts.values()) for i in range(2))
        nic_bytes = byte_delta(old_nic, counters)
        self.nic_stats.add(nic_bytes, elapsed)
        self.nic = tuple(n/elapsed for n in nic_bytes)
        self.total = tuple(sum(x[i] for x in self.rows.values()) for i in range(3))
        for uid in self.rows:
            self.last_seen[uid] = now
        for uid, last in list(self.last_seen.items()):
            if now-last > self.args.hold:
                del self.last_seen[uid]
                del self.history[uid]
                del self.scales[uid]
            else:
                self.rows.setdefault(uid, [0.,0.,0])
        alpha = 1 - math.exp(-elapsed/self.args.smooth) if self.args.smooth else 1
        for uid, record in [*self.rows.items(), (None,self.total)]:
            if uid not in self.stats:
                self.stats[uid] = Stats()
            self.stats[uid].add(amounts.get(uid, (0,0)), elapsed)
            if uid not in self.history:
                self.history[uid] = collections.deque(maxlen=self.args.history)
                self.scales[uid] = [0, 0]
            hist = self.history[uid]
            point = list(record[:2])
            for i, scale in enumerate((self.args.rx_max, self.args.tx_max)):
                # Zero ends the current burst. Never carry its EMA into the next one.
                if point[i] and hist and hist[-1][i]:
                    point[i] = hist[-1][i]*(1-alpha) + point[i]*alpha
                if scale:
                    self.scales[uid][i] = scale
                elif point[i] > self.scales[uid][i]:
                    self.scales[uid][i] = scale_for(point[i])
            self.update_group_scale(uid)
            hist.append(point)

    def group_for(self, uid):
        if uid == 0 or uid < self.args.uid_min or username(uid) == "nobody":
            return "system"
        return "users"

    def update_group_scale(self, uid):
        if uid is None:
            return  # TOTAL TCP has its own scale
        group = self.shared[self.group_for(uid)]
        for i, value in enumerate(self.scales[uid]):
            group[i] = max(group[i], value)

    def graph(self, uid, direction, width):
        mode = self.args.scale
        limits = (self.scales.get(uid, (0, 0))
                  if uid is None or mode == "auto" else self.shared[self.group_for(uid)])
        series = (p[direction] for p in self.history.get(uid, ()))
        return spark(series, width, self.args.ascii, limits[direction], mode == "log")

    def reset_scale(self):
        self.shared = {"system": [0, 0], "users": [0, 0]}
        for uid, hist in self.history.items():
            for i, limit in enumerate((self.args.rx_max, self.args.tx_max)):
                self.scales[uid][i] = limit or scale_for(max(pair[i] for pair in hist))

            self.update_group_scale(uid)

    def groups(self):
        system, users = [], []
        for uid in self.rows:
            target = system if self.group_for(uid) == "system" else users
            target.append(uid)
        def key(uid):
            name = (username(uid).casefold(), uid)
            if self.args.sort == "user":
                return name
            column = SORTS.index(self.args.sort)
            return (self.rows[uid][column] * (-1 if self.args.order == "desc" else 1), *name)
        reverse = self.args.sort == "user" and self.args.order == "desc"
        return sorted(system, key=key, reverse=reverse), sorted(users, key=key, reverse=reverse)


class Monitor:
    def __init__(self, args):
        self.args = args
        self.processes = {}
        self.views = {}
        self.refresh()
        self.show_stats = True
        self.samples = 0
        self.use_diag = hasattr(socket, "AF_NETLINK")

    def refresh(self):
        self.devices = interfaces()
        if self.args.interface and self.args.interface not in self.devices:
            if not self.views:
                raise ValueError("Unknown interface. Available: " + ", ".join(self.devices))
            self.args.interface = None
        self.owners = collections.defaultdict(list)
        for name, ips in self.devices.items():
            for ip in ips:
                self.owners[ip].append(name)
        self.choices = [None, *(n for n in self.devices if n != "lo")]
        if "lo" in self.devices:
            self.choices.append("lo")
        self.views = {k:self.views.get(k) or View(self.args) for k in self.choices}

    @property
    def active(self):
        return self.views[self.args.interface]

    def switch(self, step):
        i = self.choices.index(self.args.interface)
        self.args.interface = self.choices[(i + step) % len(self.choices)]

    def read_connections(self, detail):
        if self.use_diag and not detail:
            try:
                return diag_connections()
            except (OSError, ValueError, struct.error):
                self.use_diag = False
        text = command("ss", "-HtnOiep" if detail else "-HtnOie", "state", "established")
        return connections(text)

    def sample(self, detail=False):
        if self.samples and self.samples % 30 == 0:
            self.refresh()
        self.processes = {}
        by_device = {k:{} for k in self.choices}
        for key, pair, src, dst, loopback, details in self.read_connections(detail):
            if detail:
                record_process(key, details, self.processes)
            local = dst in self.owners or loopback
            if not local or self.args.include_local:
                by_device[None][key] = pair
            for name in self.owners.get(src, ()):
                if not local or self.args.include_local or name == "lo":
                    by_device[name][key] = pair
        counters = {n:nic_totals([n]) for n in self.devices}
        counters[None] = tuple(sum(pair[i] for n,pair in counters.items()
                                   if n != "lo" or self.args.include_local) for i in range(2))
        now = time.monotonic()
        for name, view in self.views.items():
            view.update(now, by_device[name], counters[name])
        self.samples += 1

    def report(self):
        view = self.active
        fmt = functools.partial(speed, bits=self.args.bits)
        print(time.strftime("%F %T"), self.args.interface or "all",
              "NIC RX", fmt(view.nic[0]), "TX", fmt(view.nic[1]))
        print(f"{'USER':<18} {'DOWN':>13} {'UP':>13} {'CONN':>7}")
        def line(name, values):
            print(f"{name:<18} {fmt(values[0]):>13} {fmt(values[1]):>13} {values[2]:7}")
        for label, group in zip(("SYSTEM","USERS"),view.groups()):
            print(f"-- {label} ({len(group)})")
            for uid in group:
                line(username(uid),view.rows[uid])
        line("TOTAL TCP", view.total)


class Cursor:
    def __init__(self):
        self.query = ""
        self.editing = False
        self.active_only = False
        self.uid = None
        self.detail = False
        self.scroll = 0

    def groups(self, view):
        system, users = view.groups()
        if not self.query and not self.active_only:
            return system, users
        query = self.query.casefold()

        def matches(uid):
            if self.active_only and not any(view.rows[uid][:2]):
                return False
            return query in username(uid).casefold() or query == str(uid)

        return [u for u in system if matches(u)], [u for u in users if matches(u)]

    def edit(self, key):
        if key == 27:
            self.query = ""
            self.editing = False
        elif key in (10, 13, curses.KEY_ENTER):
            self.editing = False
        elif key in (8, 127, curses.KEY_BACKSPACE):
            self.query = self.query[:-1]
        elif 32 <= key <= 126 and len(self.query) < 24:
            self.query += chr(key)

    def move(self, groups, step):
        ids = groups[0] + groups[1]
        if self.detail:
            self.scroll = max(0, self.scroll + step)
        elif self.uid in ids:
            self.uid = ids[min(len(ids)-1, max(0, ids.index(self.uid)+step))]
        elif ids:
            self.uid = ids[0 if step > 0 else -1]

    def enter(self, groups):
        if self.detail:
            self.detail = False
        elif self.uid in groups[0] or self.uid in groups[1]:
            self.detail = True
        elif groups[1] or groups[0]:
            self.uid = (groups[1] or groups[0])[0]
            self.detail = True
        self.scroll = 0

    def tab(self, groups):
        if not self.detail:
            target = groups[1] if self.uid in groups[0] else groups[0]
            if target:
                self.uid = target[0]


def stat_fields(stats, i, fmt):
    if not stats or not math.isfinite(stats.low[i]):
        return "-", "-", "-"
    return fmt(stats.low[i]), fmt(stats.high[i]), speed(stats.total[i]).removesuffix("/s")


def draw_stats(put, y, groups, fmt):
    put(y,1,f"{'SESSION':<12}{'MIN':>15}{'MAX':>15}{'TOTAL':>16}",3,True)
    for name, stats in groups:
        for i, direction in enumerate(("DOWN","UP")):
            y += 1
            low, high, total = stat_fields(stats, i, fmt)
            label = f"{name} {direction}"
            put(y,1,f"{label:<12}{low:>15}{high:>15}{total:>16}",i+1)


def draw_detail(put, monitor, cursor, h, w, fmt):
    view = monitor.active
    uid = cursor.uid
    down, up, count = view.rows.get(uid, (0,0,0))
    put(1,1,f"{username(uid)}   UID {uid}   |   {count} TCP   |   m: {view.args.scale}",3,True)
    for i,(label,value) in enumerate((("DOWN",down),("UP",up))):
        put(2+i,1,f"{label:<4} {fmt(value):>12}",i+1,True)
        put(2+i,20,view.graph(uid,i,min(w-22,view.args.history)),i+1)
    entries = [(key,pair) for key,pair in view.links.items() if key[0] == uid]
    entries.sort(key=lambda item: (-sum(item[1]),item[0]))
    extra = 3 if monitor.show_stats else 0
    if extra:
        draw_stats(put,4,[("USER",view.stats.get(uid))],fmt)
    slots = h-7-extra
    cursor.scroll = min(cursor.scroll,max(0,len(entries)-slots))
    first = cursor.scroll
    label = f"{first+1}-{min(first+slots,count)} / {count}" if count else "no active sockets"
    put(4+extra,1,f"TCP by total rate   {label}  ".ljust(w-3,"-"),3)
    pid_width = min(25,max(0,w-70)) if w>=84 else 0
    peer_width = w-37-pid_width
    put(5+extra,1,"L.PORT",0,True)
    put(5+extra,9,"REMOTE ENDPOINT",0,True)
    if pid_width:
        put(5+extra,9+peer_width,"PID / PROCESS",0,True)
    put(5+extra,w-27,"DOWN".rjust(12),1,True)
    put(5+extra,w-14,"UP".rjust(12),2,True)
    for y, (key,(rx,tx)) in enumerate(entries[first:first+slots],6+extra):
        _,_,local,peer = key
        put(y,1,local.rsplit(":",1)[1].rjust(6))
        if len(peer) >= peer_width:
            peer = peer[:9]+"..."+peer[-(peer_width-13):]
        put(y,9,peer)
        if pid_width:
            put(y,9+peer_width,monitor.processes.get(key,"-")[:pid_width-1])
        put(y,w-27,fmt(rx).rjust(12),1)
        put(y,w-14,fmt(tx).rjust(12),2)
    put(h-1,1,"Esc/Enter back  j/k scroll  < > NIC  b units  t stats  ? help  q quit"
        if w>=74 else "Esc back  j/k scroll  < > NIC  b units  ? help  q quit",3)


SHORTCUTS = (
    ("Left/Right", "Change interface", "n", "Sort by user"),
    ("Up/Down j/k", "Select or scroll", "d / u", "Sort down / up"),
    ("Tab", "Switch group", "c", "Sort connections"),
    ("Enter", "Details / back", "s / r", "Cycle / reverse sort"),
    ("h", "Highlight self", "m", "Cycle graph scale"),
    ("b", "Bytes / bits", "g", "Recalculate scale"),
    ("t", "Session stats", "[ / ]", "Interval x0.5 / x2"),
    ("Space", "Pause / resume", "Esc", "Back / deselect / quit"),
    ("/", "Filter name/UID", "a", "Active only"),
)


# Terminal rendition of docs/brand/logo-dark.svg. Keep the CLI standalone.
HELP_LOGO = (
    ("▄▄        ▄  ", "                    ", "      █                █"),
    ("██ ▄██▄ ▄███▄", "▄  ▄  ▄▄▄  ▄▄▄  ▄▄▄ ", "▄▄▄▄  █  ▄▄▄   ▄▄▄  ▄▄▄█"),
    ("██  ▀▀    █  ", "█  █ █▄▄  █▄▄▄█ █▀  ", "█▀  █ █ █   █  ▄▄█ █   █"),
    ("██   ▄ ▄█ █  ", "█  █  ▄▄█ █▄▄▄  █   ", "█   █ █ █   █ █  █ █   █"),
    (" ▀█▄▄▄▄▄▄█▀  ", " ▀▀▀ ▀▀▀   ▀▀▀  ▀   ", "▀   ▀ ▀  ▀▀▀   ▀▀▀  ▀▀▀▀"),
)


def draw_help(put, h, w, ascii_only=False):
    width = min(w-1, 74)
    spare = h - len(SHORTCUTS) - 2
    banner = len(HELP_LOGO)+1 if spare >= len(HELP_LOGO)+1 else 0
    x, y = (w-width)//2, (spare-banner)//2
    heading = " usernload  |  Keyboard shortcuts "
    if banner:
        put(y, x, "+"+"-"*(width-2)+"+", 3, True)
        for i, (icon, user, nload) in enumerate(HELP_LOGO, 1):
            put(y+i, x, "|"+" "*(width-2)+"|")
            left = x + (width-len(icon)-3-len(user)-len(nload))//2
            for part, color in ((icon, 2), ("   "+user, 0), (nload, 1)):
                if ascii_only:
                    part = part.translate(str.maketrans("█▀▄", "#^-"))
                put(y+i, left, part, color, True)
                left += len(part)
        y += banner
        heading = " Keyboard shortcuts "
    for dy, label in ((0, heading), (len(SHORTCUTS)+1, " ? / Esc close    q quit ")):
        put(y+dy, x, "+"+label.center(width-2, "-")+"+", 3, True)
    for line, (key, action, key2, action2) in enumerate(SHORTCUTS, 1):
        put(y+line, x, "|"+" "*(width-2)+"|")
        put(y+line, x+2, key, 1, True)
        put(y+line, x+14, action)
        put(y+line, x+width//2, key2, 1, True)
        put(y+line, x+width//2+7, action2)


def draw(win, monitor, offsets, cursor, paused, help_open=False):
    h, w = win.getmaxyx()
    win.erase()
    def put(y, x, s, color=0, bold=False, extra=0):
        if y < h and x < w-1:
            style = curses.color_pair(color) if curses.has_colors() else 0
            win.addnstr(y, x, s, w-x-1, style | extra | (curses.A_BOLD if bold else 0))
    if h < 11 or w < 64:
        put(0, 0, "Resize to 64 x 11 or larger. q: quit")
        win.refresh()
        return
    mon = monitor.active
    args = mon.args
    fmt = functools.partial(speed, bits=args.bits)
    name_w = min(22, max(12, w//6))
    dx, ux, cx = name_w+1, name_w+14, name_w+27
    wide = monitor.show_stats and w >= 150
    stacked = monitor.show_stats and not wide and h >= 15
    stride = 3 if stacked else 1
    stats_x = cx+7
    gx = stats_x + (80 if wide else 0)
    width = min(args.history, (w-gx-4)//2)
    tx = gx+width+2
    state = "PAUSED" if paused else ("sampling" if monitor.samples < 2 else "LIVE")
    index = monitor.choices.index(args.interface)+1
    tag = f"{time.strftime('%H:%M:%S')}  {state}"
    title = f"usernload  < {args.interface or 'all'} >  {index}/{len(monitor.choices)}"
    if w >= 86:
        title += "   " + socket.gethostname().split('.')[0][:16]
    put(0,1,title,1,True)
    put(0,w-len(tag)-2,tag,3,True)
    if cursor.detail:
        draw_detail(put, monitor, cursor, h, w, fmt)
        if help_open:
            draw_help(put, h, w, args.ascii)
        win.refresh()
        return
    put(1,1,"NIC",0,True)
    put(1,6,f"RX {fmt(mon.nic[0]):>12}",1,True)
    put(1,24,f"TX {fmt(mon.nic[1]):>12}",2,True)
    put(1,42,f"every {args.interval:g}s")
    mode = args.scale + (" fixed" if args.rx_max and args.tx_max else " mixed" if args.rx_max or args.tx_max else "")
    smooth = f"EMA {args.smooth:g}s" if args.smooth else "raw"
    put(2,1,f"TCP {args.sort} {args.order} | m: {mode} | {width} pts  {smooth}")
    for x,label,key,color in [(1,"USER","user",0),(dx,"DOWN","down",1),
                              (ux,"UP","up",2),(cx,"CONN","connections",0)]:
        mark = ("^" if args.order == "asc" else "v") if args.ascii else ("↑" if args.order == "asc" else "↓")
        title = label + (mark if args.sort == key else "")
        put(3,x,title if x == 1 else title.rjust(5 if x == cx else 12),color,True)
    if wide:
        for i, direction in enumerate(("DOWN","UP")):
            labels = "".join(f"{direction+' '+key:>13}" for key in ("MIN","MAX","TOTAL"))
            put(3,stats_x+39*i,labels,i+1,True)
    put(3,gx,("DOWN HISTORY" if width>=12 else "DOWN")[:width],1,True)
    put(3,tx,("UP HISTORY" if width>=12 else "UP")[:width],2,True)

    def row(y, uid):
        total = uid is None
        a,b,c = mon.total if total else mon.rows[uid]
        name = "TOTAL TCP" if total else username(uid)
        mine = args.highlight and uid == os.getuid()
        selected = not total and uid == cursor.uid
        def cell(x, text, color=0, offset=0):
            reverse = 0
            if selected:
                reverse = curses.A_REVERSE
            elif mine:
                if args.row_colors:
                    color += 4
                else:
                    reverse = curses.A_REVERSE
            put(y+offset,x,text,color,total or mine,reverse)
        if mine or selected:
            cell(0," " * (w-1))
        cell(1,name[:name_w-1],3 if total else 0)
        cell(dx,fmt(a).rjust(12),1)
        cell(ux,fmt(b).rjust(12),2)
        cell(cx,str(c).rjust(5))
        for i,x in enumerate((gx,tx)):
            cell(x,mon.graph(uid,i,width),i+1)
            if wide or (stacked and not total):
                low, high, amount = stat_fields(mon.stats.get(uid),i,fmt)
                if wide:
                    cell(stats_x+39*i,f"{low:>13}{high:>13}{amount:>13}",i+1)
                else:
                    direction = ("DOWN","UP")[i]
                    line = f"  {direction:<4}  MIN {low:>12}  MAX {high:>12}  TOTAL {amount:>12}"
                    cell(0,line.ljust(w-1),i+1,i+1)

    system, users = cursor.groups(mon)
    filtering = cursor.active_only or cursor.query or cursor.editing
    if filtering:
        count = len(system) + len(users)
        label = "ACTIVE" if cursor.active_only else "ALL"
        query = "/" + cursor.query + ("_" if cursor.editing else "")
        put(2,1,f"{label}  {query}  {count}/{len(mon.rows)} users".ljust(w-2),3,True)
    focus = 0 if cursor.uid in system else 1
    extra = 5 if monitor.show_stats and h >= 14+2*stride else 0
    if extra:
        draw_stats(put,h-8,[("NIC",mon.nic_stats),("TCP",mon.stats[None])],fmt)
    space = (h-9-extra)//stride
    sys_slots = min(len(system),max(1,space//3,space-len(users)))
    y = 4
    for idx,(label,group,slots) in enumerate((("SYSTEM",system,sys_slots),
                                               ("USERS",users,space-sys_slots))):
        if cursor.uid in group:
            pos = group.index(cursor.uid)
            offsets[idx] = max(pos-slots+1,min(pos,offsets[idx]))
        start = offsets[idx] = min(max(0,offsets[idx]),max(0,len(group)-slots))
        title = ("> " if focus == idx else "  ") + f"{label}  {len(group)}"
        if len(group) > slots:
            title += f"   {start+1}-{start+slots}"
        put(y,1,(title+"  ").ljust(w-3,"-"),3 if focus == idx else 0)
        if group and w >= len(title)+42:
            for i, direction in enumerate(("DOWN", "UP")):
                subtotal = sum(mon.rows[uid][i] for uid in group)
                put(y,w-40+19*i,f" {direction:>4} {fmt(subtotal):>12} ",i+1,True)
        y += 1
        for uid in group[start:start+slots]:
            row(y,uid)
            y += stride
    put(h-3,1,"-"*(w-3))
    row(h-2,None)
    helptext = "Left/Right NIC  j/k select  Enter details  / filter  a active  t stats  ? help  q quit"
    if w < len(helptext)+3:
        helptext = "j/k select  Enter view  / filter  a active  ? help  q quit"
    if cursor.editing:
        helptext = "Type name or UID    Enter apply    Esc clear"
    elif filtering:
        helptext = "Enter details  / filter  a active  Esc clear  ? help  q quit"
    put(h-1,1,helptext,3)
    if help_open:
        draw_help(put, h, w, args.ascii)
    win.refresh()


def interactive(win, mon):
    try:
        curses.curs_set(0)
    except curses.error:
        pass
    if curses.has_colors():
        bg = curses.COLOR_BLACK
        try:
            curses.use_default_colors()
            bg = -1
        except curses.error:
            pass
        for idx, fg in enumerate((curses.COLOR_CYAN,curses.COLOR_GREEN,curses.COLOR_YELLOW),1):
            curses.init_pair(idx, fg, bg)
    mon.args.row_colors = False
    if curses.has_colors() and curses.COLOR_PAIRS >= 7 and curses.COLORS >= 8:
        try:
            bg = 24 if curses.COLORS >= 256 else curses.COLOR_BLUE
            for idx, fg in enumerate((curses.COLOR_WHITE, curses.COLOR_CYAN, curses.COLOR_GREEN),4):
                curses.init_pair(idx,fg,bg)
            mon.args.row_colors = True
        except curses.error:
            pass
    win.keypad(True)
    curses.set_escdelay(100)
    cursor = Cursor()
    help_open = False
    offsets, paused, due = [0,0], False, 0.
    while True:
        if not paused and time.monotonic() >= due:
            started = time.monotonic()
            mon.sample(cursor.detail)
            due = started + mon.args.interval
            if due <= time.monotonic():
                due = time.monotonic() + mon.args.interval
        draw(win, mon, offsets, cursor, paused, help_open)
        win.timeout(500 if paused else max(1,int((due-time.monotonic())*1000)))
        k = win.getch()
        if cursor.editing:
            cursor.edit(k)
            continue
        if k == ord("q"):
            break
        if k == ord("?"):
            help_open = not help_open
            continue
        if help_open:
            if k == 27:
                help_open = False
            continue
        if k == 27:
            if cursor.detail:
                cursor.detail = False
            elif cursor.query or cursor.active_only:
                cursor.query = ""
                cursor.active_only = False
                offsets = [0,0]
            elif cursor.uid is not None:
                cursor.uid = None
            else:
                break
            continue
        if not cursor.detail and k in (ord("/"), ord("a")):
            cursor.uid = None
            offsets = [0,0]
            if k == ord("/"):
                cursor.editing = True
            else:
                cursor.active_only = not cursor.active_only
            continue
        if k in (10,13,curses.KEY_ENTER):
            cursor.enter(cursor.groups(mon.active))
            continue
        if k in (curses.KEY_LEFT,curses.KEY_RIGHT):
            cursor.scroll = 0
            mon.switch(1 if k == curses.KEY_RIGHT else -1)
            offsets = [0,0]
        elif k == 9:
            cursor.tab(cursor.groups(mon.active))
        elif k == ord("t"):
            mon.show_stats = not mon.show_stats
        elif k == ord("h"):
            mon.args.highlight = not mon.args.highlight
        elif k == ord("b"):
            mon.args.bits = not mon.args.bits
        elif k == ord("m"):
            mon.args.scale = SCALES[(SCALES.index(mon.args.scale)+1) % len(SCALES)]
        elif k == ord("g"):
            mon.active.reset_scale()
        elif k in map(ord,"sudnc"):
            a = mon.args
            if k == ord("s"):
                a.sort = SORTS[(SORTS.index(a.sort)+1)%len(SORTS)]
            else:
                a.sort = dict(u="up",d="down",n="user",c="connections")[chr(k)]
            a.order = "asc" if a.sort == "user" else "desc"
            offsets = [0,0]
        elif k == ord("r"):
            mon.args.order = "asc" if mon.args.order == "desc" else "desc"
            offsets = [0,0]
        elif k in (ord("j"),curses.KEY_DOWN):
            cursor.move(cursor.groups(mon.active),1)
        elif k in (ord("k"),curses.KEY_UP):
            cursor.move(cursor.groups(mon.active),-1)
        elif k == ord(" "):
            paused = not paused
            if not paused:
                for view in mon.views.values():
                    view.previous = None
                due = 0
        elif k in (ord("["),ord("]")):
            mon.args.interval = min(60,max(.25,mon.args.interval*(2 if k==93 else .5)))
            due = 0


def main():
    parser = argparse.ArgumentParser(prog="usernload", description=__doc__)
    parser.add_argument("-i","--interface",help="filter by interface local addresses")
    parser.add_argument("-t","--interval",type=float,default=1,help="seconds between samples (default 1)")
    parser.add_argument("--history",type=int,default=60,help="samples to retain per user")
    parser.add_argument("-s","--sort",choices=SORTS,default="user")
    parser.add_argument("--order",choices=("asc","desc"),help="default: names ascending, numbers descending")
    parser.add_argument("--uid-min",type=int,default=uid_minimum(),help="first regular UID (login.defs)")
    parser.add_argument("--hold",type=float,default=15,help="keep disconnected rows for N seconds")
    parser.add_argument("--scale", choices=SCALES, default="shared",
                        help="history scale: shared linear (default), per-user auto, or shared log; m cycles")
    parser.add_argument("--smooth",type=float,default=3,help="graph EMA time constant in seconds; 0 for raw")
    parser.add_argument("--rx-max",type=float,default=0,help="fixed download scale in bytes/s (0: peak hold)")
    parser.add_argument("--tx-max",type=float,default=0,help="fixed upload scale in bytes/s (0: peak hold)")
    parser.add_argument("--include-local",action="store_true",help="include local peers (implicit on lo)")
    parser.add_argument("-b","--bits",action="store_true",
                        help="display bit rates (kbps/Mbps/Gbps); press b to toggle")
    highlight = parser.add_mutually_exclusive_group()
    highlight.add_argument("--highlight", action="store_true",
                           help="highlight your UID at startup (default off; h toggles)")
    highlight.add_argument("--no-highlight", dest="highlight", action="store_false",
                           help=argparse.SUPPRESS)
    highlight.add_argument("highlight_cmd", nargs="?", choices=["highlight"],
                           help="alias for --highlight")
    parser.set_defaults(highlight=False)
    parser.add_argument("--ascii",action="store_true",help="ASCII graphs")
    parser.add_argument("--once",action="store_true",help="print a single interval and exit")
    parser.add_argument("--version",action="version",version="%(prog)s "+__version__)
    args = parser.parse_args()
    args.highlight = args.highlight or args.highlight_cmd == "highlight"
    if not .25 <= args.interval <= 60 or not 1 <= args.history <= 3600:
        parser.error("interval must be 0.25..60 and history must be 1..3600")
    if args.uid_min < 0 or any(not math.isfinite(v) or v<0 for v in
                                (args.hold,args.smooth,args.rx_max,args.tx_max)):
        parser.error("UID threshold, hold, smoothing and limits must be nonnegative and finite")
    if not args.order:
        args.order = "asc" if args.sort == "user" else "desc"
    args.ascii |= "UTF" not in locale.getpreferredencoding().upper()
    try:
        mon = Monitor(args)
        if args.once or not (sys.stdin.isatty() and sys.stdout.isatty()):
            mon.sample()
            time.sleep(args.interval)
            mon.sample()
            mon.report()
        else:
            curses.wrapper(interactive, mon)
    except KeyboardInterrupt:
        return 130
    except (OSError,ValueError,RuntimeError,subprocess.TimeoutExpired,curses.error) as exc:
        parser.exit(1, f"usernload: {exc}\n")
    return 0


if __name__ == "__main__":
    sys.exit(main())
