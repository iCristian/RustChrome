#![allow(deprecated, unexpected_cfgs)]

use std::ffi::CStr;
use std::os::raw::{c_char, c_void};
use std::sync::Once;

use block::{Block, ConcreteBlock};
use cocoa::base::{id, nil, BOOL, NO, YES};
use cocoa::foundation::{NSPoint, NSRect, NSSize, NSString};
use objc::declare::ClassDecl;
use objc::runtime::{Class, Object, Sel};
use objc::{class, msg_send, sel, sel_impl};

#[link(name = "WebKit", kind = "framework")]
extern "C" {}

#[link(name = "objc")]
extern "C" {
    fn objc_setAssociatedObject(object: id, key: *const c_void, value: id, policy: usize);
    fn objc_getAssociatedObject(object: id, key: *const c_void) -> id;
}

static TAB_ITEM_KEY: u8 = 0;

const HOME: &str = "https://www.google.com/";
const INTEGRATED_TABS_MIN_WIDTH: f64 = 850.0;

unsafe fn string(value: &str) -> id {
    NSString::alloc(nil).init_str(value)
}

unsafe fn text(value: id) -> Option<String> {
    if value == nil {
        return None;
    }
    let bytes: *const c_char = msg_send![value, UTF8String];
    if bytes.is_null() {
        None
    } else {
        Some(CStr::from_ptr(bytes).to_string_lossy().into_owned())
    }
}

unsafe fn navigate(view: id, url: &str) {
    if view == nil {
        eprintln!("RustChrome: no active tab");
        return;
    }
    let value = string(url);
    let target: id = msg_send![class!(NSURL), URLWithString: value];
    let _: () = msg_send![value, release];
    if target == nil {
        eprintln!("RustChrome: invalid URL: {url}");
        return;
    }
    let request: id = msg_send![class!(NSURLRequest), requestWithURL: target];
    let _: id = msg_send![view, loadRequest: request];
}

unsafe fn report_error(context: &str, error: &dyn std::fmt::Display) {
    eprintln!("RustChrome: {context}: {error}");
    let alert: id = msg_send![class!(NSAlert), new];
    let title = string(context);
    let details = string(&error.to_string());
    let _: () = msg_send![alert, setMessageText: title];
    let _: () = msg_send![alert, setInformativeText: details];
    let _: () = msg_send![title, release];
    let _: () = msg_send![details, release];
    let _: isize = msg_send![alert, runModal];
    let _: () = msg_send![alert, release];
}

struct RetainedObject(id);

impl Drop for RetainedObject {
    fn drop(&mut self) {
        unsafe {
            let _: () = msg_send![self.0, release];
        }
    }
}

unsafe fn download_tracker(this: &Object) -> *mut crate::downloads::Tracker {
    let pointer: *mut c_void = *this.get_ivar("downloadTracker");
    pointer.cast()
}

unsafe fn page_details(view: id) -> Option<(String, String)> {
    if view == nil {
        return None;
    }
    let url: id = msg_send![view, URL];
    if url == nil {
        return None;
    }
    let absolute: id = msg_send![url, absoluteString];
    let url = text(absolute)?;
    if !crate::navigation::is_web(&url) {
        return None;
    }
    let title: id = msg_send![view, title];
    let title = text(title)
        .filter(|title| !title.is_empty())
        .unwrap_or_else(|| url.clone());
    Some((title, url))
}

unsafe fn active_view(this: &Object) -> id {
    let tabs: id = *this.get_ivar("tabs");
    let item: id = msg_send![tabs, selectedTabViewItem];
    if item == nil {
        nil
    } else {
        msg_send![item, view]
    }
}

unsafe fn is_private(view: id) -> bool {
    if view == nil {
        return true;
    }
    let configuration: id = msg_send![view, configuration];
    if configuration == nil {
        return true;
    }
    let store: id = msg_send![configuration, websiteDataStore];
    if store == nil {
        return true;
    }
    let persistent: BOOL = msg_send![store, isPersistent];
    persistent == NO
}

unsafe fn sync_address(this: &Object, view: id) {
    let field: id = *this.get_ivar("address");
    let url: id = msg_send![view, URL];
    let absolute: id = if url == nil {
        nil
    } else {
        msg_send![url, absoluteString]
    };
    if absolute != nil {
        let _: () = msg_send![field, setStringValue: absolute];
    } else {
        let empty = string("");
        let _: () = msg_send![field, setStringValue: empty];
        let _: () = msg_send![empty, release];
    }
}

unsafe fn add_tab(this: &Object, url: &str, private: bool) -> Result<(), &'static str> {
    let tabs: id = *this.get_ivar("tabs");
    let store: id = if private {
        msg_send![class!(WKWebsiteDataStore), nonPersistentDataStore]
    } else {
        msg_send![class!(WKWebsiteDataStore), defaultDataStore]
    };
    if store == nil {
        return Err("could not create website data store");
    }
    let config: id = msg_send![class!(WKWebViewConfiguration), new];
    let _: () = msg_send![config, setWebsiteDataStore: store];
    let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(1000.0, 600.0));
    let view: id = msg_send![class!(WKWebView), alloc];
    let view: id = msg_send![view, initWithFrame: frame configuration: config];
    let _: () = msg_send![config, release];
    if view == nil {
        return Err("could not create WKWebView");
    }
    let controller = this as *const Object as id;
    let _: () = msg_send![view, setNavigationDelegate: controller];
    let _: () = msg_send![view, setUIDelegate: controller];
    let identifier: id = msg_send![class!(NSObject), new];
    let item: id = msg_send![class!(NSTabViewItem), alloc];
    let item: id = msg_send![item, initWithIdentifier: identifier];
    let _: () = msg_send![identifier, release];
    let label = string(if private { "Private tab" } else { "New tab" });
    let _: () = msg_send![item, setLabel: label];
    let _: () = msg_send![label, release];
    let _: () = msg_send![item, setView: view];
    let _: () = msg_send![tabs, addTabViewItem: item];
    let _: () = msg_send![tabs, selectTabViewItem: item];
    navigate(view, url);
    let _: () = msg_send![item, release];
    let _: () = msg_send![view, release];
    refresh_tab_strip(this);
    Ok(())
}

extern "C" fn new_tab(this: &Object, _: Sel, _: id) {
    unsafe {
        let private = is_private(active_view(this));
        if let Err(error) = add_tab(this, HOME, private) {
            eprintln!("RustChrome: {error}");
            let _: () = msg_send![class!(NSSound), beep];
        }
    }
}

extern "C" fn new_private_tab(this: &Object, _: Sel, _: id) {
    unsafe {
        if let Err(error) = add_tab(this, HOME, true) {
            report_error("Could not open private tab", &error);
        }
    }
}

extern "C" fn new_normal_tab(this: &Object, _: Sel, _: id) {
    unsafe {
        if let Err(error) = add_tab(this, HOME, false) {
            report_error("Could not open normal tab", &error);
        }
    }
}

unsafe fn close_tab_item(this: &Object, item: id) {
    let tabs: id = *this.get_ivar("tabs");
    let count: isize = msg_send![tabs, numberOfTabViewItems];
    if item == nil {
        return;
    }
    let index: isize = msg_send![tabs, indexOfTabViewItem: item];
    if index < 0 {
        return;
    }
    if count <= 1 {
        let window: id = *this.get_ivar("window");
        let _: () = msg_send![window, performClose: nil];
    } else {
        let selected: id = msg_send![tabs, selectedTabViewItem];
        let _: id = msg_send![selected, retain];
        let _: () = msg_send![tabs, removeTabViewItem: item];
        if selected != item {
            let _: () = msg_send![tabs, selectTabViewItem: selected];
        }
        let _: () = msg_send![selected, release];
        refresh_tab_strip(this);
    }
}

extern "C" fn close_tab(this: &Object, _: Sel, _: id) {
    unsafe {
        let tabs: id = *this.get_ivar("tabs");
        let item: id = msg_send![tabs, selectedTabViewItem];
        close_tab_item(this, item);
    }
}

extern "C" fn close_tab_at_index(this: &Object, _: Sel, sender: id) {
    unsafe {
        let _: id = msg_send![sender, retain];
        let item = objc_getAssociatedObject(sender, (&TAB_ITEM_KEY as *const u8).cast());
        close_tab_item(this, item);
        let _: () = msg_send![sender, release];
    }
}

extern "C" fn select_tab_at_index(this: &Object, _: Sel, sender: id) {
    unsafe {
        let _: id = msg_send![sender, retain];
        let item = objc_getAssociatedObject(sender, (&TAB_ITEM_KEY as *const u8).cast());
        let tabs: id = *this.get_ivar("tabs");
        if item != nil {
            let index: isize = msg_send![tabs, indexOfTabViewItem: item];
            if index >= 0 {
                let _: () = msg_send![tabs, selectTabViewItem: item];
            }
        }
        let _: () = msg_send![sender, release];
    }
}

unsafe fn refresh_tab_strip(this: &Object) {
    let strip: id = *this.get_ivar("tabStrip");
    if strip == nil {
        return;
    }
    let children: id = msg_send![strip, subviews];
    let children: id = msg_send![children, copy];
    let child_count: usize = msg_send![children, count];
    for i in 0..child_count {
        let child: id = msg_send![children, objectAtIndex: i];
        let _: () = msg_send![child, removeFromSuperview];
    }
    let _: () = msg_send![children, release];
    let tabs: id = *this.get_ivar("tabs");
    let count: isize = msg_send![tabs, numberOfTabViewItems];
    let selected: id = msg_send![tabs, selectedTabViewItem];
    let scroll: id = *this.get_ivar("tabScroll");
    let clip: id = msg_send![scroll, contentView];
    let viewport: NSRect = msg_send![clip, bounds];
    let width = (count as f64 * 190.0).max(viewport.size.width);
    let _: () = msg_send![strip, setFrameSize: NSSize::new(width, 36.0)];
    for index in 0..count {
        let item: id = msg_send![tabs, tabViewItemAtIndex: index];
        let original: id = msg_send![item, label];
        let title = text(original).unwrap_or_else(|| "New tab".into());
        let button: id = msg_send![class!(NSButton), alloc];
        let button: id = msg_send![button, initWithFrame:
            NSRect::new(NSPoint::new(index as f64 * 190.0, 3.0), NSSize::new(158.0, 30.0))];
        let label = string(&title);
        let _: () = msg_send![button, setTitle: label];
        let _: () = msg_send![button, setToolTip: label];
        let _: () = msg_send![button, setAccessibilityLabel: label];
        let _: () = msg_send![label, release];
        let _: () = msg_send![button, setButtonType: 1usize];
        let _: () = msg_send![button, setState: if item == selected { 1isize } else { 0isize }];
        objc_setAssociatedObject(button, (&TAB_ITEM_KEY as *const u8).cast(), item, 1);
        let _: () = msg_send![button, setTarget: this as *const Object as id];
        let _: () = msg_send![button, setAction: sel!(selectTabAtIndex:)];
        let _: () = msg_send![strip, addSubview: button];
        let _: () = msg_send![button, release];
        let close: id = msg_send![class!(NSButton), alloc];
        let close: id = msg_send![close, initWithFrame:
            NSRect::new(NSPoint::new(index as f64 * 190.0 + 158.0, 3.0), NSSize::new(30.0, 30.0))];
        let label = string("×");
        let accessible = string(&format!("Close tab: {title}"));
        let _: () = msg_send![close, setTitle: label];
        let _: () = msg_send![close, setToolTip: accessible];
        let _: () = msg_send![close, setAccessibilityLabel: accessible];
        let _: () = msg_send![label, release];
        let _: () = msg_send![accessible, release];
        objc_setAssociatedObject(close, (&TAB_ITEM_KEY as *const u8).cast(), item, 1);
        let _: () = msg_send![close, setTarget: this as *const Object as id];
        let _: () = msg_send![close, setAction: sel!(closeTabAtIndex:)];
        let _: () = msg_send![strip, addSubview: close];
        let _: () = msg_send![close, release];
    }
}

unsafe fn step_tab(this: &Object, forward: bool) {
    let tabs: id = *this.get_ivar("tabs");
    let selected: id = msg_send![tabs, selectedTabViewItem];
    let index: isize = msg_send![tabs, indexOfTabViewItem: selected];
    let count: isize = msg_send![tabs, numberOfTabViewItems];
    if index >= 0 && count > 0 {
        if let Some(next) = crate::tabs::adjacent(index as usize, count as usize, forward) {
            let _: () = msg_send![tabs, selectTabViewItemAtIndex: next as isize];
        }
    }
}

extern "C" fn next_tab(this: &Object, _: Sel, _: id) {
    unsafe { step_tab(this, true) }
}

