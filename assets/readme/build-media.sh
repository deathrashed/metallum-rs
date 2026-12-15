#!/usr/bin/env bash
# Rebuilds every README media file. Needs the rd-readme-forge scripts (SK), vhs, ffmpeg with libwebp,
# rsvg-convert, magick and oxipng, plus a release build of app/ (cargo build --release).
# The demo runs offline: the tape points HOME at the fixture cache and every proxy at a dead port.
set -euo pipefail
cd "$(dirname "$0")/../.."

SK=${README_FORGE:-$HOME/.agents/skills/rd-readme-forge}
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

# 1. Banner: METALLUM x Rust wordmark in a dark terminal window, then centre the typed line, shrink and label it.
#    wordmark.png is wordmark.svg exported transparent (rsvg cannot render its pattern fill):
#    inkscape assets/readme/wordmark.svg --export-type=png --export-filename=assets/readme/wordmark.png \
#      --export-width=2160 --export-background-opacity=0
python3 "$SK/scripts/header.py" --wordmark assets/readme/wordmark.png --accent '#f6d391' \
  --window-title 'metallum-rs  -  zsh' \
  --command 'search • resolve • parse • crawl • serve' --listing '' \
  --no-shadow --out assets/readme/header.svg
python3 assets/readme/fix-header.py assets/readme/header.svg "$tmp" 64

# 2. Real terminal recording from the committed tape (edit demo.tape, not this script).
#    The demo runs against the live site. Warm a scratch HOME first (paced, about a minute) so the
#    recording shows cached output instantly and your real cache is never touched.
export DEMO_HOME=${DEMO_HOME:-$tmp/home}
mkdir -p "$DEMO_HOME"
m=app/target/release/metallum
HOME=$DEMO_HOME $m band "Metallica" --album "Ride the Lightning" >/dev/null
HOME=$DEMO_HOME $m album "Ride the Lightning" --artist "Metallica" >/dev/null
HOME=$DEMO_HOME $m similar "Metallica" --album "Ride the Lightning" >/dev/null
HOME=$DEMO_HOME $m links "Metallica" --album "Ride the Lightning" >/dev/null
bash "$SK/scripts/record.sh" assets/readme/demo.tape assets/readme/demo.webp

ls -l assets/readme
