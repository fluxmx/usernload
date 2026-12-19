#!/usr/bin/env bash
# Build from the checkout and decode every frame before publishing it.
set -euo pipefail
cd "$(dirname "$0")/.."
frames=$(mktemp)
trap 'rm -f -- "$frames"' EXIT
USERNLOAD_DEMO_FRAMES="$frames" cargo test --locked ui::tests::demo_frames -- --exact
python3 docs/render_demo.py "$frames"
python3 - <<'PY'
from PIL import Image

with Image.open("docs/demo.gif") as demo:
    if demo.format != "GIF" or not demo.is_animated:
        raise SystemExit("Expected an animated GIF")
    for frame in range(demo.n_frames):
        demo.seek(frame)
        demo.load()
    print(f"Validated {demo.n_frames} frames at {demo.size}")
PY
