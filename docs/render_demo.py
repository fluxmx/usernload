"""Run from the repository root with PYTHONPATH=. python3 docs/render_demo.py.

Requires Pillow and DejaVu Sans Mono. Only synthetic counters reach the UI.
"""
from math import sin
from types import SimpleNamespace
from unittest.mock import patch

from PIL import Image, ImageDraw, ImageFont
import usernload as app

names = {0: "root", 1001: "alice", 1002: "bob", 1003: "chris"}
args = SimpleNamespace(interface="eth0", uid_min=1000, sort="user", order="asc",
                       smooth=1, scale="shared", ascii=False, history=60, hold=15,
                       rx_max=0, tx_max=0, highlight=False, bits=False, interval=1)
font = ImageFont.truetype("DejaVuSansMono.ttf", 16)
bold = ImageFont.truetype("DejaVuSansMono-Bold.ttf", 16)
colors = ["#d6e1ef", "#60e3c0", "#89baff", "#efc17c"]


class Screen:
    def getmaxyx(self):
        return 15, 116

    def erase(self):
        self.image = Image.new("RGB", (1192, 412), "#0e1726")
        self.canvas = ImageDraw.Draw(self.image)
        self.canvas.rectangle((0, 0, 1192, 47), fill="#1c2a40")
        for i, color in enumerate(["#ff807a", "#f6c46a", "#64d6a5"]):
            self.canvas.ellipse((21+i*22, 18, 32+i*22, 29), fill=color)
        self.canvas.text((97, 14), "usernload   /   simulated traffic", font=bold, fill=colors[0])
        self.canvas.text((1168, 23), self.caption, font=bold, fill=colors[1], anchor="rm")

    def addnstr(self, y, x, text, limit, style):
        fg = colors[style & 3]
        px, py = 16+x*10, 63+y*22
        if style & app.curses.A_REVERSE:
            self.canvas.rectangle((px, py, px+10*min(limit,len(text))-1, py+21), fill="#334966")
        for j, char in enumerate(text[:limit]):
            left = px+j*10
            if char in "▁▂▃▄▅▆▇█":
                height = round((ord(char)-0x2580)*2.5)
                self.canvas.rectangle((left, py+20-height, left+8, py+19), fill=fg)
            elif char != " ":
                self.canvas.text((left, py), char, font=bold if style & app.curses.A_BOLD else font, fill=fg)

    def refresh(self):
        pass


def render():
    screen, cursor = Screen(), app.Cursor()
    monitor = app.Monitor(args)
    frames, counters = [], {}
    for t in range(60):
        for j, uid in enumerate(names):
            count = (2, 5, 4, 3)[j]
            for k in range(count):
                key = (uid, str(k), f"192.0.2.1:{51000+100*j+k}", f"203.0.113.{1+k}:443")
                monitor.processes[key] = f"{2200+j}/worker"
                rx, tx = counters.get(key, (0, 0))
                down = (5, 70, 28, 12)[j]*(1+.41*sin(t*.55+j*2)+.17*sin(t*1.3))
                up = (130, 4, 35, 20)[j]*(1+.46*sin(t*.71-j*2))
                counters[key] = (rx+int(down*1e6*(k+1)*2/(count*(count+1))), tx+int(up*1e6*(count-k)*2/(count*(count+1))))
        nic = tuple(int(sum(pair[i] for pair in counters.values())*1.04) for i in range(2))
        monitor.active.update(t, counters.copy(), nic)
        monitor.samples += 1
        if t < 30:
            continue
        cursor.uid = 1001 if 38 <= t < 53 else None
        cursor.detail = 41 <= t < 52
        monitor.show_stats = 41 <= t < 52
        args.bits = t >= 53
        screen.caption = ("TCP by user" if t < 38 else "Down   Select alice" if t < 41
                          else "Enter   Inspect connections" if t < 52 else "Esc   Back" if t < 53
                          else "b   Switch to bits/s")
        with patch("usernload.time.strftime", return_value=f"12:00:{t:02}"):
            app.draw(screen, monitor, [0, 0], cursor, False)
        frames.append(screen.image.quantize(colors=96))
    frames[0].save("docs/demo.gif", save_all=True, append_images=frames[1:],
                   loop=0, duration=400, optimize=True)


if __name__ == "__main__":
    with patch.object(app, "interfaces", return_value={"eth0": set(), "lo": set()}), \
         patch.object(app, "username", side_effect=names.get), \
         patch.object(app.socket, "gethostname", return_value="demo"), \
         patch.object(app.curses, "has_colors", return_value=True), \
         patch.object(app.curses, "color_pair", side_effect=lambda n: n):
        render()
