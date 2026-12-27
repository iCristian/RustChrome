# Project Status

Last verified: 2026-12-25 locally for 0.3.0 (Rust 1.101.0 + WebKitGTK 4.1.2/2.54.6
from local deps): `cargo test` 55 rc-core + 10 shell tests pass (`CI=1`, matching
the headless QA gate), `cargo fmt --check` and `cargo clippy -- -D warnings` clean,
and `rustchrome-win` checks/clippy clean for `x86_64-pc-windows-gnu` (not linked or
run on Windows here). CI/QA on GitHub must still confirm the full matrix before a
release tag.
Previous verified snapshot: 2026-12-25 for 0.2.5 (`57346f0`, green CI/QA runs
51661052934 / 51661053095); 2026-12-19 (`3e41afa`, runs 50514307828 / 50514307866).

macOS, 2026-12-27, one Apple silicon Mac (macOS 27.4, Rust 1.101.0 nightly): `cargo test`
passes for `rc-core` (57 tests) and `rustchrome-macos` (68 tests), clippy is clean with and
without `ui-test`, the packager's own 7 tests pass, and every part of the native self-test
passes, including 18/18 on the privacy probe (2 of them not measurable there). A 0.3.0 copy updated
itself from the real 0.3.1 release and restarted. Not checked:
a universal build, Developer ID signing, notarization, older macOS versions, the Touch ID prompt, full screen, printing and VoiceOver.

This file records the *verified* state of the repo on each steward session. It is
updated when reality changes, not when opinions do.

## Version and layout

* Current: **0.3.0** (roadmap release, in progress locally). Version bumped in
  the workspace, both crates, `Cargo.lock`, CI, scripts and docs. Adds
  uBlock-style ad blocking, per-site shield and zoom memory, incognito
  windows/tabs and keyboard-driven tab search.
* Workspace: root package is the Linux shell; members `crates/rc-core`,
  `crates/rc-windows`, `crates/rc-macos`.
* `src/main.rs` — Linux shell (GTK3 + WebKitGTK).
* `crates/rc-windows/` — Windows shell (Win32 + WebView2).
* `crates/rc-macos/` — experimental macOS shell (AppKit + WKWebView). It has its own
  version, 0.3.1, and is not in the 0.3.0 release. See `docs/MACOS.md`.
* `crates/rc-core/` — shared core, no GUI deps, 57 tests (11 more shell tests in
  `src/main.rs`).

## Privacy posture (as documented and observed)

Linux and Windows only. The macOS shell blocks trackers and third-party cookies with WebKit
rules, runs the fingerprint script in private tabs, stores passwords in the Keychain, and
saves history in normal tabs. It sends no telemetry and has no accounts or sync.

One generic machine fingerprint; per-session canvas noise; UA matches the real
engine; WebGL/WebRTC neutralised in Strict mode; all permission requests denied
by default; ephemeral / InPrivate contexts; no telemetry, accounts, or sync.
The project correctly documents this is not anonymity and does not hide IPs.

## What is verified working

* Both shells build and release (Linux x86_64/ARM64 tarballs, Windows x64 and ARM64 ZIPs with
  static CRT); Windows ARM64 build, smoke/probe/compat and packaging are green
  in CI/QA (1.2 s startup, ~402 MB summed tree, 4/4 compat, 18/18 privacy).
* Privacy dashboard rendered only in `rc-core`.
* `rc-core` typed, single-writer `prefs.json` store.
* **55 `rc-core` tests pass**, plus 11 GTK shell tests including the interactive
  harness under xvfb.
* CI runs fmt / clippy / test / audit / build on real Linux, Windows x64 and
  Windows ARM64 runners; CI 51661052934 and QA 51661053095 passed on
  `main`. The interactive harness (`clicking_buttons...`) and
  the per-theme GTK stylesheet parse test ran and passed under xvfb on the QA
  runner.

## 0.2.3 — themes (DONE and verified on real runners)

* Shared theme registry in `rc-core/src/themes.rs`: Light, Dark (both
  byte-identical to 0.2.2), Graphite, Sepia, Midnight, Nord. One semantic
  `Palette` (window/chrome/surfaces/text/accent/hairlines/new-tab page).
* Linux shell: theme-agnostic GTK stylesheet over `@define-color rc_*`; the ⋯
  menu has a *Themes* submenu, the toolbar button cycles; new-tab page and tab
  backgrounds use the palette. `save_dark`/`.dark`-class plumbing removed.
* Windows shell: `chrome.rs` injects every theme into `chrome.html` at startup
  as `html[data-theme]` blocks; the page sets `data-theme` from the persisted
  id; the hardcoded `html.dark` block and `.dark` toast rule removed; new-tab
  and error pages take the palette. Theme menu item cycles with a label.
* **Verified on both real runners** (fmt, clippy `-D warnings`, tests, build).

## 0.2.3 — Linux permission-rule enforcement (done and verified)

`connect_permission_request` consults `rc_core::features::site_decision`, mapping
WebKitGTK request types to the same kind names Windows uses. Deny-by-default
preserved. Passed QA Linux with clippy `-D warnings`.

## 0.2.3 — interactive test harness (done and verified)

`shell_tests::clicking_buttons_changes_state_when_a_display_exists` builds the
real App under xvfb, clicks the theme/+/⋯ buttons and asserts state changes.
Passed on the QA Linux runner.

## Known gaps (open as of this session)

High priority:

1. **Linux has no settings UI for session mode or site rules.**
2. **Linux downloads have no manager UI** — still unaddressed.
3. **Interactive test harness coverage is thin** — three buttons only.
4. **Linux external-protocol policy** — no defined behaviour for non-web schemes.
5. **Windows cold startup ~7.8 s / memory 300–470 MB** — still open measurement.

Medium / hygiene:

6. Committed release artifacts under `rel2/…rel9/` bloat history.
7. `wire_events` in `rc-windows/src/app.rs` remains ~150 lines.
8. **#19 (WebView2 ≠ Edge):** documented and improved error/setup UX; replacing
   the shared WebView2 engine with a standalone pure-Rust engine remains out of scope.
9. **#20 (Windows ARM64):** native CI build, portable zip and published `v0.3.0`
   asset (`rustchrome-0.3.0-aarch64-windows.zip`).

macOS:

10. Blocking covers host rules only (TECHNICAL_DEBT #12). The password code has had no
    outside review (#17).
11. No signed or notarized build, and no CI result yet.
12. The `block` and `objc` crates are unmaintained (TECHNICAL_DEBT #13).

## Non-goals (deliberate)

Accounts/sync/telemetry; an extension ecosystem; a password store of our own
(macOS uses the system Keychain);
merging the two shells into one abstraction; bundling a second browser engine.
