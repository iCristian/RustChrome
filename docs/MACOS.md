# RustChrome on macOS

RustChrome for macOS is an experimental browser for macOS 11.3 or later. It is
written in Rust and uses the system's own AppKit and WebKit (WKWebView). The
window and the shortcuts follow Chrome; the controls and materials are the Mac's.

![RustChrome on macOS, with the page showing through its translucent bars](screenshot-macos.png)

> **No browser is completely secure, and this one is experimental.** Trackers and
> third-party cookies are blocked, and passwords are kept in the macOS Keychain. But
> normal tabs keep cookies and save your browsing history to disk, and nobody outside
> the project has reviewed the code. See [Privacy and data](#privacy-and-data) and
> [Passwords](#passwords).

Contents: [Features and shortcuts](#features-and-shortcuts) ·
[Privacy and data](#privacy-and-data) · [Passwords](#passwords) ·
[Build and package](#build-and-package) · [Code map](#code-map) ·
[Validation](#validation) · [Known gaps](#known-gaps)

## Features and shortcuts

### The window

* **Tabs.** In the title bar, with the site's icon and title. Drag a tab to move it.
  Close it with its × or the middle mouse button. Tabs shrink as you open more, and
  then the bar scrolls. The arrow at the left lists every open tab.
* **Toolbar.** Back, forward, reload or stop, home, the address field, downloads, your
  [profile](#profiles) and the ⋮ menu. A "Private" label appears while a private tab is selected.
* **Address field.** Shows the address without `https://`. Click it, or press Cmd+L, to
  see and edit all of it. Pages loaded over plain HTTP start with "Not Secure". Type
  words to search. Escape drops what you typed.
  * The icon at the left opens the **site menu**: whether the connection is encrypted,
    tracker blocking for this site, and clearing this site's data.
  * A **key** appears when you have a saved password for the site.
  * The **star** adds or removes a bookmark.
* **Bookmarks bar.** Hidden in private tabs and when there are no bookmarks.
* **Find bar.** Floats over the page. It says "Not found" when there is no match. WebKit
  does not report how many matches there are, so there is no count.
* **Resource usage.** A line below the page with the CPU and memory of the browser and
  the WebKit processes that work for it. Turn it on in the ⋮ menu, the View menu or
  Settings. The choice is remembered.
* **Translucent bars.** On macOS 26 and later the page scrolls behind the tabs, toolbar,
  settings panel and status line, and shows through them, blurred. Buttons, the address and
  the find bar are Liquid Glass. On older systems the bars show the desktop instead. If you
  turn on **Reduce transparency** in System Settings, they become solid.

The window cannot be narrower than 640 points, or 760 with the settings panel open.

### Settings

Open them with Cmd+, or **⋮ > Settings…**. They appear in a panel beside the page, and
every change applies at once.

| Section | What you can change |
| --- | --- |
| Profile | open the window that manages profiles |
| Version and updates | the version you have, a button to check for a new one, and the daily check; see [Updates](#updates) |
| Language | same as macOS, English or Spanish; see [Language](#language) |
| Appearance | theme (same as macOS, light, dark), bookmarks bar, resource usage |
| Start and search | home page, search engine |
| Privacy | trackers, ads, third-party cookies, secure connections, clearing data |
| Recognising your Mac | whether sites get made-up details of your Mac, and whether to block 3D and calls |
| Passwords | whether to offer to save them, and the list of saved ones |
| Pages | default zoom, matching case when finding |
| Storage | how much space each profile's cache takes, and buttons to clear it |

Changes to blocking and fingerprint protection apply to pages you open or reload afterwards.

### Updates

Once a day, RustChrome looks on GitHub for a new version. If there is one, it asks whether to
**Update**, wait until **Later**, or **Skip This Version**. Nothing is downloaded before you
agree. You can keep browsing during the update, and the new version starts when you restart
RustChrome.

**Settings > Version and updates** shows your version and has the button **Check for
Updates**, which is also in the RustChrome menu. Turn off **Look for new versions daily** to
check only by hand. Guest windows never check by themselves.

* The request goes to `api.github.com`. GitHub sees your IP address, as any site does. The
  request carries no cookies, version or system details.
* An update is installed only if it was signed with the project's own key and is the version
  you were offered. Otherwise the app you have stays as it was.
* RustChrome must be in a folder you can write to, such as Applications.
* After an update, macOS may ask again whether RustChrome may use a
  [saved password](#passwords).

Builds made before 0.3.1 may not have this feature. If **Version and updates** is missing from
Settings, replace the app once by hand with the one from the
[releases page](https://github.com/iCristian/RustChrome/releases). The bare binary cannot
replace itself; it opens that page instead.

### Language

The interface is in English or Spanish. By default it follows the languages in System
Settings, and falls back to English. A change applies at once to the window, the menus and the
dialogs, and each profile has its own choice. The window that asks for a profile, and guests,
use the choice of the profile opened last.

Sites are asked for the chosen language too. That, and the texts that macOS and WebKit supply,
such as the save dialog and the page's context menu, change when you reopen RustChrome.

### Profiles

Profiles keep people, or work and home, apart. They stay on this Mac and need no account.
Each one has its own cookies, history, bookmarks, passwords, settings and window.

* **The round button** in the toolbar shows the open profile. Its menu opens, adds and edits
  profiles. **Profiles > Manage Profiles…** (Cmd+Shift+M) shows all of them.
* **At startup**, RustChrome asks who is using it if there is more than one profile. Turn off
  **Show on startup** in that window to open the last one used.
* **Guest** windows keep cookies and history in memory only. Downloads stay on disk.
* **Delete** removes a profile's data and saved passwords. The first profile cannot be
  deleted, because it holds the data you had before profiles existed.

Every open profile is a separate process with its own icon in the Dock. A crash or a leak in
one does not reach the others. Profiles are not locked: anyone who can use your Mac account
can open them all. Profiles other than the first need macOS 14 or later.

### Freeing disk space

The cache holds copies of pages and images so that sites load faster. **Settings > Storage**
shows what it takes for each profile. **Clear** empties one, and **Clear All Caches** empties
all of them. You stay signed in, because cookies are not part of the cache. A profile that is
open in another window has to be cleared from that window.

### Shortcuts

| Command | Shortcut | Menu |
| --- | --- | --- |
| Settings | Cmd+, | RustChrome |
| Manage profiles | Cmd+Shift+M | Profiles |
| New tab | Cmd+T | File |
| New private tab | Cmd+Shift+N | File |
| New normal tab | none | File |
| Reopen closed tab | Cmd+Shift+T | File |
| Go to the address field | Cmd+L | File |
| Close tab | Cmd+W | File |
| Print | Cmd+P | File |
| Undo / redo | Cmd+Z / Cmd+Shift+Z | Edit |
| Cut / copy / paste / select all | Cmd+X / Cmd+C / Cmd+V / Cmd+A | Edit |
| Find | Cmd+F | Edit |
| Next match / previous match | Cmd+G / Cmd+Shift+G | Edit |
| Reload | Cmd+R | View |
| Stop loading | Cmd+. | View |
| Zoom in | Cmd++ or Cmd+= | View |
| Zoom out / actual size | Cmd+- / Cmd+0 | View |
| Full screen | Ctrl+Cmd+F | View |
| Back / forward | Cmd+[ / Cmd+] | History |
| Add or remove a bookmark | Cmd+D | Bookmarks |
| Clear browsing data | Cmd+Shift+Delete | History |
| Show or hide the bookmarks bar | Cmd+Shift+B | Bookmarks |
| Next tab | Ctrl+Tab or Cmd+Shift+] | Window |
| Previous tab | Ctrl+Shift+Tab or Cmd+Shift+[ | Window |
| Tab 1 to 8 | Cmd+1 to Cmd+8 | none |
| Last tab | Cmd+9 | none |
| Minimise | Cmd+M | Window |
| Hide RustChrome / hide others | Cmd+H / Option+Cmd+H | RustChrome |
| Quit | Cmd+Q | RustChrome |

In the find bar, Return goes to the next match and Escape closes the bar.
Cmd+click opens a link in a background tab.

**Your keyboard may use other keys.** macOS moves shortcuts such as Cmd+[ on some
keyboard layouts. The menu shows the key that works on yours.

### Shortcuts that changed

Earlier builds used different keys. Cmd+Shift+N and Cmd+Shift+B now do
something else.

| Shortcut | Before | Now | Use instead |
| --- | --- | --- | --- |
| Cmd+Shift+N | next tab | new private tab | Ctrl+Tab |
| Cmd+Shift+P | previous tab | nothing | Ctrl+Shift+Tab |
| Cmd+Shift+I | new private tab | nothing | Cmd+Shift+N |
| Cmd+Shift+O | new normal tab | nothing | File > New Normal Tab |
| Cmd+Shift+B | back | bookmarks bar | Cmd+[ |
| Cmd+Shift+F | forward | nothing | Cmd+] |

Cmd+D used to save a bookmark. It now also removes one that is already saved.

### How things behave

* **New tabs.** Cmd+T opens a tab of the same kind as the current one, normal or
  private. New tabs load your home page and put the cursor in the address field.
* **Closing tabs.** Closing the last tab closes the window and quits the app.
  Reopen Closed Tab remembers up to 20 normal tabs, in memory only.
* **Links that open a new window** open in a new tab. Pages cannot open pop-ups
  without a click. A page can close only a tab that a page opened.
* **Page dialogs** name the site that asks. From the second dialog on, you can stop
  the page from showing more. File inputs open the normal macOS file dialog.
* **Pages that fail to load** show an error page with a "Try again" link. The
  address stays, so Cmd+R tries again.
* **Zoom** goes from 50% to 300%. Normal tabs remember it for each site.
* **Downloads.** Each download asks where to save. Existing files are never
  overwritten, and files are not opened for you. The Downloads menu shows progress;
  choose an active download to cancel it. The list is empty after a restart. Pause
  and resume are not available.
* **Links from other apps** open in normal tabs, even if a private tab is selected.
* **Camera and microphone** requests from pages are denied.
* **Light and dark mode.** The app follows macOS unless you choose a theme. Websites decide for themselves
  whether to support dark mode; RustChrome does not change their colours. It also
  leaves WebKit's user agent alone, so a site may send a different page than it
  sends to Safari.
* **Buttons on web pages.** When a site sets only a button's background or border, WebKit
  draws the rest in an old style, with square corners and a raised edge. RustChrome gives those
  buttons round corners and a flat edge. Anything the site itself sets wins.

## Privacy and data

Everything here is on by default unless it says otherwise. You can change it in Settings.

* **Tracker blocking.** WebKit refuses requests to the hosts on RustChrome's built-in
  list when another site asks for them. Add your own rules to `filters.txt` in the data
  folder; only rules that name a whole host, such as `||ads.example^`, work on macOS. The
  list is short, so expect it to miss some trackers.
* **Ad blocking** (off) also hides common ad boxes.
* **Third-party cookies** are not sent, in addition to WebKit's own tracking prevention.
* **Secure connections first.** An `http://` address is tried over HTTPS, and plain HTTP
  is used only if that fails. Needs macOS 15.2 or later.
* **Recognising your Mac.** Even without cookies, a site can recognise you by details such as
  the graphics card, time zone and language. **Give sites made-up details** answers with
  common ones instead. Pages then get UTC as the time zone and English as the language, so it
  runs only in private tabs unless you choose otherwise.
* **Also block 3D and video calls** (off) removes WebGL and WebRTC in those same tabs. It hides
  more, but 3D maps, games and calls in the browser stop working there.
* **Clear cookies and site data on quit** (off).
* **If a site breaks**, open the site menu and turn off **Block Trackers** for it.

The results in [PRIVACY.md](PRIVACY.md) were measured on Linux and Windows. On macOS the
same probe runs in the [native self-test](#native-self-test), in a private tab.

None of this hides your IP address or makes you anonymous.

### What is stored

The data folder is `~/.local/share/rustchrome`, or `$XDG_DATA_HOME/rustchrome` when
that variable is set.

| Data | Where | Normal tabs | Private tabs |
| --- | --- | --- | --- |
| History: title, full URL with its query string, and time | `macos-history.jsonl` in the data folder | written | not written |
| Bookmarks | `bookmarks.json` in the data folder | read and written | not available |
| Zoom for each site, stored by host name | `zoom.json` in the data folder | read and written | not used |
| Search engine, bookmarks bar, blocking | `prefs.json` in the data folder | shared | shared |
| Mac-only settings, and sites where you chose "Never" for passwords | `macos-settings.json` in the data folder | shared | shared |
| Sites where blocking is off | `shields.json` and `macos-rules` in the data folder | read and written | read only |
| Icons of bookmarked sites | `macos-icons` in the data folder | read and written | not used |
| Names and colours of profiles | `macos-profiles.json` in the data folder | shared | shared |
| When updates were last checked, and the version you skipped | `macos-updates.json` in the data folder | shared | shared |
| Passwords | the macOS Keychain | saved when you agree | can be filled, never saved |
| Cache | `~/Library/Caches`, or the profile's WebKit store | kept | kept in memory only |
| Cookies and other website data | WebKit's own store, in `~/Library/WebKit` | kept | kept in memory only |
| Downloaded files | the place you choose | kept | kept |

Every profile except the first has a data folder of its own, `profiles/<id>` inside the data
folder, and a WebKit store of its own.

The app makes its data folder readable only by you. WebKit does not encrypt cookies.
macOS keeps other accounts out of them, and FileVault protects them if the Mac is stolen.

The packaged app and the bare `rustchrome-macos` binary share the data folder. Their
website data is separate, because WebKit names its folder after the app.

### Clearing data

* **⋮ > Clear Browsing Data…** removes history, cookies and other site data, and cached
  files. You choose which. Bookmarks, downloads and passwords stay.
* **Site menu > Clear Cookies and Data** does it for one site and its subdomains.
* **History > Clear History…** empties only the history file.

The hosts in `zoom.json` and `shields.json` are not cleared by any command. Delete the files
to remove them.

### Private tabs

* Each private tab you open from the menu, with a shortcut or with the + button has
  its own session. It cannot see the cookies of any other tab.
* Tabs that a private **page** opens, through a link or a Cmd+click, share that
  page's session. Sites in both tabs can see the same cookies.
* Private tabs write no history or zoom, and cannot open or save bookmarks. They are
  not offered by Reopen Closed Tab.
* Files downloaded from a private tab stay on disk. The Downloads menu hides their
  names.
* Private tabs do not hide your IP address and do not make you anonymous.

## Passwords

When you sign in to a site, RustChrome offers to save the password. **Save** stores it in
your login Keychain, **Not Now** forgets it, and **Never** stops asking on that site.

To use one, click the **key** in the address field and choose a user name. macOS asks for
Touch ID or your Mac's password every time. **Settings > Manage Passwords…** lists them, and
lets you copy or delete one. A copied password leaves the clipboard after a minute, unless
you copied something else. If you quit before that, it stays there.

What protects them:

* macOS encrypts the Keychain and asks you before another app reads one of these items.
  RustChrome never writes a password to its own files.
* A password is offered only on the exact site it was saved for, over HTTPS. A look-alike
  address or a subdomain does not get it.
* Nothing is filled by itself, so a hidden form cannot collect a password.

What does not:

* After you fill a password, scripts on that page can read it. This is true of every browser.
* Malware running under your account, or someone using your unlocked Mac.
* A password you type into a fake site yourself.

**After you rebuild or update the app**, macOS may ask again whether RustChrome may use a saved
password. An ad hoc signature changes with every build, so macOS sees a different app.

The reasons behind these rules are in
[designs/macos-chrome-window.md](designs/macos-chrome-window.md#passwords).

## Build and package

You need macOS 11.3 or later, Rust, and Xcode or its command-line tools. Run
everything from the root of the repository.

To build and run without packaging:

```sh
cargo build --release -p rustchrome-macos
./target/release/rustchrome-macos
```

Set `RUSTCHROME_START_URL` to open another page at startup. The macOS app accepts one
address, not a list.

To make the app:

```sh
mkdir -p target
rustc --edition 2021 scripts/package-macos.rs -o target/package-macos
./target/package-macos target/macos-distribution
open target/macos-distribution/RustChrome.app
```

The output folder must not exist yet. The packager does its own release build, in
`target/macos-package`.

### Options

| Option | Effect |
| --- | --- |
| `--universal` | build for Apple silicon and Intel; the default is this Mac's processor only |
| `--sign IDENTITY` | sign with a Developer ID Application certificate; the default is an ad hoc signature |
| `--notarize PROFILE` | send the app and the DMG to Apple for notarization and attach the result; needs `--sign` |
| `--update-key FILE` | sign the ZIP with this private key, so that installed copies accept it as an update; see [Publishing an update](#publishing-an-update) |
| `--help` | show the options |

`RUSTCHROME_BUILD_NUMBER` sets the build number (`CFBundleVersion`). It may contain
digits and dots, and defaults to 1. The version comes from
`crates/rc-macos/Cargo.toml`.

A universal build needs both Rust targets:

```sh
rustup target add aarch64-apple-darwin x86_64-apple-darwin
```

### Output

`<arch>` is `arm64`, `x86_64` or `universal`.

| File | What it is |
| --- | --- |
| `RustChrome.app` | the app |
| `RustChrome-<version>-macos-<arch>.zip` | the app, zipped |
| `RustChrome-<version>-macos-<arch>.dmg` | a disk image with the app and a link to Applications |
| the same two names with `.sha256` | checksums; check them with `shasum -a 256 -c <file>` |
| `RustChrome-<version>-macos-<arch>.zip.sig` | the update signature, only with `--update-key` |

The packager replaces your home folder's path with `~` in the program, so that the app does
not carry your user name.

Before it reports success, the packager checks the app's `Info.plist`, processor
types and signature.

### Signing and notarization

Without `--sign`, the app has only an ad hoc signature. That proves the files have not
changed since they were built. It does not say who built them, so **Gatekeeper blocks
the app on other Macs**. An app you build yourself opens normally on the same Mac.

To distribute the app you need an Apple Developer account and a Developer ID
Application certificate. The project does not provide one. Save your notarization
credentials once, under a profile name you choose:

```sh
xcrun notarytool store-credentials PROFILE
```

Then package with both options:

```sh
./target/package-macos target/macos-signed --universal \
  --sign "Developer ID Application: NAME (TEAMID)" --notarize PROFILE
```

Every build uses the hardened runtime, which stops other programs from injecting code. With
an identity, the signature also gets a timestamp. The app
is notarized before the ZIP and DMG are made, so both contain the finished app.

**Not tried yet:** Developer ID signing, notarization and `--universal` have not been
run locally.

### Publishing an update

Installed copies look at the releases of the repository named by `REPOSITORY` in
`crates/rc-macos/src/updates.rs`. To offer them a new version:

1. Raise `version` in `crates/rc-macos/Cargo.toml`.
2. Package it with the private key, kept outside the repository:

   ```sh
   ./target/package-macos target/macos-release --update-key PATH/TO/update-key.pem
   ```

3. Create a GitHub release and attach the ZIP and its `.zip.sig`, without renaming them.
   The tag must be the version, such as `v0.3.1`.

Drafts, pre-releases, and releases without both files are ignored. A copy takes the package for
its own processor, or the universal one.

**Keep the private key secret and backed up.** Whoever has it can sign an update that every
copy accepts. If it is lost, existing copies cannot update by themselves again. Never put it in
the repository or in CI logs. This signature is separate from Apple's: without a Developer ID,
Gatekeeper still blocks the first download on other Macs.

A fork needs its own key and its own `REPOSITORY`. Create a key, then put the second command's
output in `PUBLIC_KEY`. The packager refuses a key that does not match it.

```sh
(umask 077; openssl ecparam -name prime256v1 -genkey -noout -out update-key.pem)
openssl ec -in update-key.pem -pubout -outform DER | tail -c 65 | xxd -p -c 65
```

### Making it the default browser

The app tells macOS that it can open `http` and `https` links. Move `RustChrome.app` to
Applications and open it once. Then choose it under **System Settings > Desktop & Dock >
Default web browser**. On older versions of macOS the setting is in
**System Preferences > General**. The bare binary cannot be chosen; only the packaged
app can.

## Code map

Everything is in `crates/rc-macos/src`.

| File | What it does |
| --- | --- |
| `main.rs` | entry point; prints an error on other systems |
| `macos.rs` | the controller: tabs, navigation, downloads, history, WebKit callbacks |
| `macos/tab_strip.rs` | the tabs in the title bar |
| `macos/chrome.rs` | toolbar, address field, bookmarks bar, find bar, menus |
| `macos/profiles.rs`, `profiles.rs` | the profiles window and menu; the list of profiles and which one starts |
| `macos/cache.rs`, `disk.rs` | the size of each profile's cache, and clearing it |
| `macos/settings.rs` | the settings panel, and the one function that changes a setting |
| `macos/updates.rs`, `updates.rs` | asking, checking and installing; which release is newer and when to look |
| `macos/glass.rs` | translucent materials |
| `macos/hover.rs` | the highlight under the pointer, for every small button |
| `language.rs`, `spanish.rs`, `macos/languages.rs` | the current language; the Spanish texts; telling macOS and WebKit |
| `macos/privacy.rs` | content rules, fingerprint script, the style of plain buttons, site menu, clearing data |
| `macos/passwords.rs`, `macos/keychain.rs` | saving and filling passwords; the Keychain |
| `macos/favicons.rs` | site icons |
| `macos/dialogs.rs` | `alert`, `confirm`, `prompt` and file inputs |
| `macos/ui_test.rs`, `macos/ui_test/` | the native self-test, built only with the `ui-test` feature |
| `layout.rs` | the position of every row, as plain arithmetic |
| `mac_prefs.rs` | settings that only macOS has |
| `content_rules.rs` | filter lists as WebKit content rules |
| `logins.rs` | which pages may save or receive a password |
| `navigation.rs` | which addresses may load, and what the address field shows |
| `tabs.rs`, `zoom.rs`, `error_page.rs` | tab order, zoom steps, the error page |
| `bookmarks.rs`, `history.rs`, `downloads.rs` | saved pages, the history file, download state |
| `resources.rs` | CPU and memory of the browser and its WebKit processes |

`scripts/package-macos.rs` is the packager. It is one Rust file with no dependencies.
The app icon is the project's logo, `assets/logo.svg`. The reasons behind the design are in
[designs/macos-chrome-window.md](designs/macos-chrome-window.md) and, for navigation and page
behaviour, [designs/macos-shell-refresh.md](designs/macos-shell-refresh.md).

Things to know before changing the code:

* All AppKit and WebKit work happens on the main thread. AppKit can call back into the
  controller at any time, so keep each borrow of its Rust state short.
* `attach_tab` adds the observers and delegates of a web view; `detach_view` removes
  them. A web view must be detached before its tab is removed.
* WebKit raises an exception if a completion handler is not called. Every path must call
  it exactly once.
* A tab opened by a page must use the configuration WebKit passes in. That is what keeps
  a private session private.
* Text for people goes through `tr("…")`, or `say!("… {}", value)` when it holds a value. The
  English text is the key, and its translation goes in `spanish.rs`. A unit test fails if one
  is missing. Text that stays on screen is written in `chrome::set_texts`, which runs again
  when the language changes. Messages in the terminal stay in English.
* The web view fills the window, bars included. For what the user can see of the page, use
  `Shell::page_area`, not the web view's frame.
* Change settings through `settings::set`, whoever asks. It saves the value and applies it.
* Never log a password, and never fill one without `authenticate` and a new origin check.
* Never install a package before `is_signed` accepts it, and keep the test overrides behind the
  `ui-test` feature.
* Shared preferences are saved with `Prefs::update`. It changes one key and refuses to replace a
  file it cannot read.
* A damaged bookmark or history file is reported. New entries are not written over it.

## Validation

### Automatic checks

```sh
cargo fmt --all -- --check
rustfmt --edition 2021 --check scripts/package-macos.rs
cargo clippy -p rustchrome-macos --all-targets --features ui-test -- -D warnings
cargo test -p rc-core
cargo test -p rustchrome-macos --features ui-test
rustc --edition 2021 --test scripts/package-macos.rs -o target/package-macos-tests
./target/package-macos-tests
```

The `macos` job in `.github/workflows/ci.yml` runs these commands. It also makes a
universal package, checks the checksums and the disk image, and uploads the ZIP and DMG.
**That job is new and has not run yet.**

### Native self-test

```sh
python3 scripts/macos_ui_test.py
python3 scripts/macos_ui_test.py --snapshots target/ui-snapshots
```

This builds the app with the `ui-test` feature, starts a local web server, and drives
the real window. It needs Python 3.9 or later and an active desktop, and windows open
and close by themselves. CI compiles this test but does not run it. `--snapshots` also
saves pictures of the window in light and dark mode.

Its parts run side by side. `--only` with `main`, `protection`,
`profiles`, `updates`, `bars` or `snapshots` runs one.

* **main** clicks and drags tabs, and covers the settings panel, shortcuts, find, zoom,
  pop-ups, private tabs, the error page, dialogs, appearance and downloads. It switches the
  language and looks for text left in English or cut off. A second run
  checks that saved data survived a restart. A third checks that "clear on quit" worked.
* **protection** checks tracker blocking, third-party cookies, clearing one site, passwords
  and the fingerprint script, and that a page cannot pose as another address. It compares
  two launches with `privacy_check.py`.
* **profiles** opens a profile from the window, then checks that nothing crosses between
  profiles or stays behind after a guest, that a cache can be cleared, and that deleting a
  profile removes all of it.
* **updates** offers a small test app from the local server. Packages that were changed, signed
  with another key, too old or missing must be refused, and a good one must replace the app.
* **bars** checks that the page scrolls behind the bars but is laid out clear of them, that the
  pointer over a bar does not reach the page, that pages are asked for the saved language, and
  that plain buttons on pages get round corners.
  It runs alone, because WebKit follows the pointer only in the window in front.

Bookmarks, history and settings go to a temporary folder, and cookies to a separate WebKit
store that is deleted afterwards. The password checks save a few made-up logins in your login
Keychain under the name "RustChrome self-test", and delete them. This build skips Touch ID,
because nobody is there to answer.

### By hand

The self-test does not cover these. Use test data, not your own profile.

* Fill and copy a password in the packaged app, with Touch ID and with the Mac's password.
* Enter and leave full screen, and turn on Reduce Transparency.
* Print a page with Cmd+P.
* Choose one file, then several, in a file input.
* Open the packaged app from Finder, and from a link in another app while it is closed.
* Set it as the default browser.
* Update the packaged app from a real release, and restart it from the message.
* Use the window with VoiceOver.

## Known gaps

* **Privacy.** The built-in tracker list is short. The IP address is not hidden.
* **Passwords.** No import, sync, generator or passkeys. Multi-step sign-ins may be saved
  without the user name, which you can type in before saving.
* **Languages.** English and Spanish only. Reasons that come from the system or a library, such
  as a disk error, can appear in another language.
* **Missing features.** Address suggestions, custom search engines, userscripts, more than one
  window, moving tabs between windows, and session restore.
* **Distribution.** No signed or notarized build exists. No release for macOS exists either, so
  updating from GitHub has only been tested against a local server.
* **Testing.** CI has not run on macOS yet. VoiceOver, long sessions, older macOS
  versions, Intel Macs and a range of real websites have not been tested systematically.
  There has been no independent security review.
* **Dependencies.** The `block` and `objc` crates are old. Cargo warns that a future Rust
  version will reject `block`. See [TECHNICAL_DEBT.md](../TECHNICAL_DEBT.md).
