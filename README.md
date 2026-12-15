<div align="center">

<p align="center">
  <img src="assets/readme/header.svg" width="900" alt="METALLUM wordmark with the Rust gear in a terminal window typing search, resolve, parse, crawl, serve">
</p>

<p align="center">
  <a href="https://www.rust-lang.org/"><img src="https://img.shields.io/badge/rust-edition%202024-5b2c2c?style=for-the-badge&logo=rust&logoColor=f6d391" alt="Rust edition 2024"></a>
  <a href="#development"><img src="https://img.shields.io/badge/tests-280%20passing-5b2c2c?style=for-the-badge&logo=checkmarx&logoColor=f6d391" alt="280 unit tests passing"></a>
  <a href="https://www.metal-archives.com/"><img src="https://img.shields.io/badge/source-metal%20archives-5b2c2c?style=for-the-badge&logo=internetarchive&logoColor=f6d391" alt="Metal Archives"></a>
  <a href="https://sqlite.org/"><img src="https://img.shields.io/badge/sqlite-system%20lib-5b2c2c?style=for-the-badge&logo=sqlite&logoColor=f6d391" alt="System SQLite"></a>
  <a href="#license"><img src="https://img.shields.io/badge/license-MIT-5b2c2c?style=for-the-badge&logo=opensourceinitiative&logoColor=f6d391" alt="MIT license"></a>
</p>

<p align="center"><strong>Metal Archives from your terminal: search, resolve, parse and crawl bands, albums, labels and members into clean JSON, Markdown or tables.</strong></p>

<p align="center">
  <a href="#quick-start">Quick Start</a> |
  <a href="#commands">Commands</a> |
  <a href="#server">Server</a> |
  <a href="#images">Images</a> |
  <a href="#configuration">Configuration</a> |
  <a href="#development">Development</a> |
  <a href="#structure">Structure</a> |
  <a href="#license">License</a>
</p>

</div>

**Status:** beta, tested on macOS. All 280 unit tests pass. It is not on crates.io.

---

## <img src="https://api.iconify.design/lucide/rocket.svg?color=%23f6d391" height="24" align="absmiddle" alt="rocket icon"> Quick Start

Needs Rust 1.88 or later, `curl` on `PATH`, and the system SQLite (built into macOS).

```bash
git clone https://github.com/deathrashed/metallum-rs.git
cd metallum-rs
cargo install --path app            # installs `metallum` into ~/.cargo/bin

metallum band "Metallica" --album "Ride the Lightning" -s name,genre,status -f table
metallum album "Ride the Lightning" --artist "Metallica" -f markdown
metallum band "Metallica" -s members -f table
```

<p align="center">
  <img src="assets/readme/demo.webp" width="100%" alt="Terminal recording of six metallum commands for Metallica and Ride the Lightning: band table, album as Markdown, track list, members, similar artists and links">
</p>

<p align="center"><sub>Real output from Metal Archives: band, album as Markdown, track list, members, similar artists, links. Pages were cached first, so the paced requests are not shown. Some scenes pipe the JSON into <code>jq</code>.</sub></p>

---

## <img src="https://api.iconify.design/lucide/info.svg?color=%23f6d391" height="24" align="absmiddle" alt="info icon"> Overview

`metallum` puts Metal Archives behind one command line: search, resolve one canonical entity, fetch and parse band, album, label and member pages, and turn the results into datasets, exports and a local HTTP API. Every network call goes through one paced, cached, policy-checked transport, so scripts in any language can use it without scraping the site themselves.

> [!NOTE]
> The tool never escalates a denial into CAPTCHA solving, proxy rotation or any other anti-bot circumvention. A 403 is reported as `access_denied` and the command stops.

---

## <img src="https://api.iconify.design/lucide/terminal.svg?color=%23f6d391" height="24" align="absmiddle" alt="terminal icon"> Commands

Run `metallum` with no arguments for the full usage text.

### <img src="https://api.iconify.design/lucide/globe.svg?color=%23f6d391" height="20" align="absmiddle" alt="globe icon"> Compatibility

These fetch from Metal Archives.

