# macOS: Chrome window, protections and passwords

Status: implemented, 2026-12-27. Replaces the window layout of
[macos-shell-refresh.md](macos-shell-refresh.md). The rest of that document still applies.

## Problem

* The Safari layout put tabs below the address, hid them with a single tab and rebuilt every
  tab button whenever a page changed its title. People who come from Chrome found it odd.
* The macOS shell had none of the blocking or fingerprint protection of the other shells,
  and no way to clear cookies.
* It could not save passwords. People reuse weak ones when a browser does not help.
* Settings were spread over menus, and resource usage was hard to find and forgotten on exit.

## Goals

1. A window that Chrome users recognise, built from native macOS controls and materials.
2. Tracker blocking that WebKit enforces, not a script that a page can work around.
3. Passwords that no page, file or other app can read without the user's consent.
4. One panel with every setting.
5. Profiles that keep people apart without any account.

Not goals: password sync, import or generation, passkeys, autofill without a click, moving
tabs between windows, and any claim that the browser is "100% secure".

## Window

```
+----------------------------------------------------------------------+
| (o)(o)(o) v  [icon] Mail     x | [icon] News     x /icon Docs   x\ +  |  tabs, 40 pt
|  <-  ->  R  H  ( i  example.com/page                    key  * )  D ⋮ |  toolbar, 44 pt
|  [icon] Mail   [icon] Calendar                                        |  bookmarks, 30 pt
|                                             ( find…     ^  v  x )     |
|                         page                              | Settings |
|  CPU 3.1%   Memory 412 MB (browser 90, pages 322)   5 processes       |  status, 24 pt
+----------------------------------------------------------------------+
```

* The content view fills the window, title bar included. An empty compact `NSToolbar` makes
  macOS centre the window buttons on the tab row; it is hidden in full screen.
* Each tab is one `NSView` that lives as long as its page. Updates change its text and
  position. Nothing is rebuilt, so hovering, dragging and VoiceOver are not interrupted.
* While a tab is dragged, its **neighbours** move in the `NSTabView`. Moving the dragged item
  would take its web view out of the window and interrupt the page.
* The selected tab and the toolbar are filled with the same translucent colour.
* On macOS 26 and later the web view fills the window. `obscuredContentInsets` tells WebKit
  which edges are covered, so the page is laid out clear of the bars and still drawn behind
  them. Frosted glass over it blurs what scrolls past. Before macOS 26 there is no such
  property: the page ends at the bars, and they show the desktop.
* A veil over that glass, light or dark with the theme, keeps text readable. It was chosen for
  the two hardest cases: a white page in dark mode and a black one in light mode.
* The address field, find bar and password prompt sit on `NSGlassEffectView` on macOS 26 and
  later, and on `NSVisualEffectView` before that. Both honour Reduce Transparency. Sheets over
  a page are tinted, because the page can have any colour.
* The settings panel narrows the page instead of covering its content.

## Protections

| Protection | How | Default |
| --- | --- | --- |
| Trackers and ads | `rc-core` lists compiled to `WKContentRuleList`, third-party requests only | trackers on, ads off |
| Third-party cookies | a `block-cookies` rule, on top of WebKit's own tracking prevention | on |
| HTTPS first | `preferredHTTPSNavigationPolicy` with fallback, macOS 15.2 or later | on |
| Fingerprint script | `rc-core`'s script, as in the other shells | private tabs |
| Clear on quit | quitting waits for WebKit to delete the data, for at most five seconds | off |

* The first page waits until the rules are compiled, so none loads without them.
* A per-site exception becomes an `ignore-previous-rules` rule. Exceptions are saved in
  `shields.json`, so they cannot be made from a private tab.
* The fingerprint script reports UTC and English to pages. In normal tabs that would show
  wrong times in calendars, so there it is a choice. Every private session has its own seed;
  sharing one would link private tabs to normal ones.
* If the rules fail to compile, the site menu and the settings panel say so.

## Passwords

**Storage.** Internet-password items in the login Keychain, marked with the security domain
`RustChrome`. macOS encrypts them and asks before another app reads one. The browser never
writes a password to its own files.

**Rules**

1. A login belongs to one exact scheme, host and port. Subdomains do not share it.
2. Only HTTPS pages take part, plus this computer's own servers for developers.
3. Only the main frame of the selected normal tab can offer to save.
4. Nothing is saved until the user presses Save, and nothing is filled until the user picks a
   login **and** confirms with Touch ID or the Mac's password.
5. After that confirmation the origin is checked again, first by the browser and then by the
   script inside the page. A form that would submit over plain HTTP is refused.
