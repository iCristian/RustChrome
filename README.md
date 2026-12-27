<p align="center">
  <img src="assets/logo-512.png" width="104" alt="RustChrome logo">
</p>

<h1 align="center">RustChrome</h1>

<p align="center">
  <b>A fast, private, Chrome‑familiar browser — written in Rust, shipped as one small binary.</b><br>
  No telemetry. No accounts. No sync servers. Open source, MIT.
</p>

<p align="center">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-blue.svg" alt="MIT"></a>
  <img src="https://img.shields.io/badge/platform-linux%20x86__64%20%7C%20windows%20x64-lightgrey" alt="Platforms">
  <img src="https://img.shields.io/badge/built%20with-Rust-orange" alt="Rust">
  <img src="https://img.shields.io/badge/binary-small-success" alt="Small binary">
</p>

<p align="center">
  <img src="docs/screenshot.png" alt="RustChrome" width="920">
</p>

---

### The idea

Chrome's interface, without Chrome's appetite for your data.

RustChrome gives you the browser you already know how to use — tabs, omnibox, bookmarks,
a familiar toolbar — and pairs it with a privacy posture you usually have to install
a dozen extensions to approach. It's a single small binary on top of your system's
web engine (WebKitGTK on Linux, WebView2/Chromium on Windows), starts quickly,
and stays light when idle.

It is not another Blink fork. It's a lean, honest shell that treats your machine as
yours: pages render with the platform engine, everything else is written here in Rust.

---

### What you get