extern "C" fn previous_tab(this: &Object, _: Sel, _: id) {
    unsafe { step_tab(this, false) }
}

extern "C" fn selected_tab(this: &Object, _: Sel, _: id, item: id) {
    unsafe {
        if item != nil {
            let view: id = msg_send![item, view];
            sync_address(this, view);
            let window: id = *this.get_ivar("window");
            let title = string(if is_private(view) {
                "RustChrome - Private"
            } else {
                "RustChrome"
            });
            let _: () = msg_send![window, setTitle: title];
            let _: () = msg_send![title, release];
            let mode: id = *this.get_ivar("modeLabel");
            if mode != nil {
                let label = string(if is_private(view) {
                    "Private"
                } else {
                    "Normal"
                });
                let _: () = msg_send![mode, setStringValue: label];
                let _: () = msg_send![label, release];
            }
            reset_saved_menus(this, is_private(view));
            refresh_tab_strip(this);
            let tabs: id = *this.get_ivar("tabs");
            let index: isize = msg_send![tabs, indexOfTabViewItem: item];
            let strip: id = *this.get_ivar("tabStrip");
            if strip != nil && index >= 0 {
                let _: BOOL = msg_send![strip, scrollRectToVisible:
                    NSRect::new(NSPoint::new(index as f64 * 190.0, 0.0), NSSize::new(188.0, 36.0))];
            }
        }
    }
}

extern "C" fn go(this: &Object, _: Sel, _: id) {
    unsafe {
        let field: id = *this.get_ivar("address");
        let webview = active_view(this);
        let value: id = msg_send![field, stringValue];
        let input = text(value).unwrap_or_default();
        let prefs = rc_core::store::Prefs::load();
        if let Some(url) = crate::navigation::address(&input, &prefs.engine) {
            navigate(webview, &url);
        } else {
            eprintln!("RustChrome: unsupported or empty address");
            let _: () = msg_send![class!(NSSound), beep];
        }
    }
}

extern "C" fn back(this: &Object, _: Sel, _: id) {
    unsafe {
        let view = active_view(this);
        let _: id = msg_send![view, goBack];
    }
}

extern "C" fn forward(this: &Object, _: Sel, _: id) {
    unsafe {
        let view = active_view(this);
        let _: id = msg_send![view, goForward];
    }
}

extern "C" fn reload(this: &Object, _: Sel, _: id) {
    unsafe {
        let view = active_view(this);
        let _: id = msg_send![view, reload];
    }
}

extern "C" fn save_bookmark(this: &Object, _: Sel, _: id) {
    unsafe {
        if is_private(active_view(this)) {
            report_error(
                "Bookmarks unavailable",
                &"Bookmarks cannot be saved from private tabs.",
            );
            return;
        }
        let Some((title, url)) = page_details(active_view(this)) else {
            let _: () = msg_send![class!(NSSound), beep];
            return;
        };
        if let Err(error) = crate::bookmarks::save(&rc_core::store::bookmarks_path(), &title, &url)
        {
            report_error("Could not save bookmark", &error);
        }
    }
}

extern "C" fn open_saved(this: &Object, _: Sel, sender: id) {
    unsafe {
        if is_private(active_view(this)) {
            report_error(
                "Saved pages unavailable",
                &"Switch to a normal tab to open saved pages.",
            );
            return;
        }
        let value: id = msg_send![sender, representedObject];
        if let Some(url) = text(value).filter(|url| crate::navigation::is_web(url)) {
            navigate(active_view(this), &url);
        } else {
            report_error("Could not open saved page", &"Unsupported URL");
        }
    }
}

extern "C" fn clear_history(this: &Object, _: Sel, _: id) {
    unsafe {
        if is_private(active_view(this)) {
            report_error(
                "History unavailable",
                &"Switch to a normal tab to clear history.",
            );
            return;
        }
        let alert: id = msg_send![class!(NSAlert), new];
        let title = string("Clear browsing history?");
        let details = string("This removes saved history, not cookies or bookmarks. New visits will still be recorded.");
        let confirm = string("Clear History");
        let cancel = string("Cancel");
        let _: () = msg_send![alert, setMessageText: title];
        let _: () = msg_send![alert, setInformativeText: details];
        let _: id = msg_send![alert, addButtonWithTitle: cancel];
        let _: id = msg_send![alert, addButtonWithTitle: confirm];
        let response: isize = msg_send![alert, runModal];
        let _: () = msg_send![title, release];
        let _: () = msg_send![details, release];
        let _: () = msg_send![confirm, release];
        let _: () = msg_send![cancel, release];
        let _: () = msg_send![alert, release];
        if let Err(error) =
            crate::history::clear_if_confirmed(&crate::history::path(), response == 1001)
        {
            report_error("Could not clear history", &error);
        }
    }
}

unsafe fn saved_menu_item(menu: id, controller: id, title: &str, url: &str) {
    let label = string(&title.chars().take(100).collect::<String>());
    let empty = string("");
    let value = string(url);
    let item: id = msg_send![class!(NSMenuItem), alloc];
    let item: id =
        msg_send![item, initWithTitle: label action: sel!(openSaved:) keyEquivalent: empty];
    let _: () = msg_send![item, setTarget: controller];
    let _: () = msg_send![item, setRepresentedObject: value];
    let _: () = msg_send![item, setToolTip: value];
    let _: () = msg_send![menu, addItem: item];
    let _: () = msg_send![item, release];
    let _: () = msg_send![label, release];
    let _: () = msg_send![empty, release];
    let _: () = msg_send![value, release];
}

unsafe fn empty_menu_item(menu: id, title: &str) {
    let label = string(title);
    let empty = string("");
    let item: id = msg_send![class!(NSMenuItem), alloc];
    let item: id =
        msg_send![item, initWithTitle: label action: sel!(noAction:) keyEquivalent: empty];
    let _: () = msg_send![item, setEnabled: NO];
    let _: () = msg_send![menu, addItem: item];
    let _: () = msg_send![item, release];
    let _: () = msg_send![label, release];
    let _: () = msg_send![empty, release];
}

unsafe fn reset_saved_menus(this: &Object, private: bool) {
    let bookmarks: id = *this.get_ivar("bookmarksMenu");
    let history: id = *this.get_ivar("historyMenu");
    if bookmarks == nil || history == nil {
        return;
    }
    let _: () = msg_send![bookmarks, removeAllItems];
    let _: () = msg_send![history, removeAllItems];
    if private {
        empty_menu_item(bookmarks, "Unavailable in private tabs");
        empty_menu_item(history, "Unavailable in private tabs");
    } else {
        let controller = this as *const Object as id;
        menu_item(
            bookmarks,
            "Save Current Page",
            "d",
            1 << 20,
            sel!(saveBookmark:),
            controller,
        );
        menu_item(
            history,
            "Clear History...",
            "",
            0,
            sel!(clearHistory:),
            controller,
        );
    }
}

extern "C" fn update_menu(this: &Object, _: Sel, menu: id) {
    unsafe {
        let controller = this as *const Object as id;
        let downloads_menu: id = *this.get_ivar("downloadsMenu");
        let bookmarks_menu: id = *this.get_ivar("bookmarksMenu");
        let history_menu: id = *this.get_ivar("historyMenu");
        if menu == downloads_menu {
            let tracker = download_tracker(this);
            let entries = (*tracker).entries().to_vec();
            let _: () = msg_send![menu, removeAllItems];
            if entries.is_empty() {
                empty_menu_item(menu, "No downloads");
            } else {
                for entry in entries.iter().rev() {
                    let label = download_label(entry);
                    let name = string(&label);
                    let empty = string("");
                    let item: id = msg_send![class!(NSMenuItem), alloc];
                    let item: id = msg_send![item, initWithTitle: name
                        action: sel!(cancelDownload:) keyEquivalent: empty];
                    let token: id =
                        msg_send![class!(NSNumber), numberWithUnsignedLongLong: entry.token];
                    let _: () = msg_send![item, setRepresentedObject: token];
                    let _: () = msg_send![item, setTarget: controller];
                    let _: () = msg_send![item, setEnabled:
                        if entry.status == crate::downloads::Status::Active { YES } else { NO }];
                    let _: () = msg_send![menu, addItem: item];
                    let _: () = msg_send![item, release];
                    let _: () = msg_send![name, release];
                    let _: () = msg_send![empty, release];
                }
            }
        } else if menu == bookmarks_menu {
            if is_private(active_view(this)) {
                let _: () = msg_send![menu, removeAllItems];
                empty_menu_item(menu, "Unavailable in private tabs");
                return;
            }
            let result = crate::bookmarks::load(&rc_core::store::bookmarks_path());
            let _: () = msg_send![menu, removeAllItems];
            menu_item(
                menu,
                "Save Current Page",
                "d",
                1 << 20,
                sel!(saveBookmark:),
                controller,
            );
            let separator: id = msg_send![class!(NSMenuItem), separatorItem];
            let _: () = msg_send![menu, addItem: separator];
            match result {
                Ok(items) if items.is_empty() => empty_menu_item(menu, "No bookmarks"),
                Ok(items) => {
                    for item in items {
                        saved_menu_item(menu, controller, &item.title, &item.url);
                    }
                }
                Err(error) => {
                    empty_menu_item(menu, "Bookmarks unavailable");
                    report_error("Could not read bookmarks", &error);
                }
            }
        } else if menu == history_menu {
            if is_private(active_view(this)) {
                let _: () = msg_send![menu, removeAllItems];
                empty_menu_item(menu, "Unavailable in private tabs");
                return;
            }
            let result = crate::history::load(&crate::history::path());
            let _: () = msg_send![menu, removeAllItems];
            menu_item(
                menu,
                "Clear History...",
                "",
                0,
                sel!(clearHistory:),
                controller,
            );
            let separator: id = msg_send![class!(NSMenuItem), separatorItem];
            let _: () = msg_send![menu, addItem: separator];
            match result {
                Ok(items) if items.is_empty() => empty_menu_item(menu, "No history"),
                Ok(items) => {
                    for item in items.iter().rev() {
                        let date: id = msg_send![class!(NSDate), dateWithTimeIntervalSince1970: item.visited_at as f64];
                        let formatted: id = msg_send![class!(NSDateFormatter), localizedStringFromDate: date
                            dateStyle: 2usize timeStyle: 1usize];
                        let label = format!(
                            "{} ({})",
                            item.title,
                            text(formatted).unwrap_or_else(|| item.visited_at.to_string())
                        );
                        saved_menu_item(menu, controller, &label, &item.url);
                    }
                }
                Err(error) => {
                    empty_menu_item(menu, "History unavailable");
                    report_error("Could not read history", &error);
                }
            }
        }
    }
}

unsafe fn download_label(entry: &crate::downloads::Download) -> String {
    let (mut completed, mut total, mut indeterminate) = (-1_i64, 0_i64, true);
    if let Some(handle) = entry.handle {
        let download = handle as id;
        let progress: id = msg_send![download, progress];
        if progress != nil {
            completed = msg_send![progress, completedUnitCount];
            total = msg_send![progress, totalUnitCount];
            let unknown: BOOL = msg_send![progress, isIndeterminate];
            indeterminate = unknown == YES;
        }
    }
    crate::downloads::label(entry, completed, total, indeterminate)
}

extern "C" fn refresh_download_menu(this: &Object, _: Sel, _: id) {
    unsafe {
        let menu: id = *this.get_ivar("downloadsMenu");
        if menu == nil {
            return;
        }
        let tracker = download_tracker(this);
        let entries = (*tracker).entries().to_vec();
        let count: isize = msg_send![menu, numberOfItems];
        for index in 0..count {
            let item: id = msg_send![menu, itemAtIndex: index];
            let value: id = msg_send![item, representedObject];
            if value == nil {
                continue;
            }
            let token: u64 = msg_send![value, unsignedLongLongValue];
            if let Some(entry) = entries.iter().find(|entry| entry.token == token) {
                let name = string(&download_label(entry));
                let _: () = msg_send![item, setTitle: name];
                let _: () = msg_send![item, setEnabled:
                    if entry.status == crate::downloads::Status::Active { YES } else { NO }];
                let _: () = msg_send![name, release];
            }
        }
    }
}

extern "C" fn cancel_download(this: &Object, _: Sel, sender: id) {
    unsafe {
        let value: id = msg_send![sender, representedObject];
        if value == nil {
            return;
        }
        let token: u64 = msg_send![value, unsignedLongLongValue];
        let tracker = download_tracker(this);
        let Some(handle) = (*tracker).cancel(token) else {
            return;
        };
        let download = handle as id;
        let _: id = msg_send![download, retain];
        let controller = this as *const Object as id;
        let completion = ConcreteBlock::new(move |_: id| {
            let tracker = download_tracker(&*controller);
            (*tracker).finish(handle, crate::downloads::Status::Cancelled);
            let downloads: id = *(*controller).get_ivar("downloads");
            let _: () = msg_send![downloads, removeObject: download];
            let _: () = msg_send![download, release];
            refresh_download_menu(&*controller, sel!(refreshDownloadMenu:), nil);
        })
        .copy();
        let _: () = msg_send![download, cancel: &*completion];
        refresh_download_menu(this, sel!(refreshDownloadMenu:), nil);
    }
}

