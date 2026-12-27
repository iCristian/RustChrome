# Decisions

Architectural decisions and their reasoning. New decisions get appended; they
are never silently changed. "Why" matters more than the choice itself.

## D1. Two shells over one core, not one `Browser` trait

GTK and Win32 have almost no shared surface — widget signals vs COM callbacks,
`Rc<RefCell<…>>` vs apartment-threaded COM, 2,400-line signal wiring vs
controller lifecycle. A trait forces the lowest common denominator and a pile of
`#[cfg]`. What is genuinely shared (prefs, storage, parsing, ranking, privacy
payloads, dashboard, navigation allow-list) lives in `rc-core`, tested there
without a display server.

Origin: README "two honest shells over one core beats one abstraction that fits
neither"; docs/ARCHITECTURE.md.

## D2. `prefs.json` has exactly one writer, and writes are atomic

The 0.2.0 erasure bug happened because two writers with different schemas
saved a theme toggle. Every store write goes through `write_atomic` (temp file +
rename); a corrupt file falls back to defaults instead of stopping the browser.

## D3. The privacy dashboard is rendered only by `rc-core`

A single renderer means one set of claims, impossible to drift into two variants
per shell. Never re-implement the dashboard in a shell.

## D4. The UI webview only ever shows our own document

The UI webview never navigates to anything but its own HTML; content webviews
pass every navigation through `rc_core::is_allowed_navigation`. Untrusted
content must not reach native functionality.

## D5. User agents are honest per engine

WebKitGTK identifies as WebKit, WebView2 as Chromium. Lying about the engine is
itself a fingerprint. The JS shim does not repeat the lie.

## D6. Anti-fingerprinting is per-session, not per-version

Canvas noise is a pure function of (pixel, per-session seed): stable within a
session, different every launch, rotated by "New identity". A fixed pattern (the
original defect) was a stable cross-session identifier.

## D7. Privacy is the boot state, not a settings page

Permissions default to denied, Strict mode neutralises WebGL/WebRTC, browser
presents one generic machine. The product declines to monetise the surfaces it
controls. This is a product principle, not a feature toggle.

## D8. Release artifacts should not live in git history

