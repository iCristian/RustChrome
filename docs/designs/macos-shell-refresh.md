# macOS shell refresh: Chrome behaviour, Safari layout

Status: implemented, 2026-12-27. The window layout, resource line and search engine menu were
replaced by [macos-chrome-window.md](macos-chrome-window.md), which also adds tracker blocking,
site icons and a settings panel. Navigation, dialogs, downloads and packaging still follow this
document.
Scope: `crates/rc-macos`, `scripts/package-macos.rs`, a new `macos` job in
`.github/workflows/ci.yml` and the documents that describe them. `rc-core` gets
three small fixes, listed under Shared core. The Linux and Windows shells are
otherwise unchanged.

## Problem

The experimental macOS shell works, but it does not feel like a Mac browser and
lacks behaviour Chrome users rely on:

* Tabs and the address field compete for one toolbar row above 850 points, and
  the layout changes shape below it. The mode label, a second close button and a
  permanent CPU line take space Safari gives to the page.
* `target="_blank"` links, `window.open`, `alert`/`confirm`/`prompt` and
  `<input type="file">` do nothing, because the `WKUIDelegate` methods are absent.
* A failed navigation is only printed to stderr.
* There is no find in page, zoom, reopen closed tab, print or tab-by-number.
* Shortcuts contradict both browsers: Cmd+Shift+N selects the next tab instead of
  opening a private one.
* The packaged app has no App Transport Security entry, so plain `http://` pages
  can fail in the bundle although they load from the bare binary. It is also
  unsealed, single-architecture and has a hard-coded version.

## Goals

1. Safari's "separate" tab layout at every window width.
2. Chrome's everyday functions and shortcuts, listed under Commands.
3. A sealed, versioned `.app`, ZIP and DMG with checksums, built in CI.
4. Documents that match the code.

## Non-goals

Omnibox suggestions, extensions, sync, tab dragging, multiple windows, session
restore, favicons, a settings window, tracker blocking or the anti-fingerprint
scripts on macOS, and changing the user agent. Camera and microphone requests stay
denied. Interface text stays in English, as in the other shells. An actual
Developer ID signature needs the maintainer's certificate; the packager supports
it but the project does not ship one.

## Interface

```
+--------------------------------------------------------------------+
| (o)(o)(o)  <  >        [ example.com            ]  R *  P   v   +  |  toolbar
| Docs   News   Rust                                                 |  favourites, 28 pt
| x   Example Domain       | x   Rust Language        |              |  tabs, 36 pt
| find: [ text       ]  <  >  Not found                       Done   |  find, 36 pt
|                                                                    |
|                              page                                  |
| CPU 1.0%  Memory 80 MiB  GPU unavailable                           |  status, 24 pt
+--------------------------------------------------------------------+
```

R is reload, which becomes stop while loading, and * is the bookmark star. P is the "Private" badge, shown
only for private tabs. v opens the Downloads menu.

* **Toolbar.** Back, forward, address (centred, 180 to 640 pt), reload/stop,
  bookmark star (filled when saved), private badge, downloads, new tab. Back and forward are disabled when the page
  has nowhere to go. A 2 pt progress line sits under the toolbar while loading.
* **Address.** Shows only the host when idle and the full URL when focused.
  Plain-HTTP pages are prefixed "Not Secure — ". While the field is being edited,
  page updates never touch it. Escape or switching tabs drops the draft and
  restores the page address; Return moves focus to the page. A new tab focuses the
  field. `about:blank` shows as empty.
* **Favourites bar.** Shown when `Prefs::show_bookmarks` is on, a normal tab is
  selected and there are bookmarks. Toggled with Cmd+Shift+B and persisted.
* **Tab bar.** Hidden with one tab. Tabs share the width equally, never below
  120 pt; past that the bar scrolls. The selected tab uses a neutral fill, not the
  accent colour. The close button is on the left.
* **Find bar.** Cmd+F opens, Return and Cmd+G go forward, Cmd+Shift+G goes back,
  Escape or Done closes and returns focus to the page. Cmd+G with the bar closed
  opens it. Search wraps and follows `Prefs::find_case`. WebKit reports only
  whether there was a match, so no count is shown. The bar closes on tab switch
  and its text is discarded, so a private search never reaches a normal tab.
* **Status line.** Off by default; View > Show or Hide Resource Usage turns it on for the
  session.

The minimum window width is 640 pt, so every control and the private badge fit.

One function computes every frame from the content bounds and four booleans. It is
pure Rust in `layout.rs`, so it is unit-tested without AppKit.