extern "C" fn decide_navigation(_: &Object, _: Sel, _: id, action: id, handler: id) {
    unsafe {
        let request: id = msg_send![action, request];
        let url: id = msg_send![request, URL];
        let absolute: id = msg_send![url, absoluteString];
        let value = text(absolute);
        let supports_download: BOOL =
            msg_send![action, respondsToSelector: sel!(shouldPerformDownload)];
        let download = supports_download == YES && {
            let requested: BOOL = msg_send![action, shouldPerformDownload];
            requested == YES
        };
        let policy = if download {
            if value
                .as_deref()
                .is_some_and(crate::downloads::allowed_download_url)
            {
                2
            } else {
                0
            }
        } else if value.as_deref().is_some_and(crate::navigation::allowed) {
            1
        } else {
            0
        };
        let handler = &*(handler as *const Block<(isize,), ()>);
        handler.call((policy,));
    }
}

extern "C" fn decide_response(_: &Object, _: Sel, _: id, response: id, handler: id) {
    unsafe {
        let can_show: BOOL = msg_send![response, canShowMIMEType];
        let resource: id = msg_send![response, response];
        let is_http: BOOL = msg_send![resource, isKindOfClass: class!(NSHTTPURLResponse)];
        let supports_lookup: BOOL =
            msg_send![resource, respondsToSelector: sel!(valueForHTTPHeaderField:)];
        let disposition = if is_http == YES && supports_lookup == YES {
            let name = string("Content-Disposition");
            let value: id = msg_send![resource, valueForHTTPHeaderField: name];
            let result = text(value);
            let _: () = msg_send![name, release];
            result
        } else {
            None
        };
        let download = can_show == NO || crate::downloads::attachment(disposition.as_deref());
        let policy = if !download {
            1
        } else if Class::get("WKDownload").is_some() {
            2
        } else {
            report_error(
                "Could not download",
                &"Downloads require macOS 11.3 or later.",
            );
            0
        };
        let handler = &*(handler as *const Block<(isize,), ()>);
        handler.call((policy,));
    }
}

extern "C" fn became_download(this: &Object, _: Sel, view: id, _: id, download: id) {
    unsafe {
        let tracker = download_tracker(this);
        (*tracker).start(download as usize, is_private(view));
        let downloads: id = *this.get_ivar("downloads");
        let _: () = msg_send![downloads, addObject: download];
        let _: () = msg_send![download, setDelegate: this as *const Object as id];
    }
}

extern "C" fn download_destination(
    this: &Object,
    _: Sel,
    download: id,
    _: id,
    name: id,
    handler: id,
) {
    unsafe {
        let handler = &*(handler as *const Block<(id,), ()>);
        let retained: id = msg_send![download, retain];
        let _retained_download = RetainedObject(retained);
        let proposed = crate::downloads::suggested_name(text(name).as_deref().unwrap_or(""));
        let tracker = download_tracker(this);
        (*tracker).set_name(download as usize, proposed.clone());
        #[cfg(feature = "ui-test")]
        if std::env::var_os("RUSTCHROME_UI_SELFTEST").is_some() {
            if let Some(directory) = std::env::var_os("RUSTCHROME_DOWNLOAD_TEST_DIR")
                .filter(|_| std::env::var_os("RUSTCHROME_TEST_REAL_PANEL_CANCEL").is_none())
            {
                let count: usize = *this.get_ivar("testSaveResponses");
                let controller = this as *const Object as id;
                (*controller).set_ivar("testSaveResponses", count + 1);
                let path = std::path::PathBuf::from(directory).join(&proposed);
                if let Err(error) = crate::downloads::ensure_new_destination(&path) {
                    eprintln!("Download self-test: invalid destination: {error}");
                    std::process::exit(1);
                }
                let path = string(&path.to_string_lossy());
                let url: id = msg_send![class!(NSURL), fileURLWithPath: path];
                (*tracker).activate(download as usize);
                handler.call((url,));
                let _: () = msg_send![path, release];
                return;
            }
        }
        let panel: id = msg_send![class!(NSSavePanel), savePanel];
        let proposed = string(&proposed);
        let _: () = msg_send![panel, setNameFieldStringValue: proposed];
        let _: () = msg_send![proposed, release];
        let _: () = msg_send![panel, setCanCreateDirectories: YES];
        #[cfg(feature = "ui-test")]
        if std::env::var_os("RUSTCHROME_UI_SELFTEST").is_some()
            && std::env::var_os("RUSTCHROME_TEST_REAL_PANEL_CANCEL").is_some()
        {
            let mode = string("NSModalPanelRunLoopMode");
            let modes: id = msg_send![class!(NSArray), arrayWithObject: mode];
            let controller = this as *const Object as id;
            let _: () = msg_send![controller, performSelector: sel!(cancelTestPanel:)
                withObject: panel afterDelay: 1.0f64 inModes: modes];
            let _: () = msg_send![mode, release];
        }
        loop {
            let result: isize = msg_send![panel, runModal];
            #[cfg(feature = "ui-test")]
            if std::env::var_os("RUSTCHROME_TEST_REAL_PANEL_CANCEL").is_some() {
                let count: usize = *this.get_ivar("testSaveResponses");
                let controller = this as *const Object as id;
                (*controller).set_ivar("testSaveResponses", count + 1);
            }
            let downloads: id = *this.get_ivar("downloads");
            let still_active: BOOL = msg_send![downloads, containsObject: download];
            if still_active == NO {
                handler.call((nil,));
                return;
            }
            if result != 1 {
                if result != 0 {
                    report_error(
                        "Could not choose download destination",
                        &"The save dialog failed.",
                    );
                }
                (*tracker).finish(download as usize, crate::downloads::Status::Cancelled);
                let _: () = msg_send![downloads, removeObject: download];
                handler.call((nil,));
                return;
            }
            let destination: id = msg_send![panel, URL];
            let path: id = msg_send![destination, path];
            let Some(path) = text(path) else {
                report_error(
                    "Could not download",
                    &"The selected destination is invalid.",
                );
                continue;
            };
            match crate::downloads::ensure_new_destination(std::path::Path::new(&path)) {
                Ok(()) => {
                    let filename: id = msg_send![destination, lastPathComponent];
                    if let Some(filename) = text(filename) {
                        (*tracker).set_name(download as usize, filename);
                    }
                    (*tracker).activate(download as usize);
                    handler.call((destination,));
                    return;
                }
                Err(error) => report_error("Could not inspect download destination", &error),
            }
        }
    }
}

#[cfg(feature = "ui-test")]
extern "C" fn cancel_test_panel(_: &Object, _: Sel, panel: id) {
    unsafe {
        let _: () = msg_send![panel, cancel: nil];
    }
}

extern "C" fn download_finished(this: &Object, _: Sel, download: id) {
    unsafe {
        let tracker = download_tracker(this);
        (*tracker).finish(download as usize, crate::downloads::Status::Completed);
        let downloads: id = *this.get_ivar("downloads");
        let _: () = msg_send![downloads, removeObject: download];
        refresh_download_menu(this, sel!(refreshDownloadMenu:), nil);
    }
}

extern "C" fn download_failed(this: &Object, _: Sel, download: id, error: id, _: id) {
    unsafe {
        let description: id = msg_send![error, localizedDescription];
        let domain: id = msg_send![error, domain];
        let code: isize = msg_send![error, code];
        let cancelled = code == -999 && text(domain).as_deref() == Some("NSURLErrorDomain");
        let tracker = download_tracker(this);
        (*tracker).finish(
            download as usize,
            if cancelled {
                crate::downloads::Status::Cancelled
            } else {
                crate::downloads::Status::Failed
            },
        );
        if !cancelled {
            #[cfg(feature = "ui-test")]
            if std::env::var_os("RUSTCHROME_UI_SELFTEST").is_some()
                && std::env::var_os("RUSTCHROME_DOWNLOAD_TEST_DIR").is_some()
            {
                let count: usize = *this.get_ivar("testDownloadFailures");
                let this = this as *const Object as id;
                (*this).set_ivar("testDownloadFailures", count + 1);
                let mode = string("NSModalPanelRunLoopMode");
                let modes: id = msg_send![class!(NSArray), arrayWithObject: mode];
                let _: () = msg_send![this, performSelector: sel!(dismissTestAlert:)
                    withObject: nil afterDelay: 0.5f64 inModes: modes];
                let _: () = msg_send![mode, release];
            }
            report_error(
                "Download failed",
                &text(description).unwrap_or_else(|| "Unknown error".into()),
            );
        }
        let downloads: id = *this.get_ivar("downloads");
        let _: () = msg_send![downloads, removeObject: download];
        refresh_download_menu(this, sel!(refreshDownloadMenu:), nil);
    }
}

#[cfg(feature = "ui-test")]
extern "C" fn dismiss_test_alert(_: &Object, _: Sel, _: id) {
    unsafe {
        let app: id = msg_send![class!(NSApplication), sharedApplication];
        let _: () = msg_send![app, stopModal];
    }
}

extern "C" fn finished(this: &Object, _: Sel, view: id, _: id) {
    unsafe {
        let tabs: id = *this.get_ivar("tabs");
        let count: isize = msg_send![tabs, numberOfTabViewItems];
        for index in 0..count {
            let item: id = msg_send![tabs, tabViewItemAtIndex: index];
            let item_view: id = msg_send![item, view];
            if item_view == view {
                let title: id = msg_send![view, title];
                if let Some(title) = text(title).filter(|title| !title.is_empty()) {
                    let title = title.chars().take(24).collect::<String>();
                    let label = string(&if is_private(view) {
                        format!("Private: {title}")
                    } else {
                        title
                    });
                    let _: () = msg_send![item, setLabel: label];
                    let _: () = msg_send![label, release];
                }
                break;
            }
        }
        refresh_tab_strip(this);
        if active_view(this) == view {
            sync_address(this, view);
        }
        if !is_private(view) {
            if let Some((title, url)) = page_details(view) {
                if let Err(error) = crate::history::record(&crate::history::path(), &title, &url) {
                    report_error("Could not save history", &error);
                }
            }
        }
    }
}

extern "C" fn failed(_: &Object, _: Sel, _: id, _: id, error: id) {
    unsafe {
        let description: id = msg_send![error, localizedDescription];
        eprintln!(
            "RustChrome: navigation failed: {}",
            text(description).unwrap_or_else(|| "unknown error".into())
        );
    }
}

extern "C" fn deny_media(_: &Object, _: Sel, _: id, _: id, _: id, _: isize, handler: id) {
    unsafe {
        let handler = &*(handler as *const Block<(isize,), ()>);
        handler.call((2,));
    }
}

extern "C" fn closed(_: &Object, _: Sel, _: id) {
    unsafe {
        let app: id = msg_send![class!(NSApplication), sharedApplication];
        let _: () = msg_send![app, terminate: nil];
    }
}

unsafe fn layout_tabs(this: &Object) {
    let window: id = *this.get_ivar("window");
    let tabs: id = *this.get_ivar("tabs");
    let scroll: id = *this.get_ivar("tabScroll");
    let toolbar: id = msg_send![window, toolbar];
    if window == nil || tabs == nil || scroll == nil || toolbar == nil {
        return;
    }
    let content: id = msg_send![window, contentView];
    let bounds: NSRect = msg_send![content, bounds];
    let integrated = bounds.size.width >= INTEGRATED_TABS_MIN_WIDTH;
    let state: *mut c_void = *this.get_ivar("tabLayoutState");
    let state = state.cast::<std::cell::Cell<u8>>();
    if state.is_null() || (*state).get() & 2 != 0 {
        return;
    }
    let previous = (*state).get() & 1;
    (*state).set(u8::from(integrated) | 2);
    if integrated != (previous != 0) {
        if integrated {
            let _: () = msg_send![scroll, removeFromSuperview];
            let _: () = msg_send![scroll, setFrame:
                NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(200.0, 36.0))];
            let identifier = string("tabs");
            let _: () =
                msg_send![toolbar, insertItemWithItemIdentifier: identifier atIndex: 3usize];
            let _: () = msg_send![identifier, release];
        } else {
            let items: id = msg_send![toolbar, items];
            let count: usize = msg_send![items, count];
            for index in 0..count {
                let item: id = msg_send![items, objectAtIndex: index];
                let identifier: id = msg_send![item, itemIdentifier];
                if text(identifier).as_deref() == Some("tabs") {
                    let _: () = msg_send![toolbar, removeItemAtIndex: index];
                    break;
                }
            }
            let _: () = msg_send![content, addSubview: scroll];
        }
    }
    if !integrated {
        let _: () = msg_send![scroll, setFrame: NSRect::new(
            NSPoint::new(0.0, bounds.size.height - 36.0),
            NSSize::new(bounds.size.width, 36.0))];
        let _: () = msg_send![scroll, setAutoresizingMask: 10usize];
    }
    let top = if integrated { 24.0 } else { 60.0 };
    let _: () = msg_send![tabs, setFrame: NSRect::new(
        NSPoint::new(0.0, 24.0), NSSize::new(bounds.size.width, bounds.size.height - top))];
    refresh_tab_strip(this);
    let selected: id = msg_send![tabs, selectedTabViewItem];
    let index: isize = msg_send![tabs, indexOfTabViewItem: selected];
    if index >= 0 {
        let strip: id = *this.get_ivar("tabStrip");
        let _: BOOL = msg_send![strip, scrollRectToVisible:
            NSRect::new(NSPoint::new(index as f64 * 190.0, 0.0), NSSize::new(188.0, 36.0))];
    }
    (*state).set(u8::from(integrated));
}