| Command | What it does |
| --- | --- |
| `get URL` | fetch one URL through the shared transport |
| `search band\|album\|label\|member QUERY` | normalized search results |
| `search band\|album\|song --advanced` | the full Advanced Search form (`--genre`, `--country`, `--year-from`, ...) |
| `resolve band\|album\|label\|member QUERY` | exactly one canonical entity, or `not_found` / `ambiguous` |
| `band`, `album`, `label`, `member` | resolve, fetch and parse one page |
| `everything PAGE ID` | every tab of a page: discography, reviews, similar, links, media, lyrics |
| `discography BAND` | normalized releases (`--category all\|main\|lives\|demos\|misc`) |
| `lyrics ALBUM` | track lyrics for an album |
| `media band\|album ID` | logo, photo and cover URLs; downloads only when policy allows |
| `reviews`, `similar`, `links BAND` | a band's dynamically loaded tables |
| `roster bands\|past\|releases LABEL` | a label's dynamically loaded tables |
| `genre-browse GENRE` | every band tagged with a genre (`--page`, `--limit`) |

### <img src="https://api.iconify.design/lucide/wrench.svg?color=%23f6d391" height="20" align="absmiddle" alt="wrench icon"> Toolkit

These work on saved JSON, local HTML or a SQLite store; most never touch the network.