The features and privacy protections in this section and the next describe the
Linux and Windows shells. The experimental macOS shell has a smaller feature set
and its own set of protections; see [macOS](#macos-experimental).

| | |
|---|---|
| **Chrome‑grade muscle memory** | Tab strip with rounded active tabs, "+" where you expect it, pill omnibox, star, profile bubble, ⋮ menu. |
| **Real tabs** | Per‑tab zoom, per‑tab titles, `target="_blank"` opens a tab, reopen closed tabs. |
| **Bookmarks that stay put** | Star or Ctrl+D, a bar under the address bar, and a clean `about:rustchrome-bookmarks` page. |
| **Instant zoom** | Ctrl +/−/0 scales the page *and* the interface, remembers it per tab, and restores it next launch. |
| **Find in page** | Ctrl+F, live highlighting, Esc to dismiss. |
| **Themes** | Light, Dark, Graphite, Sepia, Midnight and Nord — a shared palette on both engines, remembered between sessions. |
| **Search choices** | Built-in engines (DuckDuckGo, Google, Bing, Brave, Startpage, GronnFalk) plus custom engines. |
| **Downloads** | Straight to `~/Downloads`, no dialog maze. |
| **Userscripts** | Drop a `.js` in `~/.local/share/rustchrome/extensions` or install from a URL. |

---

### Privacy, by default

Most browsers sell you privacy as a settings page. Here it's the state the browser
boots into.

**One generic machine, every session.** A fixed 1280×800 screen, 1× pixel ratio,
2 cores, 4 GB RAM, English-only, UTC clock, zero plugins, canvas reads salted with
per‑session noise (stable while the session lasts, different every launch, so the salt
cannot be used to recognise you next time), WebGL and WebRTC neutralised in **Strict
mode**, media devices closed, every permission prompt denied. The user agent matches the
rendering engine — WebKitGTK identifies as WebKit, WebView2 as Chromium — because a
browser that lies about its engine is a fingerprint of its own. Sites see "a browser",
not "you".

This makes you one of many. It is **not** anonymity: it does not hide your IP address,
and it is not Tor.

**Private Session by default.** Closing the browser clears the entire web data store
first — cookies, localStorage, IndexedDB, service workers, caches, HSTS — and only then
exits. Switch to a Standard Session in Settings if you want to stay signed in. Need a
clean slate mid‑session? **⋮ → New identity** wipes everything, rotates the canvas salt
and hands you a single fresh tab.

**Linux and Windows: no history file.** The experimental macOS shell does record
history locally; see [macOS](#macos-experimental).

**Zero telemetry.** No analytics, no crash pings, no "anonymous usage statistics". On Linux
and Windows there are no update checks either: the only connections made are the pages you ask
for. The macOS app asks GitHub once a day for a new version, and you can turn that off.

---

![RustChrome on Windows 11](docs/screenshot-windows.png)

### Install

New users can start at the [landing page](https://rustchrome.github.io/RustChrome/)
or the [setup guide](docs/SETUP.md). The browser also opens a first-run
setup tab automatically; reopen it from ⋮ → First-run setup. Troubleshooting and known issues live in the
**[wiki](https://github.com/RustChrome/RustChrome/wiki)**.

**Windows 10/11 — portable (x64 and ARM64).** Download
`rustchrome-0.3.0-x86_64-windows.zip` or `rustchrome-0.3.0-aarch64-windows.zip`
from the [releases page](https://github.com/RustChrome/RustChrome/releases), or run
[`scripts/setup-windows.ps1`](scripts/setup-windows.ps1) (add `-InstallWebView2`
to install the runtime if needed; it verifies the SHA-256 and creates a Start Menu
shortcut, picking the zip for your CPU architecture). Unzip anywhere and run
`rustchrome.exe` — nothing is written to the registry. The **WebView2 Runtime** is
required: it ships with Windows 11 and current Windows 10, and is a shared Windows
component, *not* the Microsoft Edge browser (Edge does not need to be installed).
The build links a static C runtime, so no Visual C++ redistributable is needed.
Build steps and limitations: [`docs/WINDOWS.md`](docs/WINDOWS.md).

**Linux (x86_64 or ARM64).** Grab `rustchrome-0.3.0-x86_64-linux.tar.gz` or
`rustchrome-0.3.0-aarch64-linux.tar.gz` and its `.sha256` from the
[releases page](https://github.com/RustChrome/RustChrome/releases), or run
[`scripts/setup-linux.sh`](scripts/setup-linux.sh). Manual install:

```bash
sha256sum -c rustchrome-0.3.0-x86_64-linux.tar.gz.sha256
tar xzf rustchrome-0.3.0-x86_64-linux.tar.gz
cd rustchrome-0.3.0-x86_64-linux
./rustchrome
```

Requires GTK3 and WebKitGTK 4.1 (`gtk3`, `webkit2gtk-4.1`).

#### macOS (experimental)

A native Mac app built on the system's WebKit, for macOS 11.3 or later. It has tabs,
private tabs, bookmarks, history, downloads, find in page, zoom and printing, and a settings
panel beside the page.

![RustChrome on macOS](docs/screenshot-macos.png)

* **Trackers and third-party cookies are blocked** by WebKit itself, with a switch per site.
* **Passwords go to the macOS Keychain.** Filling one needs a click and Touch ID or your
  Mac's password, and works only on the exact site it was saved for.
* **Profiles** for work, home or guests, each with its own cookies, history and passwords. No
  account is needed.
* **Disk space:** settings show each profile's cache and clear it with one click.
* **Resource usage** of the browser and its page processes, below the page if you want it.
* **In English and Spanish**, following your Mac or a choice in Settings.
* **Updates** that it looks for once a day and installs only if you agree and the signature is
  right.
* **Translucent bars** that show the page scrolling behind them, on macOS 26 and later.

> **It is not the same as the privacy model above.** Normal tabs keep cookies and **save your
> history to disk** until you clear it. The fingerprint protection runs only in private tabs
> unless you turn it on everywhere. The code has had no outside security review.

For Apple silicon, download the DMG from the
[macOS releases](https://github.com/iCristian/RustChrome/releases). It is not signed with a
Developer ID, so **Gatekeeper blocks it at first**: after trying to open it, allow it under
**System Settings > Privacy & Security**. To avoid that, or on an Intel Mac, build it
yourself with Rust and the Xcode command-line tools:

```bash
mkdir -p target
rustc --edition 2021 scripts/package-macos.rs -o target/package-macos
./target/package-macos target/macos-distribution
open target/macos-distribution/RustChrome.app
```

If you used an earlier build, note that the shortcuts Cmd+Shift+P, N, I, O, B and F
have changed. Cmd+Shift+N now opens a private tab.

All shortcuts, what is stored, packaging options and known gaps:
[`docs/MACOS.md`](docs/MACOS.md).

#### More about RustChrome

What the protections actually do, and claim-by-claim verification status:
[`docs/PRIVACY.md`](docs/PRIVACY.md). Known bugs and what is untested:
[`docs/QA.md`](docs/QA.md). How the code is organised:
[`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md). Attack surface and its weaknesses:
[`docs/SECURITY-REVIEW.md`](docs/SECURITY-REVIEW.md). Measured performance, and how
to read it: [`docs/PERFORMANCE.md`](docs/PERFORMANCE.md).

<details>
<summary><b>Build from source</b></summary>

```bash
# Arch:    sudo pacman -S rust gtk3 webkit2gtk-4.1
# Ubuntu:  sudo apt install build-essential librust-gtk-3-dev libwebkit2gtk-4.1-dev
cargo build --release
./target/release/rustchrome
```
</details>

<details>
<summary><b>Environment switches</b></summary>

| Variable | Effect |
| --- | --- |
| `RUSTCHROME_START_URL` | comma‑separated URLs to open (default `https://www.google.com/`) |
| `RUSTCHROME_HWACCEL` | `never` / `always` / `ondemand` — memory vs GPU compositing |
| `RUSTCHROME_LEAN` | WebKit `DocumentViewer` cache model |
| `RUSTCHROME_UI_ZOOM` | fixed interface zoom at start |

macOS reads only `RUSTCHROME_START_URL`, and accepts a single address.
</details>

---

### Documentation

| Document | What it answers |
| --- | --- |
| [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) | how the shells and the shared core fit together, and why |
| [`docs/PRIVACY.md`](docs/PRIVACY.md) | every privacy claim with its verification status: verified, partial, or not implemented |
| [`docs/QA.md`](docs/QA.md) | what is tested, what is not, and the known bugs |
| [`docs/SECURITY-REVIEW.md`](docs/SECURITY-REVIEW.md) | threat model, what the browser controls, what is still weak |
| [`docs/PERFORMANCE.md`](docs/PERFORMANCE.md) | measured memory, CPU and startup — and how to read them |
| [`docs/RELEASE.md`](docs/RELEASE.md) | how a release is built, verified and published |
| [`docs/WINDOWS.md`](docs/WINDOWS.md) | Windows requirements and limitations |
| [`docs/MACOS.md`](docs/MACOS.md) | macOS features, shortcuts, stored data, packaging and known gaps |

Supported today: **Linux x86_64** (GTK3 + WebKitGTK 4.1), **Windows 10/11 x86_64**
and **Windows 11 ARM64** (Win32 + WebView2). The **macOS** shell (AppKit + WKWebView,
macOS 11.3 or later) is experimental and has the [limits above](#macos-experimental); Android is not supported.

### Under the hood

- **Rust**, GTK3, WebKitGTK, Win32/WebView2 and experimental macOS/WKWebView
  shells share `rc-core`.
- **Fast where it counts:** ~1.9 s cold start on CI, ~0.4% idle CPU, ~474 MB summed
  process-tree memory with a page open (see [`docs/QA.md`](docs/QA.md) for how these
  numbers were measured and their caveats). The idle number came from killing
  WebKitGTK's overlay-scrollbar repaint loop, which quietly burns ~19% CPU in most
  WebKit shells.
- **Small surface:** no background services, no privileged daemons, no injected network
  proxy — the whole browser is one process you can `kill`.

---

### Shipped in 0.3.0

uBlock‑style ad blocking · per‑site zoom memory · incognito windows · keyboard‑driven
tab search · optional tracker blocking with a per‑site shield.
See [ROADMAP.md](ROADMAP.md) for what remains.

---

### Contributing

Issues and PRs welcome — especially from people who know WebKitGTK corners better than
we do. Keep it small, keep it honest, keep it dependency‑light.

**License:** MIT. Do what you like; attribution appreciated.