## Commands

| Command | Shortcut |
| --- | --- |
| New tab / new private tab / close tab | Cmd+T / Cmd+Shift+N / Cmd+W |
| Reopen closed tab | Cmd+Shift+T |
| Next / previous tab | Ctrl+Tab / Ctrl+Shift+Tab, Cmd+Shift+] / Cmd+Shift+[ |
| Tab 1 to 8 / last tab | Cmd+1 to Cmd+8 / Cmd+9 |
| Back / forward | Cmd+[ / Cmd+] |
| Reload / stop | Cmd+R / Cmd+. |
| Address | Cmd+L |
| Find / next / previous | Cmd+F / Cmd+G / Cmd+Shift+G |
| Zoom in / out / actual size | Cmd++ (also Cmd+=) / Cmd+- / Cmd+0 |
| Bookmark page (toggle) | Cmd+D |
| Favourites bar | Cmd+Shift+B |
| Print | Cmd+P |
| Minimise / full screen / hide / quit | Cmd+M / Ctrl+Cmd+F / Cmd+H / Cmd+Q |

This replaces Cmd+Shift+P/N/I/O/B/F. New Normal Tab stays in the File menu
without a shortcut, because Cmd+T inherits the current tab's mode.

Menus follow the Mac order: RustChrome, File, Edit, View, History, Bookmarks,
Downloads, Window. RustChrome > Search Engine lists the built-in engines and writes
the shared `engine` preference. Back and Forward live in History, and the bookmark
commands in Bookmarks; those menus keep their fixed items and rebuild only the saved
pages below them, so shortcuts work in private tabs too. Reopen Closed Tab is in File.

## Behaviour

* **New-window requests.** The delegate builds the `WKWebView` from the
  configuration WebKit passes and does not load the request itself. The opener's
  data store, and therefore private mode, carries over. An empty target means
  `about:blank`; other non-HTTP(S) targets are refused. The tab opens selected,
  after its opener. macOS allows scripted pop-ups by default, so every configuration
  sets `javaScriptCanOpenWindowsAutomatically` to NO.
* **Frames.** Frames inside a page may also load `about:srcdoc`, `blob:` and `data:`.
* **Cmd+click** needs the real key held, because scripts can fake a click. It cancels the navigation and opens a background tab that shares the
  opener's store. Two private tabs therefore share a session when one opened the
  other; private tabs opened from the menu stay isolated.
* **Closing.** `window.close()` closes only tabs a page opened. Closing a
  page-opened tab selects the tab to its left, otherwise the right neighbour takes
  over. Closing the last tab, by any route, closes the window and quits. A
  tab whose first navigation becomes a download closes itself, unless it is the last.
* **Dialogs.** `alert`, `confirm` and `prompt` name the requesting host and first
  select the tab they belong to. From the second dialog on, a checkbox blocks
  further dialogs until the page changes. File inputs open `NSOpenPanel`, honouring
  the multiple and directory flags.
* **Errors.** A provisional navigation failure or a web process crash loads a local
  page with `loadHTMLString:baseURL:nil` and records `failed_url` for the tab, taken from
  the error: by then the view reports the previous page again.
  Cancellation (`NSURLErrorDomain` -999) and policy interruption
  (`WebKitErrorDomain` 102) are ignored, and a failure after commit is only logged so
  a partly loaded page survives. While `failed_url` is set, the address, reload and
  Reopen Closed Tab use it, and history, bookmarks and zoom do nothing. It clears
  when anything else commits, `about:blank` included, or another address is requested;
  otherwise a script could fill a blank page under the failed address. Text is HTML-escaped.
* **Zoom.** `pageZoom` in Chrome's steps: 50, 67, 75, 80, 90, 100, 110, 125, 150,
  175, 200, 250, 300. Normal tabs use `load_zooms`, `zoom_for`, `remember_zoom` and
  `save_zooms`, reading before each write, and reapply on commit with
  `Prefs::zoom` as the fallback. Stored values outside the range are clamped on read
  and left on disk. Private tabs neither read nor write the file.
* **Closed tabs.** An in-memory `SessionState` (20 entries), never loaded or saved.
  Only web URLs of normal tabs are pushed. Reopening always creates a selected
  normal tab at the end; with nothing to reopen it beeps.
* **State updates.** Key-value observation of `estimatedProgress`, `title`, `URL`,
  `loading`, `canGoBack` and `canGoForward`. Observers are removed before a tab is.
* **Opening links.** The controller becomes the application delegate and handles
  `application:openURLs:`. Links always open in new normal tabs, in order, the last
  one selected, and the window comes forward. The start page opens only if launch
  finished without a link. Unsupported schemes are ignored.

## Shared core

* `Prefs::update` changes one key and refuses to overwrite a malformed file. The
  existing `load` falls back to defaults, so load-then-save would erase settings.
* `host_of` keeps bracketed IPv6 hosts intact; today they all collapse to `[`, which
  would give them one shared zoom entry and site rule.
* `SessionSeed::new` mixes in a counter. Two draws in one clock tick could repeat,
  which is why `seeds_are_odd_and_vary` failed intermittently on macOS.

## Packaging

`package-macos <new-output-directory> [--universal] [--sign IDENTITY] [--notarize PROFILE]`

* Version comes from `crates/rc-macos/Cargo.toml`; build number from
  `RUSTCHROME_BUILD_NUMBER`, default 1.
* `MACOSX_DEPLOYMENT_TARGET=11.3`, matching `LSMinimumSystemVersion`.
* `Info.plist` gains HTTP and HTTPS URL types, category, copyright, and
  `NSAllowsArbitraryLoadsInWebContent` with `NSAllowsLocalNetworking`. The app's
  own requests keep the ATS default.
* The bundle is always sealed: ad hoc by default, or with the given identity,
  hardened runtime and a timestamp. `--notarize` requires `--sign`, submits with
  `notarytool` and staples.
* Outputs: `RustChrome.app`, `RustChrome-<version>-macos-<arch>.zip`, the matching
  `.dmg` with an Applications link, and a `.sha256` for each. `<arch>` is `arm64`,
  `x86_64` or `universal`.
* Order: build, seal the app, notarize and staple it, create the ZIP and DMG, sign,
  notarize and staple the DMG, then write checksums last.
* The packager verifies the seal, plist and architectures before it reports success.

## Alternatives considered

| Option | Why not |
| --- | --- |
| Safari's compact layout (today's direction) | The active tab is the address field, which needs custom field drawing and leaves tabs unreadable in a 500 pt window. |
| Native `NSWindow` tabbing | One window and toolbar per tab. Free dragging, but it replaces the controller's tab ownership and private-mode handling, a rewrite for one feature. |
| Interface in HTML, like Windows | Shares code with that shell, but adds a privileged web view and loses native accessibility and appearance. |
| Move to `objc2` now | Safer bindings, but it would touch every line and hide the behavioural change. Worth doing separately. |
| `cargo-bundle` for packaging | Adds a build dependency and still needs scripts for signing, DMG and checks. |

