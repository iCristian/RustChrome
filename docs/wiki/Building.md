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

Install Rust and Xcode or its command-line tools. From the repository root:

```bash
# build and run
cargo build --release -p rustchrome-macos
./target/release/rustchrome-macos

# make RustChrome.app, a ZIP and a DMG
mkdir -p target
rustc --edition 2021 scripts/package-macos.rs -o target/package-macos
./target/package-macos target/macos-distribution
```

The output folder must not exist yet. The app is not notarized, so Gatekeeper blocks it
on other Macs. It also lacks the privacy protections of the Linux and Windows shells, and
it saves browsing history.

Shortcuts, packaging options, signing, tests and known gaps:
[`docs/MACOS.md`](https://github.com/RustChrome/RustChrome/blob/development/docs/MACOS.md).

## Layout

| Path | What it is |
| --- | --- |
| `src/main.rs` | the Linux shell: GTK3 window, tabs, menus, dialogs |
| `crates/rc-core` | platform-neutral logic and tests; **no GUI dependencies** |
| `crates/rc-windows` | the Windows shell: Win32, WebView2, downloads, HTML chrome |
| `crates/rc-macos` | experimental Rust macOS shell: AppKit and WKWebView |
| `scripts/` | privacy probe checker, measurement harnesses, macOS packager and UI test |
| `docs/` | privacy, Windows, macOS, QA and release documents |

## Gates

```bash
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo build --release
cargo audit
```

CI runs these on ubuntu-22.04, windows-2022 and windows-11-arm. A separate `macos` job
checks the macOS shell; it is new and has not run yet. See [Contributing](Contributing).