extern "C" fn window_resized(this: &Object, _: Sel, _: id) {
    unsafe { layout_tabs(this) }
}

extern "C" fn update_resources(this: &Object, _: Sel, _: id) {
    unsafe {
        let monitor: *mut c_void = *this.get_ivar("resourceMonitor");
        let label: id = *this.get_ivar("resourceLabel");
        let monitor = &mut *monitor.cast::<crate::resources::Monitor>();
        let message = match monitor.update() {
            Ok((cpu, memory)) => {
                let cpu = cpu
                    .map(|value| format!("{value:.1}%"))
                    .unwrap_or_else(|| "sampling".to_owned());
                format!(
                    "CPU {cpu}    Memory {:.1} MiB    GPU unavailable",
                    memory as f64 / 1_048_576.0
                )
            }
            Err(error) => {
                eprintln!("RustChrome: resource sample failed: {error}");
                "CPU unavailable    Memory unavailable    GPU unavailable".to_owned()
            }
        };
        let value = string(&message);
        let _: () = msg_send![label, setStringValue: value];
        let _: () = msg_send![value, release];
    }
}

fn controller_class() -> &'static Class {
    static REGISTER: Once = Once::new();
    REGISTER.call_once(|| unsafe {
        let mut decl = ClassDecl::new("RustChromeMacController", class!(NSObject))
            .expect("RustChrome controller class already exists");
        decl.add_ivar::<id>("tabs");
        decl.add_ivar::<id>("window");
        decl.add_ivar::<id>("address");
        decl.add_ivar::<id>("bookmarksMenu");
        decl.add_ivar::<id>("historyMenu");
        decl.add_ivar::<id>("downloads");
        decl.add_ivar::<id>("downloadsMenu");
        decl.add_ivar::<*mut c_void>("downloadTracker");
        decl.add_ivar::<id>("modeLabel");
        decl.add_ivar::<id>("tabStrip");
        decl.add_ivar::<id>("tabScroll");
        decl.add_ivar::<*mut c_void>("tabLayoutState");
        decl.add_ivar::<id>("resourceLabel");
        decl.add_ivar::<*mut c_void>("resourceMonitor");
        #[cfg(feature = "ui-test")]
        decl.add_ivar::<usize>("testDownloadFailures");
        #[cfg(feature = "ui-test")]
        decl.add_ivar::<usize>("testSaveResponses");
        decl.add_method(sel!(newTab:), new_tab as extern "C" fn(&Object, Sel, id));
        decl.add_method(
            sel!(newPrivateTab:),
            new_private_tab as extern "C" fn(&Object, Sel, id),
        );
        decl.add_method(
            sel!(newNormalTab:),
            new_normal_tab as extern "C" fn(&Object, Sel, id),
        );
        decl.add_method(sel!(closeTab:), close_tab as extern "C" fn(&Object, Sel, id));
        decl.add_method(
            sel!(closeTabAtIndex:),
            close_tab_at_index as extern "C" fn(&Object, Sel, id),
        );
        decl.add_method(
            sel!(selectTabAtIndex:),
            select_tab_at_index as extern "C" fn(&Object, Sel, id),
        );
        decl.add_method(
            sel!(updateResources:),
            update_resources as extern "C" fn(&Object, Sel, id),
        );
        decl.add_method(sel!(nextTab:), next_tab as extern "C" fn(&Object, Sel, id));
        decl.add_method(
            sel!(previousTab:),
            previous_tab as extern "C" fn(&Object, Sel, id),
        );
        decl.add_method(
            sel!(tabView:didSelectTabViewItem:),
            selected_tab as extern "C" fn(&Object, Sel, id, id),
        );
        decl.add_method(sel!(go:), go as extern "C" fn(&Object, Sel, id));
        decl.add_method(sel!(back:), back as extern "C" fn(&Object, Sel, id));
        decl.add_method(sel!(forward:), forward as extern "C" fn(&Object, Sel, id));
        decl.add_method(sel!(reload:), reload as extern "C" fn(&Object, Sel, id));
        decl.add_method(
            sel!(saveBookmark:),
            save_bookmark as extern "C" fn(&Object, Sel, id),
        );
        decl.add_method(
            sel!(openSaved:),
            open_saved as extern "C" fn(&Object, Sel, id),
        );
        decl.add_method(
            sel!(clearHistory:),
            clear_history as extern "C" fn(&Object, Sel, id),
        );
        decl.add_method(
            sel!(menuNeedsUpdate:),
            update_menu as extern "C" fn(&Object, Sel, id),
        );
        decl.add_method(
            sel!(refreshDownloadMenu:),
            refresh_download_menu as extern "C" fn(&Object, Sel, id),
        );
        decl.add_method(
            sel!(cancelDownload:),
            cancel_download as extern "C" fn(&Object, Sel, id),
        );
        decl.add_method(
            sel!(toolbarDefaultItemIdentifiers:),
            toolbar_identifiers as extern "C" fn(&Object, Sel, id) -> id,
        );
        decl.add_method(
            sel!(toolbarAllowedItemIdentifiers:),
            toolbar_identifiers as extern "C" fn(&Object, Sel, id) -> id,
        );
        decl.add_method(
            sel!(toolbar:itemForItemIdentifier:willBeInsertedIntoToolbar:),
            toolbar_item as extern "C" fn(&Object, Sel, id, id, BOOL) -> id,
        );
        decl.add_method(
            sel!(webView:decidePolicyForNavigationAction:decisionHandler:),
            decide_navigation as extern "C" fn(&Object, Sel, id, id, id),
        );
        decl.add_method(
            sel!(webView:decidePolicyForNavigationResponse:decisionHandler:),
            decide_response as extern "C" fn(&Object, Sel, id, id, id),
        );
        decl.add_method(
            sel!(webView:navigationAction:didBecomeDownload:),
            became_download as extern "C" fn(&Object, Sel, id, id, id),
        );
        decl.add_method(
            sel!(webView:navigationResponse:didBecomeDownload:),
            became_download as extern "C" fn(&Object, Sel, id, id, id),
        );
        decl.add_method(
            sel!(download:decideDestinationUsingResponse:suggestedFilename:completionHandler:),
            download_destination as extern "C" fn(&Object, Sel, id, id, id, id),
        );
        decl.add_method(
            sel!(downloadDidFinish:),
            download_finished as extern "C" fn(&Object, Sel, id),
        );
        decl.add_method(
            sel!(download:didFailWithError:resumeData:),
            download_failed as extern "C" fn(&Object, Sel, id, id, id),
        );
        decl.add_method(
            sel!(webView:didFinishNavigation:),
            finished as extern "C" fn(&Object, Sel, id, id),
        );
        decl.add_method(
            sel!(webView:didFailNavigation:withError:),
            failed as extern "C" fn(&Object, Sel, id, id, id),
        );
        decl.add_method(
            sel!(webView:didFailProvisionalNavigation:withError:),
            failed as extern "C" fn(&Object, Sel, id, id, id),
        );
        decl.add_method(
            sel!(webView:requestMediaCapturePermissionForOrigin:initiatedByFrame:type:decisionHandler:),
            deny_media as extern "C" fn(&Object, Sel, id, id, id, isize, id),
        );
        decl.add_method(
            sel!(windowWillClose:),
            closed as extern "C" fn(&Object, Sel, id),
        );
        decl.add_method(
            sel!(windowDidResize:),
            window_resized as extern "C" fn(&Object, Sel, id),
        );
        #[cfg(feature = "ui-test")]
        decl.add_method(
            sel!(runUiSelfTest:),
            run_ui_self_test as extern "C" fn(&Object, Sel, id),
        );
        #[cfg(feature = "ui-test")]
        decl.add_method(
            sel!(dismissTestAlert:),
            dismiss_test_alert as extern "C" fn(&Object, Sel, id),
        );
        #[cfg(feature = "ui-test")]
        decl.add_method(
            sel!(cancelTestPanel:),
            cancel_test_panel as extern "C" fn(&Object, Sel, id),
        );
        decl.register();
    });
    Class::get("RustChromeMacController").expect("controller registration failed")
}

extern "C" fn toolbar_identifiers(_: &Object, selector: Sel, _: id) -> id {
    unsafe {
        let items: id = msg_send![class!(NSMutableArray), array];
        for name in [
            "back", "forward", "reload", "address", "mode", "new", "close",
        ] {
            let identifier = string(name);
            let _: () = msg_send![items, addObject: identifier];
            let _: () = msg_send![identifier, release];
            if selector == sel!(toolbarAllowedItemIdentifiers:) {
                let identifier = string("tabs");
                let _: () = msg_send![items, addObject: identifier];
                let _: () = msg_send![identifier, release];
            }
        }
        items
    }
}

extern "C" fn toolbar_item(this: &Object, _: Sel, _: id, identifier: id, _: BOOL) -> id {
    unsafe {
        let name = text(identifier).unwrap_or_default();
        let (label, symbol, action) = match name.as_str() {
            "back" => ("Back", "chevron.backward", sel!(back:)),
            "forward" => ("Forward", "chevron.forward", sel!(forward:)),
            "reload" => ("Reload", "arrow.clockwise", sel!(reload:)),
            "new" => ("New Tab", "plus", sel!(newTab:)),
            "close" => ("Close Tab", "xmark", sel!(closeTab:)),
            "address" => ("Address and Search", "", sel!(noAction:)),
            "mode" => ("Browsing Mode", "", sel!(noAction:)),
            "tabs" => ("Tabs", "", sel!(noAction:)),
            _ => return nil,
        };
        let item: id = msg_send![class!(NSToolbarItem), alloc];
        let item: id = msg_send![item, initWithItemIdentifier: identifier];
        let label_text = string(label);
        let _: () = msg_send![item, setLabel: label_text];
        let _: () = msg_send![item, setPaletteLabel: label_text];
        let _: () = msg_send![item, setToolTip: label_text];
        if name == "tabs" {
            let scroll: id = *this.get_ivar("tabScroll");
            let _: () = msg_send![scroll, setAutoresizingMask: 18usize];
            let _: () = msg_send![item, setView: scroll];
            let _: () = msg_send![item, setVisibilityPriority: 1000isize];
            let _: () = msg_send![item, setMinSize: NSSize::new(190.0, 36.0)];
            let _: () = msg_send![item, setMaxSize: NSSize::new(360.0, 36.0)];
        } else if name == "address" {
            let _: () = msg_send![item, setVisibilityPriority: 1000isize];
            let field: id = *this.get_ivar("address");
            let _: () = msg_send![item, setView: field];
            let _: () = msg_send![item, setMinSize: NSSize::new(150.0, 28.0)];
            let _: () = msg_send![item, setMaxSize: NSSize::new(360.0, 28.0)];
        } else if name == "mode" {
            let _: () = msg_send![item, setVisibilityPriority: 1000isize];
            let mode: id = *this.get_ivar("modeLabel");
            let _: () = msg_send![item, setView: mode];
            let _: () = msg_send![item, setMinSize: NSSize::new(55.0, 24.0)];
            let _: () = msg_send![item, setMaxSize: NSSize::new(65.0, 24.0)];
        } else {
            let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(38.0, 28.0));
            let button: id = msg_send![class!(NSButton), alloc];
            let button: id = msg_send![button, initWithFrame: frame];
            let _: () = msg_send![button, setTitle: label_text];
            let _: () = msg_send![button, setToolTip: label_text];
            let _: () = msg_send![button, setAccessibilityLabel: label_text];
            let _: () = msg_send![button, setBordered: NO];
            let tint: id = msg_send![class!(NSColor), labelColor];
            let _: () = msg_send![button, setContentTintColor: tint];
            let _: () = msg_send![button, setTarget: this as *const Object as id];
            let _: () = msg_send![button, setAction: action];
            let empty = string("");
            let menu_item: id = msg_send![class!(NSMenuItem), alloc];
            let menu_item: id = msg_send![menu_item, initWithTitle: label_text
                action: action keyEquivalent: empty];
            let _: () = msg_send![menu_item, setTarget: this as *const Object as id];
            let _: () = msg_send![item, setMenuFormRepresentation: menu_item];
            let _: () = msg_send![menu_item, release];
            let _: () = msg_send![empty, release];
            let mut width = 72.0;
            let supports_symbols: BOOL = msg_send![class!(NSImage), respondsToSelector:
                sel!(imageWithSystemSymbolName:accessibilityDescription:)];
            if supports_symbols == YES {
                let symbol = string(symbol);
                let image: id = msg_send![class!(NSImage), imageWithSystemSymbolName: symbol
                    accessibilityDescription: label_text];
                let _: () = msg_send![symbol, release];
                if image != nil {
                    let _: () = msg_send![button, setImage: image];
                    let _: () = msg_send![button, setImagePosition: 1isize];
                    width = 38.0;
                }
            }
            let _: () = msg_send![button, setFrameSize: NSSize::new(width, 28.0)];
            let _: () = msg_send![item, setView: button];
            let _: () = msg_send![item, setMinSize: NSSize::new(width, 28.0)];
            let _: () = msg_send![item, setMaxSize: NSSize::new(width, 28.0)];
            let _: () = msg_send![button, release];
        }
        let _: () = msg_send![label_text, release];
        msg_send![item, autorelease]
    }
}