## Risks

| Risk | Mitigation |
| --- | --- |
| A page loops `alert()` and locks the browser | Block checkbox from the second dialog on. |
| Observer left on a released view crashes | Add and remove in one pair of functions; the self-test opens and closes tabs repeatedly. |
| Completion handler not called makes WebKit raise | Each delegate calls its handler once on every path. |
| Pop-up tab leaks private data to the normal store | Store inherited from WebKit's configuration; self-test asserts it. |
| Changed shortcuts surprise current users | Listed in the README and release notes; the shell is experimental. |
| Ad hoc signing mistaken for notarization | Documents and packager output both say Gatekeeper will still block it. |

## Verification

Unit tests cover layout, address display, zoom steps, the closed-tab stack and
error-page escaping. The native self-test covers layout, tab controls, every
shortcut that has no modal, find, zoom, pop-ups, private inheritance and the error
page, and answers script dialogs through the modal run loop. It replaces the old
assertions on the 850 pt breakpoint, the mode label and the previous shortcuts. It
needs an active desktop, so it is a local check, not a CI gate.

CI runs on a macOS runner for the same triggers as the other jobs: formatting,
clippy with warnings denied, unit tests, a universal package, DMG and checksum
verification, and artifact upload.

Manual checks: print a page with Cmd+P; choose one and several files in a file
input; open the bundle from Finder and from a link while it is closed.

## Build order

1. `layout.rs`, `zoom.rs`, `error_page.rs` and helpers in `navigation.rs`,
   `tabs.rs`, `bookmarks.rs`; shared-core fixes. Check: `cargo test`.
2. `macos.rs`, with `macos/dialogs.rs` and `macos/ui_test.rs`. Check: self-test.
3. `scripts/package-macos.rs` and `ci.yml`. Check: a full local package.
4. README, `docs/MACOS.md`, `docs/PRIVACY.md`, `docs/ARCHITECTURE.md`, `docs/QA.md`
   and the wiki pages. Check: a fresh reviewer compares them with the code.
