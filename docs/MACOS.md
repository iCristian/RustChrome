# macOS shell: contributor handoff

This is an experimental, independent Rust browser shell, not a Chrome or
Safari implementation. The application is written in Rust and uses the system
AppKit and WebKit frameworks through Rust Objective-C bindings. It does not
have feature, compatibility, security or privacy parity with other browsers or
with RustChrome's Linux and Windows shells.

## Code map and ownership

* `crates/rc-macos/src/main.rs` selects the macOS entry point; `macos.rs`
  constructs the AppKit application, window, toolbar, menus and delegates.
  Its native callbacks and WebKit objects run on the application UI thread;
  observe Objective-C retain/release and callback lifetimes when changing them.
* `tabs.rs` models tab state; `macos.rs` owns one WKWebView per tab and the
  scrolling tab strip. Each tab has independent select and close controls. At
  850 points and above the tabs and address share a toolbar row; below that
  width tabs use a separate row. Closing the final tab closes the window.
* `navigation.rs` uses the shared `rc-core` omnibox and restricts content
  navigation to HTTP(S) and `about:blank`. `bookmarks.rs` uses the shared
  bookmark store; `history.rs` stores normal visits in a separate JSON-lines
  file. `downloads.rs` defines download policy, state and labels; WKDownload
  delegate callbacks and destination selection live in `macos.rs`.
* `resources.rs` samples the main process. The bottom line is not a process
  tree total: WebKit processes are excluded and GPU usage is unavailable.
* `scripts/package-macos.rs` creates the bundle and ZIP using the original
  `assets/macos-icon.svg`. Dependencies and target-specific bindings are in
  `crates/rc-macos/Cargo.toml`; workspace resolution is in `Cargo.lock`.
  The macOS target uses `cocoa`, `objc`, `block` and `libc` for native APIs,
  alongside `rc-core`, `serde`, `url` and `fs2`.

The shared bookmark API in `rc-core/src/store.rs` has explicit-path variants
that report I/O and malformed-data errors. The older `load_bookmarks` wrapper
retains its default-on-error behavior for existing callers. History is locked
while read or modified, and malformed or incomplete records are reported
instead of silently overwritten.

## Build, launch and inspect

Use macOS 11.3 or later, Rust and Xcode or its command-line tools. Run from
the repository root. The packager must run on macOS, builds for the host Rust
target, and requires a **new**, nonexistent output directory:

```sh
cargo build --release -p rustchrome-macos
./target/release/rustchrome-macos
rustc --edition 2021 scripts/package-macos.rs -o target/package-macos
./target/package-macos target/macos-distribution
file target/macos-distribution/RustChrome.app/Contents/MacOS/rustchrome-macos
plutil -lint target/macos-distribution/RustChrome.app/Contents/Info.plist
open target/macos-distribution/RustChrome.app
```

The output includes `RustChrome.app` and `RustChrome-macOS.zip`; it is not a
universal build. The bundle is neither Developer ID signed nor notarized and
Gatekeeper may block it on another machine. Signing, notarization and release
distribution are separate work. The packager expects the ordinary
`target/release` output path, so custom Cargo target directories are not supported.
Keep generated bundles, ZIPs, test profiles and machine-specific paths out of git.

## Validation and known gaps

```sh
cargo fmt --all -- --check
cargo clippy -p rustchrome-macos --all-targets --features ui-test -- -D warnings
cargo test -p rustchrome-macos --features ui-test
cargo test -p rc-core
```

The `ui-test` feature includes an opt-in AppKit self-test in `macos.rs`, not a
headless test. Its base flow requires an active macOS desktop, an isolated
`XDG_DATA_HOME`, a local HTTP server and `RUSTCHROME_START_URL` pointing to a
page on that server. Run with `RUSTCHROME_UI_SELFTEST=1`; use
`RUSTCHROME_VERIFY_EXISTING=1` on a subsequent invocation using the same data
directory to check bookmarks and history survived restart. It exercises layout,
tab controls, shortcuts, navigation, persistence and private-tab behavior.
Read the self-test before using its additional cookie, appearance, download,
progress and snapshot environment switches: those scenarios need specific HTTP
endpoints or temporary destinations and are not enabled by the base command.
An isolated `XDG_DATA_HOME` does **not** isolate WebKit's default persistent
store; use a separate macOS test account when existing website data matters.

For the base flow, start `python3 -m http.server 18769 --bind 127.0.0.1`
from the repository root in a separate terminal, then run:

```sh
cargo build -p rustchrome-macos --features ui-test
export XDG_DATA_HOME="$(mktemp -d "${TMPDIR:-/tmp}/rustchrome-ui.XXXXXX")"
export RUSTCHROME_START_URL=http://127.0.0.1:18769/
export RUSTCHROME_UI_SELFTEST=1
./target/debug/rustchrome-macos
RUSTCHROME_VERIFY_EXISTING=1 ./target/debug/rustchrome-macos
```

The test modifies the temporary profile and accesses WebKit's persistent
website store; stop the local server after testing. Do not retain these test
environment variables for normal browsing.

The macOS unit tests and native self-test were exercised locally during
development, including tab closing and narrow layout, privacy/cookies,
appearance changes and downloads. They are not a substitute for VoiceOver,
long-running, cross-version, security or real-site compatibility testing.
The existing Linux/Windows CI and privacy probes do not cover macOS. A local
`cargo test -p rc-core` run failed in the pre-existing
`privacy::tests::seeds_are_odd_and_vary` assertion; treat the shared suite as
failing until independently fixed, not as evidence of a complete pass.

For manual checks, launch the packaged app through Finder or Launch Services,
exercise tabs and downloads, resize the window around 850 points and at narrow
widths, and inspect controls with accessibility tools. Test light and dark
appearance with a page that implements `prefers-color-scheme`, including a
live system appearance change; pages without support need not change. Check
normal/private storage and history with disposable test data. Never use a
real profile or sensitive URLs as test fixtures.

## Data, compatibility and next work

Normal tabs use WebKit's persistent default website data store and record
titles and full URLs, including query strings, in `macos-history.jsonl`.
Each private tab gets its own nonpersistent WebKit store and writes no history.
Private mode is not anonymity; downloaded files remain on disk. History is
retained until explicitly cleared from the History menu; clearing it does not
clear cookies or bookmarks. Bookmarks and history live under the shared
RustChrome data directory (`$XDG_DATA_HOME/rustchrome`, or
`~/.local/share/rustchrome`). The session-only Downloads menu hides private
filenames. Downloads prompt for a destination and are not automatically opened;
pause/resume is unsupported. macOS does not yet implement the shared privacy
scripts or ad/tracker blocking.

WKWebView inherits macOS appearance; the shell does not inject forced dark CSS
or override its user agent. In a local comparison, Google's default WKWebView
response was simplified and light. A temporary Safari-compatible user agent
produced a more modern layout but remained light in dark mode. It was not
shipped: it did not solve the reported dark-mode issue and could misrepresent
capabilities or affect privacy and compatibility. Site responses and settings
may change; do not treat this observation as a permanent site guarantee.

Future work includes native macOS CI, broader OS/architecture and accessibility
coverage, independent security and privacy review, reproducible real-site
compatibility testing, WebKit-process resource attribution where reliable,
additional browser functionality, and a signed/notarized release process.