unsafe fn install_toolbar(window: id, controller: id) {
    let identifier = string("RustChromeMainToolbar");
    let toolbar: id = msg_send![class!(NSToolbar), alloc];
    let toolbar: id = msg_send![toolbar, initWithIdentifier: identifier];
    let _: () = msg_send![identifier, release];
    let _: () = msg_send![toolbar, setAllowsUserCustomization: NO];
    let _: () = msg_send![toolbar, setAutosavesConfiguration: NO];
    let _: () = msg_send![toolbar, setDisplayMode: 2isize];
    let _: () = msg_send![toolbar, setDelegate: controller];
    let _: () = msg_send![window, setToolbar: toolbar];
    let supports_style: BOOL = msg_send![window, respondsToSelector: sel!(setToolbarStyle:)];
    if supports_style == YES {
        let _: () = msg_send![window, setToolbarStyle: 3isize];
        let _: () = msg_send![window, setTitleVisibility: 1isize];
    }
    let _: () = msg_send![toolbar, release];
}

unsafe fn menu_item(menu: id, title: &str, key: &str, modifiers: usize, action: Sel, target: id) {
    let name = string(title);
    let equivalent = string(key);
    let item: id = msg_send![class!(NSMenuItem), alloc];
    let item: id = msg_send![item, initWithTitle: name action: action keyEquivalent: equivalent];
    let _: () = msg_send![name, release];
    let _: () = msg_send![equivalent, release];
    let _: () = msg_send![item, setKeyEquivalentModifierMask: modifiers];
    let _: () = msg_send![item, setTarget: target];
    let _: () = msg_send![menu, addItem: item];
    let _: () = msg_send![item, release];
}

unsafe fn add_menu(bar: id, title: &str) -> id {
    let name = string(title);
    let item: id = msg_send![class!(NSMenuItem), new];
    let menu: id = msg_send![class!(NSMenu), alloc];
    let menu: id = msg_send![menu, initWithTitle: name];
    let _: () = msg_send![item, setTitle: name];
    let _: () = msg_send![name, release];
    let _: () = msg_send![menu, setAutoenablesItems: NO];
    let _: () = msg_send![item, setSubmenu: menu];
    let _: () = msg_send![bar, addItem: item];
    let _: () = msg_send![item, release];
    let _: () = msg_send![menu, release];
    menu
}

unsafe fn install_menus(app: id, controller: id, address: id) {
    const COMMAND: usize = 1 << 20;
    const SHIFT: usize = 1 << 17;
    let bar: id = msg_send![class!(NSMenu), new];
    let application = add_menu(bar, "RustChrome");
    menu_item(
        application,
        "Quit RustChrome",
        "q",
        COMMAND,
        sel!(terminate:),
        app,
    );
    let edit = add_menu(bar, "Edit");
    menu_item(edit, "Cut", "x", COMMAND, sel!(cut:), nil);
    menu_item(edit, "Copy", "c", COMMAND, sel!(copy:), nil);
    menu_item(edit, "Paste", "v", COMMAND, sel!(paste:), nil);
    menu_item(edit, "Select All", "a", COMMAND, sel!(selectAll:), nil);
    let navigation = add_menu(bar, "Navigate");
    menu_item(
        navigation,
        "Address",
        "l",
        COMMAND,
        sel!(selectText:),
        address,
    );
    menu_item(
        navigation,
        "Back",
        "B",
        COMMAND | SHIFT,
        sel!(back:),
        controller,
    );
    menu_item(
        navigation,
        "Forward",
        "F",
        COMMAND | SHIFT,
        sel!(forward:),
        controller,
    );
    menu_item(
        navigation,
        "Reload",
        "r",
        COMMAND,
        sel!(reload:),
        controller,
    );
    let tabs = add_menu(bar, "Tabs");
    menu_item(tabs, "New Tab", "t", COMMAND, sel!(newTab:), controller);
    menu_item(
        tabs,
        "New Private Tab",
        "I",
        COMMAND | SHIFT,
        sel!(newPrivateTab:),
        controller,
    );
    menu_item(
        tabs,
        "New Normal Tab",
        "O",
        COMMAND | SHIFT,
        sel!(newNormalTab:),
        controller,
    );
    menu_item(tabs, "Close Tab", "w", COMMAND, sel!(closeTab:), controller);
    menu_item(
        tabs,
        "Previous Tab",
        "P",
        COMMAND | SHIFT,
        sel!(previousTab:),
        controller,
    );
    menu_item(
        tabs,
        "Next Tab",
        "N",
        COMMAND | SHIFT,
        sel!(nextTab:),
        controller,
    );
    let bookmarks = add_menu(bar, "Bookmarks");
    let history = add_menu(bar, "History");
    let downloads = add_menu(bar, "Downloads");
    (*controller).set_ivar("bookmarksMenu", bookmarks);
    (*controller).set_ivar("historyMenu", history);
    (*controller).set_ivar("downloadsMenu", downloads);
    menu_item(
        bookmarks,
        "Save Current Page",
        "d",
        COMMAND,
        sel!(saveBookmark:),
        controller,
    );
    empty_menu_item(history, "No history");
    let _: () = msg_send![bookmarks, setDelegate: controller];
    let _: () = msg_send![history, setDelegate: controller];
    let _: () = msg_send![downloads, setDelegate: controller];
    empty_menu_item(downloads, "No downloads");
    let _: () = msg_send![app, setMainMenu: bar];
    let _: () = msg_send![bar, release];
}

#[cfg(feature = "ui-test")]
extern "C" fn run_ui_self_test(this: &Object, _: Sel, _: id) {
    unsafe {
        let app: id = msg_send![class!(NSApplication), sharedApplication];
        let window: id = *this.get_ivar("window");
        let result = ui_self_test(app, this as *const Object as id, window);
        match result {
            Ok(()) => std::process::exit(0),
            Err(error) => {
                eprintln!("RustChrome UI self-test: {error}");
                std::process::exit(1);
            }
        }
    }
}