6. The scripts run in their own `WKContentWorld`. A page cannot call their message handler.
   Everything they send is still treated as untrusted input.
7. A copied password is marked as concealed, stays on this Mac and leaves the clipboard after a
   minute if nothing else was copied.

**What this does not protect against**

* Once filled, a password is in the page. A script on that site can read it, as in any browser.
* Malware that runs as the user, or that controls the unlocked Mac.
* A phishing site the user types a password into. The browser only refuses to fill it there.
* Copies in memory are not wiped: AppKit and WebKit keep their own.
* Cookies. WebKit stores them unencrypted. macOS file permissions and FileVault protect them.

## Address field

WebKit's `URL` property names the *next* site as soon as a navigation starts, while the old
page is still on screen. A page could use that to pose as a site that is slow to answer. So
the shell keeps the address of the page that has committed, and shows the lock, the key and
the site menu for that one. An address the user typed is shown at once, without a lock.

The local error page has an address of its own, `rustchrome-error://page/`. With a blank one
it would share the origin of the page that opened the tab, which could then rewrite it.

## Profiles

**One process per profile.** Each has its own data folder, `WKWebsiteDataStore` and Keychain
group, chosen before anything else is loaded. The rest of the browser sees a single profile,
so no code path can mix two. The price is one Dock icon and some memory per open profile.

* The first profile *is* the old data folder. Nothing has to be migrated.
* A file lock stops two processes from opening the same profile. Opening it again brings the
  window that has it to the front.
* A profile's id is checked before it becomes a folder name, so a damaged list cannot make
  the browser delete another folder.
* Deleting removes passwords, then WebKit's data, then the folder, and the list entry last.
  If a step fails, the profile is still listed and can be deleted again.
* A guest uses an in-memory WebKit store and a temporary folder that is removed on quit.
* The cache size is measured on a background thread. An open profile is cleared through
  WebKit. For a closed one the browser takes its lock and removes WebKit's `NetworkCache`
  folder. Opening its store instead would keep it in use and block deleting the profile.

Rejected: several profiles in one process. Preferences, bookmarks and paths are global to the
process in `rc-core`, and one missed call would leak data between profiles.

## Language

The English text in the code is the key to a table with the Spanish one. `tr` accepts only
text that is part of the program (`&'static str`), so a page title or a profile name can never
be translated by mistake. Tests check that every text has a translation, that none is unused,
and that the placeholders match.

The choice is also given to macOS and WebKit, through the `AppleLanguages` value of this process
alone. They read it once, so their own texts change at the next start.

Rejected: Apple's `.strings` files. They are looked up in the app bundle, so the bare binary and
the tests would have none, and a missing text would only show at run time.

## Updates

* The release list comes from GitHub's API in a session without cookies or cache. Only packages
  under the repository's own download address are considered.
* The ZIP is signed with ECDSA P-256. macOS verifies it with its Security framework, so there is
  no cryptography of ours. The public key is in the program.
* The signature covers the ZIP, and the version inside must be the one offered. An old package
  with a valid signature therefore cannot pass for a new one.
* The new app is unpacked beside the old one, and the two change places in one step
  (`renamex_np`). A failure or a power cut leaves a complete app.

Rejected: the Sparkle framework. It does more, but it would be the first dependency that is not
Rust, with a helper app to sign and package.

## Buttons

Our own buttons and menus use the system's capsule shape and glass where they exist, and the
rounded style before that. Small buttons share one highlight, a circle with the same centre as
the round end of the glass around it. AppKit's own is a box that does not fit there. For buttons on pages, see D23 in [DECISIONS.md](../../DECISIONS.md).

## Alternatives

* **An encrypted file of our own.** It would need its own key storage and review. The Keychain
  already does both.
* **`WKWebView`'s AutoFill of iCloud passwords.** It needs an entitlement that Apple grants to
  registered browsers with a Developer ID.
* **The other shells' network script.** It misses images and scripts written in the HTML.
* **Downloading site icons in the browser process.** Parsing images from the web is a classic
  way in, so the page's sandboxed process decodes them and returns plain pixels.

## Testing

`profiles.rs`, `disk.rs`, `layout.rs`, `mac_prefs.rs`, `content_rules.rs`, `logins.rs`, `resources.rs` and `updates.rs` have unit tests.
`scripts/macos_ui_test.py` clicks and drags in the real window, and checks blocking, cookies,
passwords, profiles, updates and the fingerprint script against a local server that answers as two sites.
Touch ID is skipped in that build only, behind the `ui-test` feature.
