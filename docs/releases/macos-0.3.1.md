# RustChrome for macOS 0.3.1

First published build of the experimental macOS app. For Apple silicon and macOS 11.3 or later.

## What is in it

* Tabs in the title bar, a settings panel, bookmarks, history, downloads, find, zoom and printing
* Tracker and third-party cookie blocking, and private tabs
* Passwords in the macOS Keychain, separate local profiles, and a view of each profile's cache
* English and Spanish
* **New:** updates. The app looks for a new version once a day and asks before installing it
* **New:** buttons in the style of macOS, in the app and on pages that leave them plain

## Install

Open the DMG and drag RustChrome to Applications. If you have an earlier build, quit it and
replace it: it may not be able to update by itself.

**macOS blocks the app the first time**, because it is not signed with an Apple Developer ID or
notarized. After trying to open it, go to System Settings > Privacy & Security and choose Open
Anyway. Do this only if you trust this download, and check its SHA-256 first.

## Know before you use it

* It is experimental, and nobody outside the project has reviewed its security.
* Normal tabs keep cookies and save your history to disk until you clear it.
* It has been tested on one Apple silicon Mac with macOS 27.4. There is no Intel download.
* Once a day it asks GitHub for the list of releases. You can turn that off in Settings.

The guide is in
[docs/MACOS.md](https://github.com/iCristian/RustChrome/blob/icristian-compilar-rustchrome-para-macos/docs/MACOS.md).
The `.zip.sig` file is the signature that installed copies check before they update.