#[cfg(feature = "ui-test")]
unsafe fn ui_self_test(app: id, controller: id, window: id) -> Result<(), String> {
    let tabs: id = *(*controller).get_ivar("tabs");
    let first = active_view(&*controller);
    if first == nil || is_private(first) {
        return Err("initial tab must have persistent normal storage".into());
    }
    let toolbar: id = msg_send![window, toolbar];
    if toolbar == nil {
        return Err("native toolbar is missing".into());
    }
    unsafe fn check_layout(controller: id, window: id, integrated: bool) -> Result<(), String> {
        let toolbar: id = msg_send![window, toolbar];
        let items: id = msg_send![toolbar, visibleItems];
        let count: usize = msg_send![items, count];
        let scroll: id = *(*controller).get_ivar("tabScroll");
        let address: id = *(*controller).get_ivar("address");
        let mut tab_item_visible = false;
        let mut address_visible = false;
        for index in 0..count {
            let item: id = msg_send![items, objectAtIndex: index];
            let identifier: id = msg_send![item, itemIdentifier];
            let view: id = msg_send![item, view];
            match text(identifier).as_deref() {
                Some("tabs") => tab_item_visible = view == scroll,
                Some("address") => address_visible = view == address,
                _ => {}
            }
        }
        let content: id = msg_send![window, contentView];
        let parent: id = msg_send![scroll, superview];
        let tabs: id = *(*controller).get_ivar("tabs");
        let bounds: NSRect = msg_send![content, bounds];
        let web_frame: NSRect = msg_send![tabs, frame];
        if !address_visible
            || tab_item_visible != integrated
            || (parent == content) == integrated
            || (web_frame.size.height - (bounds.size.height - if integrated { 24.0 } else { 60.0 }))
                .abs()
                > 1.0
        {
            return Err(format!("invalid adaptive layout: integrated={integrated}, visible={tab_item_visible}, address={address_visible}, parent_is_content={}, web height={}", parent == content, web_frame.size.height));
        }
        if integrated {
            let tab_bounds: NSRect = msg_send![scroll, bounds];
            let address_bounds: NSRect = msg_send![address, bounds];
            let tab_rect: NSRect = msg_send![scroll, convertRect: tab_bounds toView: nil];
            let address_rect: NSRect = msg_send![address, convertRect: address_bounds toView: nil];
            if tab_rect.origin.x + tab_rect.size.width > address_rect.origin.x + 1.0
                || (tab_rect.origin.y - address_rect.origin.y).abs() > 15.0
                || tab_rect.size.width < 188.0
            {
                return Err("tabs and address are not accessible side by side".into());
            }
        }
        Ok(())
    }
    check_layout(controller, window, true)?;
    let _: () = msg_send![window, setContentSize: NSSize::new(850.0, 690.0)];
    let _: () = msg_send![window, displayIfNeeded];
    check_layout(controller, window, true)?;
    let _: () = msg_send![window, setContentSize: NSSize::new(849.0, 690.0)];
    let _: () = msg_send![window, displayIfNeeded];
    check_layout(controller, window, false)?;
    let _: () = msg_send![window, setContentSize: NSSize::new(1000.0, 690.0)];
    let _: () = msg_send![window, displayIfNeeded];
    check_layout(controller, window, true)?;
    let items: id = msg_send![toolbar, items];
    let count: usize = msg_send![items, count];
    let mut new_button = nil;
    let mut close_button = nil;
    let mut address_present = false;
    for index in 0..count {
        let item: id = msg_send![items, objectAtIndex: index];
        let identifier: id = msg_send![item, itemIdentifier];
        let view: id = msg_send![item, view];
        let name = text(identifier);
        let expected = match name.as_deref() {
            Some("back") => Some(sel!(back:)),
            Some("forward") => Some(sel!(forward:)),
            Some("reload") => Some(sel!(reload:)),
            Some("new") => Some(sel!(newTab:)),
            Some("close") => Some(sel!(closeTab:)),
            _ => None,
        };
        if let Some(expected) = expected {
            let actual: Sel = msg_send![view, action];
            let target: id = msg_send![view, target];
            let overflow: id = msg_send![item, menuFormRepresentation];
            let overflow_action: Sel = msg_send![overflow, action];
            let overflow_target: id = msg_send![overflow, target];
            if actual != expected
                || target != controller
                || overflow_action != expected
                || overflow_target != controller
            {
                return Err(format!("toolbar action is not connected: {name:?}"));
            }
        }
        match name.as_deref() {
            Some("new") => new_button = view,
            Some("close") => close_button = view,
            Some("address") => address_present = view == *(*controller).get_ivar::<id>("address"),
            _ => {}
        }
    }
    if new_button == nil || close_button == nil || !address_present {
        return Err("native toolbar is missing browser controls".into());
    }
    let label: id = msg_send![new_button, accessibilityLabel];
    if text(label).as_deref() != Some("New Tab") {
        return Err("new-tab toolbar button is not accessibility-labelled".into());
    }
    let _: () = msg_send![new_button, performClick: nil];
    let count: isize = msg_send![tabs, numberOfTabViewItems];
    if count != 2 || active_view(&*controller) == first {
        return Err("new-tab toolbar button did not create a tab".into());
    }
    let _: () = msg_send![close_button, performClick: nil];
    let count: isize = msg_send![tabs, numberOfTabViewItems];
    if count != 1 || active_view(&*controller) != first {
        return Err("close-tab toolbar button did not close the tab".into());
    }
    add_tab(&*controller, "about:blank", false).map_err(str::to_string)?;
    let second_tab = active_view(&*controller);
    add_tab(&*controller, "about:blank", false).map_err(str::to_string)?;
    let third_tab = active_view(&*controller);
    let strip: id = *(*controller).get_ivar("tabStrip");
    let controls: id = msg_send![strip, subviews];
    let control_count: usize = msg_send![controls, count];
    if control_count != 6 {
        return Err("tab strip does not expose a select and close button for each tab".into());
    }
    let close_first: id = msg_send![controls, objectAtIndex: 1usize];
    let accessible: id = msg_send![close_first, accessibilityLabel];
    if !text(accessible).is_some_and(|label| label.starts_with("Close tab:")) {
        return Err("per-tab close button is not accessibility-labelled".into());
    }
    let _: id = msg_send![close_first, retain];
    let _: () = msg_send![close_first, performClick: nil];
    let count: isize = msg_send![tabs, numberOfTabViewItems];
    if count != 2 || active_view(&*controller) != third_tab {
        return Err("closing an inactive tab changed the selected tab".into());
    }
    close_tab_at_index(&*controller, sel!(closeTabAtIndex:), close_first);
    let _: () = msg_send![close_first, release];
    let count: isize = msg_send![tabs, numberOfTabViewItems];
    if count != 2 || active_view(&*controller) != third_tab {
        return Err("a stale close control closed the wrong tab".into());
    }
    let controls: id = msg_send![strip, subviews];
    let select_first: id = msg_send![controls, objectAtIndex: 0usize];
    let _: () = msg_send![select_first, performClick: nil];
    if active_view(&*controller) != second_tab {
        return Err("tab strip selected the wrong tab after closing another".into());
    }
    let controls: id = msg_send![strip, subviews];
    let close_first: id = msg_send![controls, objectAtIndex: 1usize];
    let _: () = msg_send![close_first, performClick: nil];
    let count: isize = msg_send![tabs, numberOfTabViewItems];
    if count != 1 || active_view(&*controller) != third_tab {
        return Err("closing the active tab did not preserve the remaining tab".into());
    }
    let first = third_tab;
    for _ in 0..7 {
        add_tab(&*controller, "about:blank", false).map_err(str::to_string)?;
    }
    let scroll: id = *(*controller).get_ivar("tabScroll");
    let clip: id = msg_send![scroll, contentView];
    let visible: NSRect = msg_send![clip, bounds];
    let frame: NSRect = msg_send![strip, frame];
    if frame.size.width <= visible.size.width || visible.origin.x <= 0.0 {
        return Err("new tabs did not scroll into view".into());
    }
    let controls: id = msg_send![strip, subviews];
    let close: id = msg_send![controls, lastObject];
    let close_frame: NSRect = msg_send![close, frame];
    if close_frame.origin.x < visible.origin.x
        || close_frame.origin.x + close_frame.size.width
            > visible.origin.x + visible.size.width + 1.0
    {
        return Err("selected tab's close button is not visible".into());
    }
    while {
        let count: isize = msg_send![tabs, numberOfTabViewItems];
        count > 1
    } {
        let controls: id = msg_send![strip, subviews];
        let close_last: id = msg_send![controls, lastObject];
        let _: () = msg_send![close_last, performClick: nil];
    }
    if active_view(&*controller) != first {
        return Err("closing extra tabs lost the original tab".into());
    }
    add_tab(&*controller, "about:blank", false).map_err(str::to_string)?;
    let active_before_resize = active_view(&*controller);
    let _: () = msg_send![window, setContentSize: NSSize::new(500.0, 350.0)];
    let _: () = msg_send![window, displayIfNeeded];
    check_layout(controller, window, false)?;
    let controls: id = msg_send![strip, subviews];
    let close_inactive: id = msg_send![controls, objectAtIndex: 1usize];
    let _: () = msg_send![close_inactive, performClick: nil];
    let count: isize = msg_send![tabs, numberOfTabViewItems];
    if count != 1 || active_view(&*controller) != active_before_resize {
        return Err("closing an inactive tab after resizing changed the selected tab".into());
    }
    let first = active_before_resize;
    let tab_frame: NSRect = msg_send![tabs, frame];
    let content: id = msg_send![window, contentView];
    let bounds: NSRect = msg_send![content, bounds];
    if (tab_frame.size.width - bounds.size.width).abs() > 1.0
        || (tab_frame.size.height - (bounds.size.height - 60.0)).abs() > 1.0
    {
        return Err("tab view did not resize with the window".into());
    }
    let visible: id = msg_send![toolbar, visibleItems];
    let visible_count: usize = msg_send![visible, count];
    let mut address_visible = false;
    let mut mode_visible = false;
    let mut visible_names = Vec::new();
    for index in 0..visible_count {
        let item: id = msg_send![visible, objectAtIndex: index];
        let identifier: id = msg_send![item, itemIdentifier];
        let name = text(identifier);
        match name.as_deref() {
            Some("address") => address_visible = true,
            Some("mode") => mode_visible = true,
            _ => {}
        }
        visible_names.push(name);
    }
    if !address_visible || !mode_visible {
        return Err(format!(
            "address or browsing mode is hidden at minimum window width: {visible_names:?}"
        ));
    }
    let label: id = *(*controller).get_ivar("resourceLabel");
    let value: id = msg_send![label, stringValue];
    let status = text(value).ok_or("resource panel missing")?;
    if !status.contains("Memory") || !status.contains("GPU unavailable") {
        return Err("resource panel does not explain available and unavailable metrics".into());
    }
    std::thread::sleep(std::time::Duration::from_millis(100));
    let _: () = msg_send![controller, updateResources: nil];
    let value: id = msg_send![label, stringValue];
    let status = text(value).ok_or("resource panel missing")?;
    if !status.contains("CPU ") || !status.contains('%') || !status.contains("MiB") {
        return Err("resource panel did not update CPU and memory".into());
    }
    let status_frame: NSRect = msg_send![label, frame];
    let cell: id = msg_send![label, cell];
    let single_line: BOOL = msg_send![cell, usesSingleLineMode];
    let tooltip: id = msg_send![label, toolTip];
    let explanation = text(tooltip).ok_or("resource scope explanation missing")?;
    if single_line == NO
        || status_frame.size.height > 18.0
        || status_frame.size.width < bounds.size.width - 21.0
        || !explanation.contains("excludes WebKit")
    {
        return Err("resource panel must remain one line with accessible scope".into());
    }
    let _: () = msg_send![window, setContentSize: NSSize::new(1000.0, 690.0)];
    let _: () = msg_send![window, displayIfNeeded];
    check_layout(controller, window, true)?;

    unsafe fn press(app: id, window: id, key: &str, modifiers: usize) -> Result<(), String> {
        let value = string(key);
        let window_number: isize = msg_send![window, windowNumber];
        let event: id = msg_send![class!(NSEvent), keyEventWithType: 10usize
            location: NSPoint::new(0.0, 0.0) modifierFlags: modifiers timestamp: 0.0f64
            windowNumber: window_number context: nil characters: value
            charactersIgnoringModifiers: value isARepeat: NO keyCode: 0u16];
        let menu: id = msg_send![app, mainMenu];
        let handled: BOOL = msg_send![menu, performKeyEquivalent: event];
        let _: () = msg_send![value, release];
        if handled == NO {
            return Err(format!("keyboard shortcut was not handled: {key}"));
        }
        Ok(())
    }

    unsafe fn wait_for_url(view: id, expected: &str) -> Result<(), String> {
        let run_loop: id = msg_send![class!(NSRunLoop), currentRunLoop];
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while std::time::Instant::now() < deadline {
            let until: id = msg_send![class!(NSDate), dateWithTimeIntervalSinceNow: 0.05f64];
            let _: () = msg_send![run_loop, runUntilDate: until];
            let url: id = msg_send![view, URL];
            if url != nil {
                let absolute: id = msg_send![url, absoluteString];
                let loading: BOOL = msg_send![view, isLoading];
                if loading == NO && text(absolute).as_deref() == Some(expected) {
                    return Ok(());
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let url: id = msg_send![view, URL];
        let actual = if url == nil {
            None
        } else {
            let absolute: id = msg_send![url, absoluteString];
            text(absolute)
        };
        let loading: BOOL = msg_send![view, isLoading];
        Err(format!(
            "navigation did not finish: {expected}; URL={actual:?}, loading={loading}"
        ))
    }

    unsafe fn wait_for_title(view: id, expected: &str) -> Result<(), String> {
        let run_loop: id = msg_send![class!(NSRunLoop), currentRunLoop];
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while std::time::Instant::now() < deadline {
            let title: id = msg_send![view, title];
            if text(title).as_deref() == Some(expected) {
                return Ok(());
            }
            let until: id = msg_send![class!(NSDate), dateWithTimeIntervalSinceNow: 0.05f64];
            let _: () = msg_send![run_loop, runUntilDate: until];
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        Err(format!("page title did not become {expected}"))
    }

    const COMMAND: usize = 1 << 20;
    const SHIFT: usize = 1 << 17;
    let start = std::env::var("RUSTCHROME_START_URL")
        .map_err(|_| "RUSTCHROME_START_URL must point to a local test server".to_string())?;
    let mut url = url::Url::parse(&start).map_err(|error| error.to_string())?;
    url.set_query(Some("tab=first"));
    let first_url = url.to_string();
    url.set_query(Some("tab=first-again"));
    let first_again = url.to_string();
    url.set_query(Some("tab=second"));
    let second_url = url.to_string();
    if std::env::var_os("RUSTCHROME_VERIFY_EXISTING").is_some() {
        let bookmarks = crate::bookmarks::load(&rc_core::store::bookmarks_path())
            .map_err(|error| error.to_string())?;
        let history =
            crate::history::load(&crate::history::path()).map_err(|error| error.to_string())?;
        if !bookmarks.iter().any(|entry| entry.url == first_again)
            || !history.iter().any(|entry| entry.url == first_url)
        {
            return Err("saved bookmarks or history did not survive restart".into());
        }
    }
    navigate(first, &first_url);
    wait_for_url(first, &first_url)?;
    navigate(first, &first_again);
    wait_for_url(first, &first_again)?;
    press(app, window, "d", COMMAND)?;
    let bookmarks = crate::bookmarks::load(&rc_core::store::bookmarks_path())
        .map_err(|error| error.to_string())?;
    if !bookmarks.iter().any(|entry| entry.url == first_again) {
        return Err("bookmark shortcut did not save the current page".into());
    }
    let bookmarks_menu: id = *(*controller).get_ivar("bookmarksMenu");
    let bookmarks_delegate: id = msg_send![bookmarks_menu, delegate];
    let _: () = msg_send![bookmarks_delegate, menuNeedsUpdate: bookmarks_menu];
    let count: isize = msg_send![bookmarks_menu, numberOfItems];
    if count < 3 {
        return Err("bookmarks menu did not refresh its saved entries".into());
    }
    let bookmark_item: id = msg_send![bookmarks_menu, itemAtIndex: 2isize];
    let bookmark_url: id = msg_send![bookmark_item, representedObject];
    if text(bookmark_url).as_deref() != Some(first_again.as_str()) {
        return Err("saved bookmark is absent from the bookmarks menu".into());
    }
    navigate(first, &first_url);
    wait_for_url(first, &first_url)?;
    let _: () = msg_send![bookmarks_menu, performActionForItemAtIndex: 2isize];
    wait_for_url(first, &first_again)?;
    press(app, window, "t", COMMAND)?;
    let count: isize = msg_send![tabs, numberOfTabViewItems];
    let second = active_view(&*controller);
    if count != 2 || second == nil || first == second {
        return Err("new tab did not create an independent WKWebView".into());
    }
    navigate(second, &second_url);
    wait_for_url(second, &second_url)?;
    press(app, window, "P", COMMAND | SHIFT)?;
    if active_view(&*controller) != first {
        return Err("previous-tab shortcut selected the wrong tab".into());
    }
    let address: id = *(*controller).get_ivar("address");
    let value: id = msg_send![address, stringValue];
    if text(value).as_deref() != Some(first_again.as_str()) {
        return Err("switching tabs did not restore its address".into());
    }
    press(app, window, "B", COMMAND | SHIFT)?;
    wait_for_url(first, &first_url)?;
    press(app, window, "F", COMMAND | SHIFT)?;
    wait_for_url(first, &first_again)?;
    press(app, window, "r", COMMAND)?;
    wait_for_url(first, &first_again)?;
    press(app, window, "N", COMMAND | SHIFT)?;
    if active_view(&*controller) != second {
        return Err("next-tab shortcut selected the wrong tab".into());
    }
    let value: id = msg_send![address, stringValue];
    if text(value).as_deref() != Some(second_url.as_str()) {
        return Err("switching back did not restore the other address".into());
    }
    let history =
        crate::history::load(&crate::history::path()).map_err(|error| error.to_string())?;
    if !history.iter().any(|entry| entry.url == first_url) {
        return Err("completed navigation was not recorded in history".into());
    }
    let history_menu: id = *(*controller).get_ivar("historyMenu");
    let history_delegate: id = msg_send![history_menu, delegate];
    let _: () = msg_send![history_delegate, menuNeedsUpdate: history_menu];
    let count: isize = msg_send![history_menu, numberOfItems];
    let clear_item: id = msg_send![history_menu, itemAtIndex: 0isize];
    let clear_action: Sel = msg_send![clear_item, action];
    if clear_action != sel!(clearHistory:) {
        return Err("history menu does not offer the clear action".into());
    }
    let mut history_index = None;
    for index in 0..count {
        let item: id = msg_send![history_menu, itemAtIndex: index];
        let value: id = msg_send![item, representedObject];
        if text(value).as_deref() == Some(first_url.as_str()) {
            history_index = Some(index);
            break;
        }
    }
    let history_index = history_index.ok_or("visited page is absent from history menu")?;
    let _: () = msg_send![history_menu, performActionForItemAtIndex: history_index];
    wait_for_url(second, &first_url)?;
    press(app, window, "l", COMMAND)?;
    let editor: id = msg_send![address, currentEditor];
    if editor == nil {
        return Err("address shortcut did not focus the address field".into());
    }
    press(app, window, "w", COMMAND)?;
    let count: isize = msg_send![tabs, numberOfTabViewItems];
    if count != 1 || active_view(&*controller) != first {
        return Err("close-tab shortcut did not restore the remaining tab".into());
    }
    if std::env::var_os("RUSTCHROME_COOKIE_TEST").is_some() {
        let endpoint = |path: &str| {
            url.join(path)
                .map(|url| url.to_string())
                .map_err(|error| error.to_string())
        };
        let check = endpoint("/rc-check-cookie")?;
        if std::env::var_os("RUSTCHROME_VERIFY_EXISTING").is_some() {
            navigate(first, &check);
            wait_for_url(first, &check)?;
            wait_for_title(first, "COOKIE_NORMAL")?;
        }
        let set_normal = endpoint("/rc-set-normal")?;
        navigate(first, &set_normal);
        wait_for_url(first, &set_normal)?;
        navigate(first, &check);
        wait_for_url(first, &check)?;
        wait_for_title(first, "COOKIE_NORMAL")?;

        let before =
            crate::history::load(&crate::history::path()).map_err(|error| error.to_string())?;
        press(app, window, "I", COMMAND | SHIFT)?;
        let private = active_view(&*controller);
        if private == nil || !is_private(private) {
            return Err("private shortcut did not create an ephemeral tab".into());
        }
        let mode: id = *(*controller).get_ivar("modeLabel");
        let value: id = msg_send![mode, stringValue];
        if text(value).as_deref() != Some("Private") {
            return Err("private browsing mode is not visible in the toolbar".into());
        }
        let _: () = msg_send![bookmarks_delegate, menuNeedsUpdate: bookmarks_menu];
        let _: () = msg_send![history_delegate, menuNeedsUpdate: history_menu];
        let bookmark_count: isize = msg_send![bookmarks_menu, numberOfItems];
        let history_count: isize = msg_send![history_menu, numberOfItems];
        if bookmark_count != 1 || history_count != 1 {
            return Err("saved data is visible in private mode".into());
        }
        navigate(private, &check);
        wait_for_url(private, &check)?;
        wait_for_title(private, "COOKIE_NONE")?;
        let set_private = endpoint("/rc-set-private")?;
        navigate(private, &set_private);
        wait_for_url(private, &set_private)?;
        navigate(private, &check);
        wait_for_url(private, &check)?;
        wait_for_title(private, "COOKIE_PRIVATE")?;

        press(app, window, "t", COMMAND)?;
        let another_private = active_view(&*controller);
        if another_private == nil || another_private == private || !is_private(another_private) {
            return Err("new tab did not inherit private mode".into());
        }
        navigate(another_private, &check);
        wait_for_url(another_private, &check)?;
        wait_for_title(another_private, "COOKIE_NONE")?;
        let after =
            crate::history::load(&crate::history::path()).map_err(|error| error.to_string())?;
        if before != after {
            return Err("private browsing changed saved history".into());
        }

        press(app, window, "P", COMMAND | SHIFT)?;
        if active_view(&*controller) != private {
            return Err("could not select the original private tab".into());
        }
        press(app, window, "P", COMMAND | SHIFT)?;
        if active_view(&*controller) != first {
            return Err("could not return to the normal tab".into());
        }
        let value: id = msg_send![mode, stringValue];
        if text(value).as_deref() != Some("Normal") {
            return Err("normal browsing mode is not visible in the toolbar".into());
        }
        navigate(first, &check);
        wait_for_url(first, &check)?;
        wait_for_title(first, "COOKIE_NORMAL")?;
        if std::env::var_os("RUSTCHROME_VERIFY_EXISTING").is_some() {
            let clear_cookie = endpoint("/rc-clear-cookie")?;
            navigate(first, &clear_cookie);
            wait_for_url(first, &clear_cookie)?;
        }
    }
    if std::env::var_os("RUSTCHROME_APPEARANCE_TEST").is_some() {
        let appearance = |name: &str| {
            let name = string(name);
            let appearance: id = msg_send![class!(NSAppearance), appearanceNamed: name];
            let _: () = msg_send![name, release];
            appearance
        };
        let light = appearance("NSAppearanceNameAqua");
        let dark = appearance("NSAppearanceNameDarkAqua");
        let target = url
            .join("/appearance")
            .map_err(|error| error.to_string())?
            .to_string();
        let appearance_names = [
            string("NSAppearanceNameAqua"),
            string("NSAppearanceNameDarkAqua"),
        ];
        let names: id = msg_send![class!(NSArray), arrayWithObjects: appearance_names.as_ptr()
            count: appearance_names.len()];
        for name in appearance_names {
            let _: () = msg_send![name, release];
        }
        let effective: id = msg_send![app, effectiveAppearance];
        let matched: id = msg_send![effective, bestMatchFromAppearancesWithNames: names];
        let expected = if text(matched).as_deref() == Some("NSAppearanceNameDarkAqua") {
            "DARK"
        } else {
            "LIGHT"
        };
        println!("Application inherited appearance: {expected}");
        let _: () = msg_send![app, setAppearance: nil];
        navigate(first, &target);
        wait_for_url(first, &target)?;
        wait_for_title(first, expected)?;
        let _: () = msg_send![app, setAppearance: light];
        wait_for_title(first, "LIGHT")?;
        let _: () = msg_send![app, setAppearance: dark];
        wait_for_title(first, "DARK")?;
        let _: () = msg_send![app, setAppearance: light];
        wait_for_title(first, "LIGHT")?;
        let _: () = msg_send![app, setAppearance: nil];
        println!("WebKit light and dark appearance changes passed");
    }
    if let Some(directory) = std::env::var_os("RUSTCHROME_DOWNLOAD_TEST_DIR") {
        let directory = std::path::PathBuf::from(directory);
        let downloads: id = *(*controller).get_ivar("downloads");
        let endpoint = |path: &str| {
            url.join(path)
                .map(|url| url.to_string())
                .map_err(|error| error.to_string())
        };
        let wait_for_download = |responses: usize, failures: usize| -> Result<(), String> {
            let run_loop: id = msg_send![class!(NSRunLoop), currentRunLoop];
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
            while std::time::Instant::now() < deadline {
                let until: id = msg_send![class!(NSDate), dateWithTimeIntervalSinceNow: 0.05f64];
                let _: () = msg_send![run_loop, runUntilDate: until];
                let pending: usize = msg_send![downloads, count];
                let actual_responses: usize = *(*controller).get_ivar("testSaveResponses");
                let actual_failures: usize = *(*controller).get_ivar("testDownloadFailures");
                if pending == 0 && actual_responses >= responses && actual_failures >= failures {
                    return Ok(());
                }
            }
            Err(format!(
                "download did not finish: responses={responses}, failures={failures}"
            ))
        };

        navigate(first, &endpoint("/download-normal")?);
        wait_for_download(1, 0)?;
        if std::fs::read(directory.join("normal.txt")).map_err(|e| e.to_string())?
            != b"download test data\n"
        {
            return Err("downloaded file contents differ".into());
        }

        std::env::set_var("RUSTCHROME_TEST_REAL_PANEL_CANCEL", "1");
        navigate(first, &endpoint("/download-cancel")?);
        wait_for_download(2, 0)?;
        std::env::remove_var("RUSTCHROME_TEST_REAL_PANEL_CANCEL");
        if directory.join("cancel.txt").exists() {
            return Err("cancelled download created a file".into());
        }

        add_tab(&*controller, &first_url, true).map_err(str::to_string)?;
        let private = active_view(&*controller);
        let mode: id = *(*controller).get_ivar("modeLabel");
        let value: id = msg_send![mode, stringValue];
        if text(value).as_deref() != Some("Private") {
            return Err("private browsing mode is not visible in the toolbar".into());
        }
        navigate(private, &endpoint("/download-private")?);
        wait_for_download(3, 0)?;
        if std::fs::read(directory.join("private.txt")).map_err(|e| e.to_string())?
            != b"download test data\n"
        {
            return Err("private download contents differ".into());
        }

        navigate(first, &endpoint("/download-error")?);
        wait_for_download(4, 1)?;
        let tracker = download_tracker(&*controller);
        if !(*tracker).entries().iter().any(|entry| {
            entry.name == "normal.txt" && entry.status == crate::downloads::Status::Completed
        }) || !(*tracker)
            .entries()
            .iter()
            .any(|entry| entry.private && entry.status == crate::downloads::Status::Completed)
            || !(*tracker).entries().iter().any(|entry| {
                entry.name == "cancel.txt" && entry.status == crate::downloads::Status::Cancelled
            })
            || !(*tracker).entries().iter().any(|entry| {
                entry.name == "error.txt" && entry.status == crate::downloads::Status::Failed
            })
        {
            return Err("download tracker did not preserve terminal states".into());
        }
        if std::env::var_os("RUSTCHROME_PROGRESS_TEST").is_some() {
            navigate(first, &endpoint("/download-slow")?);
            let run_loop: id = msg_send![class!(NSRunLoop), currentRunLoop];
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
            let (token, initial) = loop {
                let until: id = msg_send![class!(NSDate), dateWithTimeIntervalSinceNow: 0.05f64];
                let _: () = msg_send![run_loop, runUntilDate: until];
                let entry = (*tracker)
                    .entries()
                    .iter()
                    .find(|entry| {
                        entry.name == "slow.bin" && entry.status == crate::downloads::Status::Active
                    })
                    .cloned();
                if let Some(entry) = entry {
                    let progress: id = msg_send![entry.handle.unwrap() as id, progress];
                    let completed: i64 = msg_send![progress, completedUnitCount];
                    let total: i64 = msg_send![progress, totalUnitCount];
                    if completed > 0 && total > completed {
                        break (entry.token, completed);
                    }
                }
                if std::time::Instant::now() >= deadline {
                    return Err("active download did not report intermediate progress".into());
                }
            };
            let menu: id = *(*controller).get_ivar("downloadsMenu");
            let _: () = msg_send![controller, menuNeedsUpdate: menu];
            let count: isize = msg_send![menu, numberOfItems];
            let mut selected = None;
            for index in 0..count {
                let item: id = msg_send![menu, itemAtIndex: index];
                let value: id = msg_send![item, representedObject];
                if value != nil {
                    let item_token: u64 = msg_send![value, unsignedLongLongValue];
                    if item_token == token {
                        selected = Some((index, item));
                        break;
                    }
                }
            }
            let (index, item) = selected.ok_or("active download missing from menu")?;
            let title: id = msg_send![item, title];
            let original = text(title).ok_or("download menu has no title")?;
            loop {
                let until: id = msg_send![class!(NSDate), dateWithTimeIntervalSinceNow: 0.1f64];
                let _: () = msg_send![run_loop, runUntilDate: until];
                let entry = (*tracker)
                    .entries()
                    .iter()
                    .find(|e| e.token == token)
                    .ok_or("download disappeared")?;
                let progress: id = msg_send![
                    entry.handle.ok_or("download finished too early")? as id,
                    progress
                ];
                let completed: i64 = msg_send![progress, completedUnitCount];
                let title: id = msg_send![item, title];
                if completed > initial && text(title).as_deref() != Some(original.as_str()) {
                    break;
                }
                if std::time::Instant::now() >= deadline {
                    return Err("visible download progress did not update".into());
                }
            }
            let _: () = msg_send![menu, performActionForItemAtIndex: index];
            loop {
                let until: id = msg_send![class!(NSDate), dateWithTimeIntervalSinceNow: 0.05f64];
                let _: () = msg_send![run_loop, runUntilDate: until];
                let entry = (*tracker)
                    .entries()
                    .iter()
                    .find(|e| e.token == token)
                    .ok_or("cancelled download disappeared")?;
                if entry.status == crate::downloads::Status::Cancelled {
                    break;
                }
                let title: id = msg_send![item, title];
                let enabled: BOOL = msg_send![item, isEnabled];
                if !text(title).is_some_and(|title| title.contains("Cancelled")) || enabled != NO {
                    return Err("download menu did not reflect cancellation".into());
                }
                if std::time::Instant::now() >= deadline {
                    return Err("download cancellation did not complete".into());
                }
            }
            println!("Native download progress updates and cancellation passed");
        }
        println!("Native download success, cancellation, private mode and failure tests passed");
    }
    if let Some(path) = std::env::var_os("RUSTCHROME_UI_TEST_SNAPSHOT") {
        add_tab(&*controller, "about:blank", false).map_err(str::to_string)?;
        add_tab(&*controller, "about:blank", true).map_err(str::to_string)?;
        let content: id = msg_send![window, contentView];
        let frame: id = msg_send![content, superview];
        let bounds: NSRect = msg_send![frame, bounds];
        let bitmap: id = msg_send![frame, bitmapImageRepForCachingDisplayInRect: bounds];
        let appearance: id = msg_send![window, effectiveAppearance];
        let draw = ConcreteBlock::new(move || {
            let _: () = msg_send![frame, cacheDisplayInRect: bounds toBitmapImageRep: bitmap];
        })
        .copy();
        let _: () = msg_send![appearance, performAsCurrentDrawingAppearance: &*draw];
        let properties: id = msg_send![class!(NSDictionary), dictionary];
        let data: id = msg_send![bitmap, representationUsingType: 4usize properties: properties];
        let path = string(&path.to_string_lossy());
        let saved: BOOL = msg_send![data, writeToFile: path atomically: YES];
        let _: () = msg_send![path, release];
        if saved == NO {
            return Err("could not save the test-window snapshot".into());
        }
    }
    println!("Native tabs, persistence and isolation smoke test passed");
    if std::env::var_os("RUSTCHROME_TEST_CLOSE_LAST").is_some() {
        let count: isize = msg_send![tabs, numberOfTabViewItems];
        if count != 1 {
            return Err("last-tab test requires exactly one tab".into());
        }
        println!("Closing last tab should terminate the application");
        let controls: id = msg_send![strip, subviews];
        let close: id = msg_send![controls, objectAtIndex: 1usize];
        let _: () = msg_send![close, performClick: nil];
        return Err("closing the final tab did not terminate the application".into());
    }
    Ok(())
}

pub fn run() -> Result<(), String> {
    let start_url = match std::env::var("RUSTCHROME_START_URL") {
        Ok(input) => crate::navigation::address(&input, &rc_core::store::Prefs::load().engine)
            .ok_or_else(|| "RUSTCHROME_START_URL is empty or unsupported".to_string())?,
        Err(std::env::VarError::NotPresent) => HOME.to_string(),
        Err(error) => return Err(format!("invalid RUSTCHROME_START_URL: {error}")),
    };
    unsafe {
        let pool: id = msg_send![class!(NSAutoreleasePool), new];
        let app: id = msg_send![class!(NSApplication), sharedApplication];
        #[cfg(feature = "ui-test")]
        if let Ok(value) = std::env::var("RUSTCHROME_TEST_APPEARANCE") {
            let name = match value.as_str() {
                "light" => "NSAppearanceNameAqua",
                "dark" => "NSAppearanceNameDarkAqua",
                _ => return Err(format!("invalid test appearance: {value}")),
            };
            let name = string(name);
            let appearance: id = msg_send![class!(NSAppearance), appearanceNamed: name];
            let _: () = msg_send![name, release];
            let _: () = msg_send![app, setAppearance: appearance];
        }
        let _: BOOL = msg_send![app, setActivationPolicy: 0isize];
        let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(1000.0, 690.0));
        let window: id = msg_send![class!(NSWindow), alloc];
        let window: id = msg_send![window, initWithContentRect: frame
            styleMask: 15usize backing: 2usize defer: NO];
        if window == nil {
            return Err("could not create window".into());
        }
        let title = string("RustChrome for macOS (experimental)");
        let _: () = msg_send![window, setTitle: title];
        let _: () = msg_send![title, release];
        let _: () = msg_send![window, setReleasedWhenClosed: NO];
        let _: () = msg_send![window, setContentMinSize: NSSize::new(500.0, 250.0)];
        let _: () = msg_send![window, center];
        let content: id = msg_send![window, contentView];

        let controller: id = msg_send![controller_class(), new];
        let downloads: id = msg_send![class!(NSMutableSet), new];
        (*controller).set_ivar("downloads", downloads);
        let tracker = Box::into_raw(Box::new(crate::downloads::Tracker::default()));
        (*controller).set_ivar("downloadTracker", tracker.cast::<c_void>());
        (*controller).set_ivar("window", window);
        (*controller).set_ivar(
            "tabLayoutState",
            Box::into_raw(Box::new(std::cell::Cell::new(0u8))).cast::<c_void>(),
        );
        let bounds: NSRect = msg_send![content, bounds];
        let tabs_frame = NSRect::new(
            NSPoint::new(0.0, 24.0),
            NSSize::new(bounds.size.width, bounds.size.height - 60.0),
        );
        let tabs: id = msg_send![class!(NSTabView), alloc];
        let tabs: id = msg_send![tabs, initWithFrame: tabs_frame];
        let _: () = msg_send![tabs, setTabViewType: 6usize];
        let _: () = msg_send![tabs, setAutoresizingMask: 18usize];
        let _: () = msg_send![tabs, setDelegate: controller];
        let _: () = msg_send![content, addSubview: tabs];
        (*controller).set_ivar("tabs", tabs);
        let _: () = msg_send![tabs, release];

        let scroll_frame = NSRect::new(
            NSPoint::new(0.0, bounds.size.height - 36.0),
            NSSize::new(bounds.size.width, 36.0),
        );
        let scroll: id = msg_send![class!(NSScrollView), alloc];
        let scroll: id = msg_send![scroll, initWithFrame: scroll_frame];
        let _: () = msg_send![scroll, setAutoresizingMask: 10usize];
        let _: () = msg_send![scroll, setHasHorizontalScroller: YES];
        let _: () = msg_send![scroll, setAutohidesScrollers: YES];
        let _: () = msg_send![scroll, setDrawsBackground: NO];
        let strip: id = msg_send![class!(NSView), alloc];
        let strip: id = msg_send![strip, initWithFrame:
            NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(bounds.size.width, 36.0))];
        let _: () = msg_send![scroll, setDocumentView: strip];
        (*controller).set_ivar("tabStrip", strip);
        (*controller).set_ivar("tabScroll", scroll);
        let _: id = msg_send![scroll, retain];
        let _: () = msg_send![content, addSubview: scroll];
        let _: () = msg_send![strip, release];
        let _: () = msg_send![scroll, release];

        let status: id = msg_send![class!(NSTextField), alloc];
        let status: id = msg_send![status, initWithFrame:
            NSRect::new(NSPoint::new(10.0, 4.0), NSSize::new(bounds.size.width - 20.0, 16.0))];
        let _: () = msg_send![status, setEditable: NO];
        let _: () = msg_send![status, setSelectable: YES];
        let _: () = msg_send![status, setBezeled: NO];
        let _: () = msg_send![status, setDrawsBackground: NO];
        let _: () = msg_send![status, setAutoresizingMask: 2usize];
        let font: id = msg_send![class!(NSFont), systemFontOfSize: 11.0f64];
        let _: () = msg_send![status, setFont: font];
        let secondary: id = msg_send![class!(NSColor), secondaryLabelColor];
        let _: () = msg_send![status, setTextColor: secondary];
        let cell: id = msg_send![status, cell];
        let _: () = msg_send![cell, setUsesSingleLineMode: YES];
        let _: () = msg_send![cell, setLineBreakMode: 4usize];
        let explanation = string("Browser process only; excludes WebKit web, network and GPU processes. CPU can exceed 100% on multiple cores. Per-browser GPU usage is unavailable.");
        let _: () = msg_send![status, setToolTip: explanation];
        let _: () = msg_send![status, setAccessibilityHelp: explanation];
        let _: () = msg_send![explanation, release];
        (*controller).set_ivar("resourceLabel", status);
        let monitor = Box::into_raw(Box::new(crate::resources::Monitor::default()));
        (*controller).set_ivar("resourceMonitor", monitor.cast::<c_void>());
        let _: () = msg_send![content, addSubview: status];
        let _: () = msg_send![status, release];
        update_resources(&*controller, sel!(updateResources:), nil);

        let field_frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(360.0, 28.0));
        let field: id = msg_send![class!(NSSearchField), alloc];
        let field: id = msg_send![field, initWithFrame: field_frame];
        let placeholder = string("Enter an address or search");
        let _: () = msg_send![field, setPlaceholderString: placeholder];
        let _: () = msg_send![placeholder, release];
        let _: () = msg_send![field, setTarget: controller];
        let _: () = msg_send![field, setAction: sel!(go:)];
        let accessibility = string("Address and Search");
        let _: () = msg_send![field, setAccessibilityLabel: accessibility];
        let _: () = msg_send![accessibility, release];
        (*controller).set_ivar("address", field);
        let mode_text = string("Normal");
        let mode: id = msg_send![class!(NSTextField), labelWithString: mode_text];
        let _: () = msg_send![mode_text, release];
        let _: id = msg_send![mode, retain];
        let _: () = msg_send![mode, setFrame:
            NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(60.0, 24.0))];
        let label_color: id = msg_send![class!(NSColor), labelColor];
        let _: () = msg_send![mode, setTextColor: label_color];
        let accessibility = string("Browsing mode");
        let _: () = msg_send![mode, setAccessibilityLabel: accessibility];
        let _: () = msg_send![accessibility, release];
        (*controller).set_ivar("modeLabel", mode);
        install_toolbar(window, controller);
        layout_tabs(&*controller);
        install_menus(app, controller, field);
        let timer: id = msg_send![class!(NSTimer), timerWithTimeInterval: 0.3f64
            target: controller selector: sel!(refreshDownloadMenu:) userInfo: nil repeats: YES];
        let run_loop: id = msg_send![class!(NSRunLoop), mainRunLoop];
        for mode in [
            "NSDefaultRunLoopMode",
            "NSEventTrackingRunLoopMode",
            "NSModalPanelRunLoopMode",
        ] {
            let mode = string(mode);
            let _: () = msg_send![run_loop, addTimer: timer forMode: mode];
            let _: () = msg_send![mode, release];
        }
        let resource_timer: id = msg_send![class!(NSTimer), timerWithTimeInterval: 2.0f64
            target: controller selector: sel!(updateResources:) userInfo: nil repeats: YES];
        let mode = string("NSDefaultRunLoopMode");
        let _: () = msg_send![run_loop, addTimer: resource_timer forMode: mode];
        let _: () = msg_send![mode, release];
        let _: () = msg_send![window, setDelegate: controller];
        let _: () = msg_send![window, makeKeyAndOrderFront: nil];
        let _: () = msg_send![app, activateIgnoringOtherApps: YES];
        add_tab(&*controller, &start_url, false).map_err(str::to_string)?;
        #[cfg(feature = "ui-test")]
        if std::env::var_os("RUSTCHROME_UI_SELFTEST").is_some() {
            let _: () = msg_send![controller, performSelector: sel!(runUiSelfTest:)
                withObject: nil afterDelay: 0.1f64];
        }
        let _: () = msg_send![app, run];
        let state: *mut c_void = *(*controller).get_ivar("tabLayoutState");
        drop(Box::from_raw(state.cast::<std::cell::Cell<u8>>()));
        let _: () = msg_send![scroll, release];
        let _: () = msg_send![pool, drain];
    }
    Ok(())
}