`rel2/…rel9/` committed tarballs, Zips, probe JSONs and an `exe`. Generated
binaries bloat history and add nothing to version control. Decision: move
release delivery to GitHub Releases / CI artifacts and `.gitignore` new `rel*/`.
Requires authorization before deleting committed history. (Open — see
TECHNICAL_DEBT #8.)

## D9. Two honest shells, never merged

No plan to rewrite Linux as Windows or vice versa. A single abstraction would
lose more than it gains.

## D10. Theme colours live once, in `rc-core`, and each shell renders them in its own substrate

Themes are a shared semantic `Palette` (window, chrome, surfaces, text, accent,
hairlines, new-tab page) defined and tested in `rc-core/src/themes.rs`. Linux
renders it as GTK `@define-color` blocks over one theme-agnostic rule sheet;
Windows injects `html[data-theme]` CSS blocks into `chrome.html` at startup. No
shell carries a second copy of the colours, so a palette change can't drift.

Rationale: the two substrates genuinely differ (GTK widgets vs WebView2 HTML),
so forcing one CSS representation would be D1's mistake again. What is shared is
the *data* — the palette and its validity — which is exactly what `rc-core` owns.
The two default themes (light/dark) reproduce the 0.2.2 colours slot-for-slot so
upgrading never restyles an existing user, and a test enforces it.

## D11. Theme count is deliberately small and curated

Six themes: two defaults plus four tasteful accents (Graphite, Sepia, Midnight,
Nord; two of them light). Fifty skins would be noise, not value. Adding a theme
is a one-block change in `themes.rs` plus a test — the point is that the *data*
is cheap to extend even though the shipped set is small.

## D12. The macOS window follows Safari, its behaviour follows Chrome

**The layout part is superseded by D16.**

The toolbar holds the address, and tabs get their own row below it at every window
width. Commands and shortcuts are the ones Chrome users know. The earlier design put
tabs and address in one row and changed shape in narrow windows, which left neither
enough room. The shell uses native AppKit controls rather than the HTML interface of
the Windows shell, because that gives system appearance and accessibility without a
privileged web view.

The cost was changing six shortcuts. The shell is experimental, so this was the time.

Origin: docs/designs/macos-shell-refresh.md, which lists the other options.

## D13. A tab opened by a page shares that page's session

On macOS, each private tab the user opens is isolated. A tab opened by a private page,
through a link or a Cmd+click, uses the same session as its opener. WebKit requires
this for pop-ups, and sign-in windows depend on it. It also means a private page can
never open a tab in the normal, persistent store.

## D14. One preference is changed with `Prefs::update`

D2 lets a corrupt `prefs.json` fall back to defaults when it is read. Reading and then
saving would write those defaults over the user's file. `Prefs::update` changes one key
and returns an error if the file cannot be parsed. New code that changes a setting
should use it. This adds to D2; reading still falls back to defaults.

## D15. The macOS packager is one Rust file that uses Apple's tools

`scripts/package-macos.rs` has no dependencies and calls `codesign`, `hdiutil` and
`notarytool`. `cargo-bundle` would add a dependency and still need scripts for signing
and the disk image. The app is always signed, ad hoc when no certificate is given, and
the packager says plainly that Gatekeeper will block an app that is not notarized.

## D16. The macOS window follows Chrome, with the Mac's own materials

The Safari layout of D12 did not suit the people this browser is for: they come from Chrome.
Tabs are now in the title bar and always visible. The controls are still native, and the
translucency comes from system materials, so it follows the user's accessibility settings.

Origin: docs/designs/macos-chrome-window.md.

## D17. macOS passwords live in the Keychain, and filling always needs the user

The project does not want an unaudited password manager. On macOS it does not need one: the
system Keychain stores and encrypts the passwords, and RustChrome only decides which page may
receive one. Every fill needs a click and Touch ID or the Mac's password. That is slower than
automatic filling, but a hidden form or an injected script cannot collect anything.

## D18. On macOS the fingerprint script runs in private tabs only, by default

It tells pages that the time zone is UTC and the language is English. In normal tabs, where
people keep calendars and mail open, that shows wrong times. The setting can extend it to every
tab. The other shells keep their default.

## D19. Each macOS profile is a process of its own

The core keeps one data directory per process, and that is what makes profiles safe: a process
that never learns about another profile's folder cannot leak into it. An open profile costs a
Dock icon and some memory. Profiles are local names, never accounts.

Origin: docs/designs/macos-chrome-window.md.

## D20. On macOS the page is drawn behind the bars, and WebKit keeps it readable

People wanted the translucency of Safari with the tabs of Chrome. WebKit's
`obscuredContentInsets` does this without tricks, but only since macOS 26. Older systems keep
the earlier window instead of an imitation that would hide part of the page.

Origin: docs/designs/macos-chrome-window.md.

## D21. macOS texts are translated in Rust, with the English text as the key

A table in the code works in the app, in the bare binary and in tests, and a test fails when a
translation is missing. The cost is that rewording an English text means changing its key too.
The other shells are in English only.

Origin: docs/designs/macos-chrome-window.md.

## D22. The macOS app updates itself, with a signature of the project's own

It asks GitHub once a day and installs nothing without a yes. The app has no Developer ID, so
Apple's signature cannot prove who made a package, and a checksum beside the download would
prove nothing if the GitHub account were taken over. A key kept outside GitHub does. This is an
exception to "no update checks", which still holds for the other shells, and it can be turned off.

Origin: docs/designs/macos-chrome-window.md.

## D23. Plain buttons on pages get round corners, below any rule of the page

WebKit falls back to a square, raised button when a site sets only its background or border. A
style sheet at user level changes that fallback, and every rule of the site still wins. It needs
a private class, because a style added by script would have the rank of the site's own.

Origin: docs/designs/macos-chrome-window.md.