| Command | What it does |
| --- | --- |
| `parse FILE --page-type TYPE` | parse a saved HTML page |
| `validate FILE...` | check saved fixtures and evidence |
| `collect band NAME` | collect a band and its releases (`--profile minimal\|normal\|research\|archive\|complete`, `--plan`) |
| `collect FILE...` | merge saved entity JSON |
| `crawl URL... --db PATH` | bounded crawl into SQLite |
| `export --db PATH --format json\|csv\|markdown` | export a crawl store |
| `resume --db PATH`, `audit --db PATH` | latest checkpoint, store summary |
| `dataset`, `template`, `pack` | named datasets, templates, Obsidian/Blogger/archive packs |
| `query --expr '...' FILE...` | `where` / `select` / `sort` / `limit` over entities |
| `diff`, `schema`, `watch`, `expand`, `join` | compare, catalog, track, flatten and merge saved entities |
| `render FILE` | re-render saved JSON in another format |
| `config`, `inventory`, `capabilities`, `actions`, `genres` | effective config and offline catalogs |
| `http [--port N]` | the local HTTP API ([Server](#server)) |

```bash
metallum collect band "Dethrashed" --profile normal --plan
metallum query --expr "where country == 'United States' | select name" trivium.json angelus.json
metallum crawl https://www.metal-archives.com/bands/Trivium/6795 --db crawl.sqlite --max-pages 1 --dry-run
metallum export --db crawl.sqlite --format markdown
```

### <img src="https://api.iconify.design/lucide/table.svg?color=%23f6d391" height="20" align="absmiddle" alt="table icon"> Output

Every command shares the same output options.

| Option | Effect |
| --- | --- |
| `-f, --format` | `json` (default), `json-pretty`, `jsonl`, `compact`, `text`, `table`, `markdown` |
| `-s, --select` | dotted fields, comma separated (`-s name,genre`) |
| `--value` | selected values without the JSON envelope |
| `--view canonical\|compact` | full provenance, or bare field values |
| `-o, --output PATH` | write to a file instead of stdout |

### <img src="https://api.iconify.design/lucide/crosshair.svg?color=%23f6d391" height="20" align="absmiddle" alt="crosshair icon"> Resolution

`search` returns candidates; `resolve` must return one entity or fail with `not_found` or `ambiguous`. It never guesses. Give it evidence when a name is shared:

| Evidence | Narrows |
| --- | --- |
| `--album TITLE` | bands, checked against the band's real releases |
| `--country CODE` | bands |
| `--genre TEXT` | bands |
| `--artist NAME` | albums |

```bash
# 13 bands match "Strigoi"; a known release picks the right one
metallum resolve band "Strigoi" --album "Abandon All Faith"
```

<details>
<summary><img src="https://api.iconify.design/lucide/network.svg?color=%23f6d391" height="14" align="absmiddle" alt="network icon"> <strong>Shared Transport</strong></summary>

Every network command uses one path:

```text
caller
  -> URL policy (allowed domains and patterns)
  -> cache (24 h TTL by default)
  -> robots.txt
  -> cross-process request slot (concurrency 1)
  -> cross-process pacing (3 s between requests)
  -> curl, with a warm PHPSESSID session
  -> retry classification
  -> structured JSON result
```

Pacing and the request slot are shared by every `metallum` process on the machine, through files in the shared state folder. `--refresh` skips the cache read but writes the fresh page; `--no-cache` skips both; `--cache-ttl-seconds N` changes the TTL for one run.

</details>

---

## <img src="https://api.iconify.design/lucide/server.svg?color=%23f6d391" height="24" align="absmiddle" alt="server icon"> Server

`metallum http` serves the same engine over HTTP on `127.0.0.1` (default port 8731).

| Route | Method | Returns |
| --- | --- | --- |
| `/render?input=JSON&format=F` | GET, POST | the input re-rendered |
| `/v1/band/ID`, `/v1/album/ID` | GET | a parsed page; query parameters act as CLI options (`select`, `format`, `view`, `album`, `country`, ...) |
| `/v1/discography/ID` | GET | releases (`category`) |
| `/v1/reviews/ID`, `/v1/similar/ID`, `/v1/links/ID` | GET | a band's dynamic tables |
| `/v1/lyrics/ID` | GET | album lyrics |
| `/v1/query` | POST | `{"expr": "...", "data": [...]}` run through `query` |
| `/v1/collect` | POST | `{"kind": "band", "identifier": "..."}` run through `collect` |

```bash
metallum http --port 8731 &
curl 'http://127.0.0.1:8731/v1/band/https%3A%2F%2Fwww.metal-archives.com%2Fbands%2FTrivium%2F6795?select=name,genre'
```

Errors come back as JSON with a status code: `unknown_resource` (404), `method_not_allowed` (405, with `allowed`), `missing_data` (400). Query strings are capped at 8,192 characters and request bodies at 4 MiB.

---

## <img src="https://api.iconify.design/lucide/image.svg?color=%23f6d391" height="24" align="absmiddle" alt="image icon"> Images

`metallum-images` fills a music library with band art: `Artist/logo.png` and `Artist/artist.jpg`. It calls `metallum media` for each artist folder and cleans logos with ImageMagick.

```bash
cargo install --path images
metallum-images ~/Music/Library --recursive --dry-run
```

| Option | Effect |
| --- | --- |
| `-r, --recursive` | find artist folders below each path |
| `--missing-only` / `--force` | skip existing images (default) or replace them |
| `--logos-only` / `--photos-only` | fetch only one kind |
| `--no-clean-logo` | keep the downloaded logo without PNG conversion |
| `--logo-bg black\|white`, `--fuzz N` | ImageMagick background removal (fuzz defaults to 15) |
| `--album TITLE` | resolver evidence for every target |
| `--metallum PATH` | which `metallum` to call (default: the one on `PATH`) |
| `--dry-run`, `--refresh`, `--no-cache`, `--config PATH` | passed through to `metallum` |

> [!IMPORTANT]
> `metallum-images` needs ImageMagick (`magick`) on `PATH`, and media downloads are off by default: set `download_media = true` under `[policy]` in your config.

---

## <img src="https://api.iconify.design/lucide/sliders-horizontal.svg?color=%23f6d391" height="24" align="absmiddle" alt="sliders icon"> Configuration

With no `--config`, built-in defaults apply. `metallum config` prints the effective settings. A config file is INI-style; relative paths in it resolve from the file's folder.

| Section | Key | Default |
| --- | --- | --- |
| `[fetch]` | `request_pacing_seconds` | `3` |
| | `concurrency` | `1` |
| | `timeout_seconds`, `retries` | `15`, `1` |
| | `cache_ttl_seconds` | `86400` |
| | `cookie_jar`, `cache_dir`, `shared_state_dir` | platform folders (below) |
| `[limits]` | `max_requests`, `max_pages`, `max_depth` | `25`, `25`, `1` |
| | `request_budget_seconds`, `wall_clock_budget_seconds` | `180`, `300` |
| `[policy]` | `require_robots` | `true` |
| | `download_media`, `follow_external_links`, `follow_dynamic_endpoints` | `false` |

| Platform | State and cookies | Cache |
| --- | --- | --- |
| macOS | `~/Library/Application Support/metallum` | `~/Library/Caches/metallum` |
| Linux | `$XDG_DATA_HOME/metallum` (`~/.local/share`) | `$XDG_CACHE_HOME/metallum` (`~/.cache`) |

<details>
<summary><img src="https://api.iconify.design/lucide/file-cog.svg?color=%23f6d391" height="14" align="absmiddle" alt="config file icon"> <strong>Full Example</strong></summary>

```ini
[fetch]
allowed_domains = www.metal-archives.com, metal-archives.com
transport = curl
cookie_jar =
request_pacing_seconds = 3
concurrency = 1
timeout_seconds = 15
retries = 1
cache_ttl_seconds = 86400

[limits]
max_depth = 1
max_pages = 25
max_links_per_page = 100
max_pagination_pages = 3
max_requests = 25
request_budget_seconds = 180
wall_clock_budget_seconds = 300

[policy]
follow_external_links = false
follow_dynamic_endpoints = false
record_skipped_links = true
download_media = false
require_robots = true
```

`allowed_url_patterns` and `blocked_url_patterns` also live under `[fetch]`; `metallum config` shows the defaults.

</details>

### <img src="https://api.iconify.design/lucide/shield-check.svg?color=%23f6d391" height="20" align="absmiddle" alt="shield icon"> Exit Codes

Failures carry `ok: false`, `error`, `error_kind` and `retryable`. The exit code follows `error_kind`:

| Code | `error_kind` |
| --- | --- |
| `0` | success |
| `1` | any other failure |
| `2` | `input`, `cli` |
| `3` | `resolution` (not found or ambiguous) |
| `4` | `access_denied` (403) |
| `5` | `rate_limited` (429) |
| `6` | `http`, `transport`, `request` |
| `7` | `parse` |
| `8` | `media`, `policy` |

---

## <img src="https://api.iconify.design/lucide/life-buoy.svg?color=%23f6d391" height="24" align="absmiddle" alt="life buoy icon"> Troubleshooting

<details>
<summary><img src="https://api.iconify.design/lucide/circle-alert.svg?color=%23f6d391" height="14" align="absmiddle" alt="alert icon"> <strong>Exit Code 6</strong></summary>

A transport failure: no network, a proxy in the environment, or Metal Archives being down. The JSON `error` holds curl's own message. Check `HTTP_PROXY` / `HTTPS_PROXY`.

</details>

<details>
<summary><img src="https://api.iconify.design/lucide/circle-alert.svg?color=%23f6d391" height="14" align="absmiddle" alt="alert icon"> <strong>Ambiguous Band</strong></summary>

`resolve` and `band NAME` refuse to pick between bands that share a name (exit code 3). Add `--album`, `--country` or `--genre`, or pass the band's URL instead of its name.

</details>

<details>
<summary><img src="https://api.iconify.design/lucide/circle-alert.svg?color=%23f6d391" height="14" align="absmiddle" alt="alert icon"> <strong>Slow Requests</strong></summary>

Requests are paced 3 seconds apart across every `metallum` process, and only one runs at a time. That is deliberate. Cached pages return at once for 24 hours.

</details>

<details>
<summary><img src="https://api.iconify.design/lucide/circle-alert.svg?color=%23f6d391" height="14" align="absmiddle" alt="alert icon"> <strong>No Images Written</strong></summary>

`download_media` is `false` by default, so `media` and `metallum-images` only report URLs. Enable it under `[policy]` and pass the config with `--config`.

</details>

---

## <img src="https://api.iconify.design/lucide/folder-tree.svg?color=%23f6d391" height="24" align="absmiddle" alt="folder tree icon"> Structure

```text
metallum-rs/
├── app/                       # crate `metallum`: the CLI and HTTP server
│   └── src/port/              # the engine: fetch, parsers, crawl, storage, http_v1, ...
├── images/                    # crate `metallum-images`
├── assets/readme/             # README banner, demo tape and recording, build-media.sh
└── THIRD_PARTY_LICENSES       # notices for the derived parser and hash code
```

---

## <img src="https://api.iconify.design/lucide/hammer.svg?color=%23f6d391" height="24" align="absmiddle" alt="hammer icon"> Development

```bash
cd app
cargo fmt --check
cargo clippy --release --all-targets -- -D warnings
cargo test --release              # 274 unit tests
cargo build --release
```

The tests run offline: they use invented pages and never contact Metal Archives. The `images` crate has 6 more; run the same commands there.

<a name="license"></a>

## <a href="https://opensource.org/license/MIT"><img src="https://raw.githubusercontent.com/deathrashed/gupload/refs/heads/main/uploads/files/licenses/mit/mit-license-logo1.svg" height="20" alt="MIT license website"></a> License

<div align="center">

[**𝗠𝗜𝗧 𝗟𝗜𝗖𝗘𝗡𝗦𝗘**](https://raw.githubusercontent.com/deathrashed/gupload/refs/heads/main/uploads/files/licenses/mit/LICENSE)

<a href="https://raw.githubusercontent.com/deathrashed/gupload/refs/heads/main/uploads/files/licenses/mit/LICENSE"><img src="https://raw.githubusercontent.com/deathrashed/gupload/refs/heads/main/uploads/files/licenses/mit/mit-license-badge.svg" alt="MIT Badge" width="180"></a>

Some parser and hashing code is derived from other MIT-licensed work; see [THIRD_PARTY_LICENSES](THIRD_PARTY_LICENSES).

**𝗖𝗢𝗣𝗬𝗥𝗜𝗚𝗛𝗧 © 𝟮𝟬𝟮𝟲 𝗗𝗘𝗔𝗧𝗛𝗥𝗔𝗦𝗛𝗘𝗗**

</div>
