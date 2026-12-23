"""Render synthetic terminal cells produced by the Rust UI via build-demo.sh."""
import json
import sys
from pathlib import Path

from PIL import Image, ImageChops, ImageDraw, ImageFont

BOLD, SELECT = 8, 16
font = ImageFont.truetype("DejaVuSansMono.ttf", 16)
bold = ImageFont.truetype("DejaVuSansMono-Bold.ttf", 16)
colors = ["#d6e1ef", "#60e3c0", "#89baff", "#efc17c"]


class Screen:
    def erase(self):
        self.image = Image.new("RGB", (1192, 654), "#0e1726")
        self.canvas = ImageDraw.Draw(self.image)
        self.canvas.rectangle((0, 0, 1192, 47), fill="#1c2a40")
        for i, color in enumerate(["#ff807a", "#f6c46a", "#64d6a5"]):
            self.canvas.ellipse((21+i*22, 18, 32+i*22, 29), fill=color)
        self.canvas.text((97, 14), "usernload   /   simulated traffic", font=bold, fill=colors[0])
        self.canvas.text((1168, 23), self.caption, font=bold, fill=colors[1], anchor="rm")

    def draw(self, grid):
        self.erase()
        for y, row in enumerate(grid):
            for x, (char, style) in enumerate(row):
                px, py = 16 + x * 10, 63 + y * 22
                fg = colors[style & 3]
                if self.help_open and 4 <= y < 21 and 21 <= x < 95:
                    self.canvas.rectangle((px, py, px+9, py+21), fill="#1c2a40")
                if style & SELECT:
                    self.canvas.rectangle((px, py, px+9, py+21), fill="#334966")
                if char in "▀▄█" and style & BOLD:
                    top = py + (11 if char == "▄" else 0)
                    bottom = py + (10 if char == "▀" else 21)
                    self.canvas.rectangle((px, top, px+9, bottom), fill=fg)
                elif char in "▁▂▃▄▅▆▇█":
                    height = round((ord(char)-0x2580)*2.5)
                    self.canvas.rectangle((px, py+20-height, px+8, py+19), fill=fg)
                elif char != " ":
                    self.canvas.text((px, py), char, font=bold if style & BOLD else font, fill=fg)


def render():
    screen = Screen()
    frames = []
    for t, grid in enumerate(json.loads(Path(sys.argv[1]).read_text()), 30):
        screen.help_open = 60 <= t < 72
        screen.caption = ("Live rates and 5-minute averages" if t < 34 else
                          "t   Expand session statistics" if t < 37 else
                          "/   Filter by name or UID" if t < 42 else
                          "Enter   Apply filter" if t < 45 else
                          "Enter   RTT and retransmissions" if t < 54 else
                          "b   Switch to bits/s" if t < 60 else
                          "?   Keyboard shortcuts" if t < 66 else "Tab   Mouse and preferences"
                          if t < 72 else "Enter   NFS servers")
        screen.draw(grid)
        if not frames:
            palette = screen.image.quantize(colors=64)
        frame = screen.image.quantize(palette=palette, dither=0)
        # Reserve index 255 for unchanged pixels so Git stores a smaller GIF.
        indices = Image.frombytes("L", frame.size, frame.tobytes())
        if frames:
            same = ImageChops.difference(indices, previous).point([255] + [0]*255)
            frame.paste(255, mask=same)
        previous = indices
        frames.append(frame)
    frames[0].save("docs/demo.gif", save_all=True, append_images=frames[1:],
                   loop=0, duration=400, transparency=255, disposal=1, optimize=False)


if __name__ == "__main__":
    render()
