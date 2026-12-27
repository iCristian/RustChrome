# Architecture

Browser shells over one shared core. The point of the split is that browser
behaviour is written and tested once, and each platform only has to render it.

```
                 crates/rc-core          (no GUI dependencies)
        omnibox rules · prefs store · bookmarks io · session records
        privacy payloads · tab-search ranking · site rules · dashboard
                    │                              │
        ┌───────────┴───────────┐      ┌───────────┴────────────┐
        │   src/main.rs         │      │  crates/rc-windows     │
        │   GTK3 + WebKitGTK    │      │  Win32 + WebView2      │
        └───────────────────────┘      └────────────────────────┘
```

A third, experimental shell in `crates/rc-macos` uses AppKit and WKWebView. It takes
address parsing, search engines, preferences, bookmarks, per-site zoom, filter lists, site
shields, the fingerprint script and the closed-tab list from `rc-core`. It does not have the
other shells' full feature set. Passwords, which only this shell saves, live in the macOS
Keychain.

Each tab owns one WKWebView. Normal tabs share WebKit's persistent data store. A
private tab opened by the user gets its own store, held in memory; a tab opened by a
private page shares that page's store. Visits in normal tabs are saved to
`macos-history.jsonl`, which only this shell uses.

See [MACOS.md](MACOS.md) for the module map, the rules for changing the code, the tests
and the known gaps.

## Why separate shells instead of one abstraction

A `Browser` trait covering both GTK and Win32 ends up with the lowest common
denominator of both widget toolkits and a pile of `#[cfg]` inside it. The GTK
shell is 2,400 lines of signal wiring that has no meaning on Windows, and the
Windows shell talks to COM callbacks that have no meaning on Linux. What is
genuinely shared — preferences, storage, parsing, ranking, privacy payloads,
the dashboard — already lives in `rc-core` and is tested there.

## Modules

| `lib.rs` | navigation allow-list, omnibox parsing, search engines, data directories |
| `store.rs` | atomic JSON stores: prefs, bookmarks, userscripts |
| `features.rs` | bookmark import (Chrome JSON, Netscape HTML), export, session records, tab search, site rules, custom engines |
| `privacy.rs` | the injected payloads and the probe script, shared by both engines |
| `themes.rs` | curated themes and the shared semantic palette; both shells render it in their own substrate |
| `dashboard.rs` | the one renderer for the privacy dashboard |
| `crates/rc-windows/src/main.rs` | process entry, DPI awareness, single-instance mutex |
| `window.rs` | Win32 window, work-area clamping, DWM frame theming |
| `titlebar.rs` | tabs in the title bar: frame removal, native caption buttons, Snap Layouts |
| `webview.rs` | WebView2 environment/controller lifecycle and failure reporting |
| `app.rs` | tabs, navigation, downloads, permissions, layout |
| `chrome.rs` | the HTML UI bridge: message types, load, post |
| `privacy.rs` | WebView2 settings that WebKitGTK exposes differently |
| `downloads.rs` | destination policy, name sanitising, collision handling |
| `pages.rs` | new-tab and error pages |
| `assets/chrome.html` | the tab strip, toolbar, menus and panels as HTML/CSS |
| `crates/rc-macos/src/macos.rs` | macOS controller: tabs, navigation, downloads, WebKit callbacks |
| `macos/tab_strip.rs`, `chrome.rs`, `settings.rs`, `glass.rs`, `hover.rs`, `dialogs.rs` | macOS tabs; toolbar and menus; settings panel; materials; button highlights; page dialogs |
| `macos/privacy.rs`, `passwords.rs`, `keychain.rs`, `favicons.rs` | macOS blocking and site data; password rules; Keychain access; site icons |
| `macos/profiles.rs`, `macos/cache.rs` | macOS profiles, one process each; the size of their caches |
| `macos/updates.rs` | macOS updates: asking, checking the signature, replacing the app |
| `layout.rs`, `mac_prefs.rs`, `content_rules.rs`, `logins.rs`, `profiles.rs`, `disk.rs`, `language.rs`, `spanish.rs`, `updates.rs` | macOS logic that is tested without a window |

## Threading and ownership

**Linux.** Single-threaded GTK main loop. Every WebView lives in a `GtkStack`;
per-tab state is `Rc<RefCell<…>>`, so a signal handler that runs while another
handler holds a borrow would panic — which is why handlers take short borrows and
never call back into the widget tree while holding one.

**Windows.** WebView2 is COM and apartment-threaded. Environments and controllers
are created on the UI thread and used only from it. `App` is a thread-local
`Rc<RefCell<App>>`; the message bridge calls into it through `with_app`, which
counts a dropped callback instead of silently discarding it (`DROPPED_MESSAGES`).
Controllers live beside the webview they belong to, and `SetBounds` failures are
counted (`BOUNDS_FAILURES`) because for two days that failure looked exactly like
success.

**macOS.** AppKit's main thread. One controller object receives every callback; its Rust
state is reached through a raw pointer, so borrows are kept short because AppKit can call
back in. Observers are added and removed in one pair of functions, `attach_tab` and
`detach_view`.

## Data on disk

`%LOCALAPPDATA%\RustChrome` or `~/.local/share/rustchrome`:

| `prefs.json` | typed `Prefs` struct, round-trips unknown keys |
| `bookmarks.json` | flat list |
| `session.json` | tabs, active index, `dirty` flag for crash detection |
| `sites.json` | per-site permission rules |
| `zoom.json` | page zoom by host |
| `shields.json` | sites where blocking is off |
| `macos-history.jsonl` | macOS only: visits in normal tabs |
| `macos-settings.json` | macOS only: settings the other shells do not have |
| `macos-updates.json` | macOS only: when updates were last checked, and the version skipped |
| `macos-profiles.json`, `profiles/<id>/` | macOS only: the list of profiles; one data directory for each |
| `macos-rules/`, `macos-icons/` | macOS only: compiled blocking rules; icons of bookmarked sites |
| `userscripts/` | `.js` files injected at document start |
| `ui/chrome.html` | the browser UI, written from the binary at startup |

The data folder on macOS is the same as on Linux. Shared JSON store writes use
`write_atomic` (temp file + rename). The macOS history file instead uses locked JSON-lines appends and explicit error reporting;
its bookmark path also reports corrupt data rather than silently replacing it.

## Invariants worth knowing

1. `prefs.json` has one writer. Two writers with different schemas is how the
   Linux shell used to erase a user's settings on a theme toggle. To change a single
   key, use `Prefs::update`: it refuses to replace a file it cannot parse, where `load`
   followed by `save` would reset every other setting.
2. The Linux/Windows privacy dashboard is rendered by `rc-core`; the macOS shell
   shows its protections in its settings panel instead.
3. A password never reaches `rc-core`, a file or a log. Only `macos/passwords.rs` reads one
   from the Keychain, after the user has confirmed.
4. The Windows UI webview stays on the application's own document; content
   navigation is checked by platform policy. macOS uses `navigation::allowed`.
5. Nothing in `rc-core` knows what a window is, which is why it is testable in CI
   without a display server.
