# Building from source

## Linux (GTK3 / WebKitGTK 4.1)

```bash
sudo apt install build-essential librust-gtk-3-dev libwebkit2gtk-4.1-dev
cargo build --release
./target/release/rustchrome
```

## Windows (Win32 / WebView2)

```powershell
rustup target add x86_64-pc-windows-msvc     # or aarch64-pc-windows-msvc on ARM64
cargo build --release -p rustchrome-win
.\target\release\rustchrome.exe
```

The portable build uses a static C runtime (`.cargo/config.toml` sets
`+crt-static`), which is why the ZIP runs on a machine without the VC++
redistributable.

## macOS (experimental WKWebView shell)

Install Rust and Xcode or its command-line tools, then run:

```bash
cargo build --release -p rustchrome-macos
./target/release/rustchrome-macos
rustc --edition 2021 scripts/package-macos.rs -o target/package-macos
./target/package-macos target/macos-distribution
```

Run the commands from the repository root; the output directory must not already
exist. The Rust packager builds a host-architecture `RustChrome.app` and a ZIP
containing it. Open the app from Finder after extraction. The bundle is not
Developer ID signed or notarized, so macOS Gatekeeper may block it; distributing
it to other users requires appropriate signing and notarization.
The initial shell offers native tabs, bookmarks, history, address/search,
back, forward and reload. Its unified AppKit toolbar includes navigation,
address/search, browsing mode and tab controls. Tabs share the toolbar with
the address field at widths of at least 850 points; narrower windows put tabs
on their own row and may move some buttons into the toolbar overflow menu.
Each tab has its own close button, and the tab strip scrolls horizontally.
Closing the final tab closes the window.
The bottom panel samples the main browser process every two seconds: CPU is
percent of one core and memory is resident MiB. It excludes WebKit web, network,
and GPU processes, so these numbers are not totals for the browser. Per-browser
GPU usage is not reliably attributable here and is shown as unavailable.
The compact status line's tooltip and accessibility help explain its scope.
The app and WKWebView follow macOS appearance, including live changes; websites
must support `prefers-color-scheme` themselves. WebKit's default user agent is
not the same as Safari's, so sites may serve different content. No site CSS or
user-agent spoofing is applied. For example, Google may serve a simplified light
page even when macOS is in dark mode; its appearance also depends on the page
and its own settings.
Cmd+T/W opens/closes tabs,
Cmd+Shift+P/N switches tabs, Cmd+L focuses the address field, Cmd+Shift+B/F navigates
back/forward, Cmd+R reloads, Cmd+Shift+I opens a private tab and Cmd+D saves a
bookmark. New tabs inherit the selected tab's mode; **New Normal Tab** opens a
normal tab explicitly. Open saved entries via the Bookmarks and History menus in
normal tabs; they are unavailable in private tabs.

Downloads require macOS 11.3 or later. Each download prompts for a destination;
existing files are not overwritten and completed files are not opened
automatically. Private-tab downloads also remain on disk at the chosen location.
The Downloads menu shows active and completed transfers for the current session,
updates progress while open, and cancels an active transfer when it is selected.
Private download names are hidden. The list is not saved across launches.
Pause and resume are not supported: WebKit may not provide resume data when
a download is cancelled, so resumability cannot be guaranteed.

Unlike the Linux and Windows shells, macOS records visited titles and full URLs,
including query strings, in `~/.local/share/rustchrome/macos-history.jsonl`
(or `$XDG_DATA_HOME/rustchrome/macos-history.jsonl`). History persists across
runs and is not automatically cleared. **History → Clear History...** deletes it
after confirmation without clearing cookies or bookmarks; subsequent normal
visits are recorded. Normal tabs share persistent WebKit data, while each private
tab has a separate nonpersistent WebKit store and does not record history.
Bookmarks share `bookmarks.json` in the same directory. The macOS shell lacks
the shared privacy scripts and ad/tracker blocking. It is not
feature- or privacy-equivalent to the Linux and Windows shells.

For the code map, test setup, known gaps and contributor handoff, see
[`docs/MACOS.md`](../MACOS.md).

## Layout

| Path | What it is |
| --- | --- |
| `src/main.rs` | the Linux shell: GTK3 window, tabs, menus, dialogs |
| `crates/rc-core` | platform-neutral logic and tests; **no GUI dependencies** |
| `crates/rc-windows` | the Windows shell: Win32, WebView2, downloads, HTML chrome |
| `crates/rc-macos` | experimental Rust macOS shell: AppKit and WKWebView |
| `scripts/` | privacy probe checker, measurement harnesses |
| `docs/` | privacy, Windows, QA and release documents |

## Gates

```bash
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo build --release
cargo audit
```

CI runs these on ubuntu-22.04, windows-2022 and windows-11-arm. See [Contributing](Contributing).
