"""Finish header.svg after rd-readme-forge's header.py.

header.py draws the typed line at the bottom left, under an empty subtitle row. This script
recompresses the embedded wordmark (PNG8 + oxipng), centres the typed line under the wordmark and
shortens the card, colours the bullets in the accent, writes a real title, desc and aria-label, and
spells the reduced-motion rule the way check_motion_svg.py expects.

Usage: fix-header.py SVG TMPDIR COLORS
"""
import base64
import re
import subprocess
import sys

ACCENT = "#f6d391"
WIDTH = 900
HEIGHT = 310    # card height once the empty subtitle row is gone
BASELINE = 280  # typed line baseline, just under the wordmark
LABEL = "metallum-rs: search, resolve, parse, crawl, serve"
DESC = ("METALLUM wordmark with the Rust gear in a dark terminal window; "
        "the line search, resolve, parse, crawl, serve types out beneath it.")

path, tmp, colors = sys.argv[1], sys.argv[2], sys.argv[3]
svg = open(path, encoding="utf-8").read()

# 1. Smaller wordmark payload.
m = re.search(r'href="data:image/png;base64,([^"]+)"', svg)
open(f"{tmp}/w.png", "wb").write(base64.b64decode(m.group(1)))
subprocess.run(["magick", f"{tmp}/w.png", "-strip", "-colors", colors, f"PNG8:{tmp}/w2.png"], check=True)
subprocess.run(["oxipng", "-q", "-o", "max", "--strip", "all", f"{tmp}/w2.png"], check=True)
svg = svg.replace(m.group(1), base64.b64encode(open(f"{tmp}/w2.png", "rb").read()).decode())

# 2. Shorter card: every height="<old>" (root, card clip, background) and the viewBox.
old_h = re.search(r'viewBox="0 0 \d+ (\d+)"', svg).group(1)
svg = svg.replace(f'viewBox="0 0 {WIDTH} {old_h}"', f'viewBox="0 0 {WIDTH} {HEIGHT}"')
svg = svg.replace(f'height="{old_h}"', f'height="{HEIGHT}"')

# 3. Centre the prompt, typed text and cursor; the typing clip moves with the group.
chevron = re.search(r'<text class="t" x="([\d.]+)" y="([\d.]+)"[^>]*>&#8250;</text>', svg)
clip = re.search(r'<clipPath id="typed">\s*<rect x="([\d.]+)" y="[\d.]+" width="([\d.]+)"', svg)
left = float(chevron.group(1))
right = float(clip.group(1)) + float(clip.group(2))
dx = (WIDTH - (right - left)) / 2 - left
dy = BASELINE - float(chevron.group(2))
start = chevron.start()
end = svg.index("</g>", svg.index('<g class="stat">')) + len("</g>")
svg = svg[:start] + f'<g transform="translate({dx:.1f} {dy:.1f})">' + svg[start:end] + "</g>" + svg[end:]

# 4. Accessible name first, so the bullet swap below only meets the two <text> lines.
svg = re.sub(r'aria-label="[^"]*"', f'aria-label="{LABEL}"', svg, count=1)

# 5. Accent bullets inside the typed text (monospace, so the typing clip still lines up).
svg = re.sub(r'(<text class="t" x="[\d.]+" y="[\d.]+" font-size="[\d.]+" fill="#eff0f1">)([^<]*)(</text>)',
             lambda m: m.group(1) + m.group(2).replace(" • ", f' <tspan fill="{ACCENT}">•</tspan> ') + m.group(3),
             svg)

# 6. Description and reduced-motion spelling.
svg = re.sub(r"<title>[^<]*</title>(<desc>[^<]*</desc>)?",
             f"<title>metallum-rs</title><desc>{DESC}</desc>", svg, count=1)
svg = re.sub(r"@media\s*\(prefers-reduced-motion:\s*reduce\)", "@media (prefers-reduced-motion: reduce)", svg)

open(path, "w", encoding="utf-8").write(svg)
