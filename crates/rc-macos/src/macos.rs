#![allow(deprecated, unexpected_cfgs)]

use std::collections::HashMap;
use std::ffi::CStr;
use std::os::raw::{c_char, c_void};
use std::sync::Once;

use block::{Block, ConcreteBlock};
use cocoa::base::{id, nil, BOOL, NO, YES};
use cocoa::foundation::{NSPoint, NSRect, NSSize, NSString};
use objc::declare::ClassDecl;
use objc::runtime::{Class, Object, Sel};
use objc::{class, msg_send, sel, sel_impl};
use rc_core::features::SessionState;
use rc_core::privacy::SessionSeed;

use crate::language::{say, tr};
use crate::mac_prefs::{Appearance, MacPrefs};

mod cache;
mod chrome;
mod dialogs;
mod favicons;
mod glass;
mod hover;
mod keychain;
mod languages;
mod passwords;
mod privacy;
mod profiles;
mod settings;
mod tab_strip;
mod updates;

#[cfg(feature = "ui-test")]
mod ui_test;

#[link(name = "WebKit", kind = "framework")]
extern "C" {}

#[link(name = "objc")]
extern "C" {
    fn objc_setAssociatedObject(object: id, key: *const c_void, value: id, policy: usize);
    fn objc_getAssociatedObject(object: id, key: *const c_void) -> id;
    fn objc_msgSend();
}

/// Links a bookmarks bar button to its address.
static LINK_KEY: u8 = 0;

const COMMAND: usize = 1 << 20;
const OPTION: usize = 1 << 19;
const CONTROL: usize = 1 << 18;
const SHIFT: usize = 1 << 17;
/// Web view properties that drive the toolbar, tab titles and progress line.
const OBSERVED: [&str; 6] = [
    "estimatedProgress",
    "title",
    "URL",
    "loading",
    "canGoBack",
    "canGoForward",
];

/// What the shell remembers about one web view, keyed by its address.
struct TabState {
    /// Its tab in the title bar. Owned here.
    tab: id,
    /// The site's icon, or nil. Icons live as long as the app.
    icon: id,
    icon_host: String,
    /// The login filled last, so that submitting it does not offer to save it.
    filled: Option<keychain::Login>,
    /// The address of the page on screen. WebKit's own `URL` already names the next
    /// site while the old page is still there, which a page could use to pose as it.
    url: Option<String>,
    /// An address the user has just opened, until its page appears or fails.
    pending: Option<String>,
    /// Set while the tab shows the local error page.
    failed_url: Option<String>,
    /// The navigation that loads the error page, until it commits.
    error_navigation: Option<usize>,
    opened_by_page: bool,
    committed: bool,
    dialogs: u32,
    dialogs_blocked: bool,
}

impl Default for TabState {
    fn default() -> Self {
        Self {
            tab: nil,
            icon: nil,
            icon_host: String::new(),
            filled: None,
            url: None,
            pending: None,
            failed_url: None,
            error_navigation: None,
            opened_by_page: false,
            committed: false,
            dialogs: 0,
            dialogs_blocked: false,
        }
    }
}

struct Shell {
    tabs: HashMap<usize, TabState>,
    /// Closed normal tabs. Held in memory only: never `load` or `save` this.
    closed: SessionState,
    start_url: String,
    prefs: MacPrefs,
    show_favourites: bool,
    full_screen: bool,
    /// The part of the window where the page is not under a bar.
    page_area: NSRect,
    /// The tab that follows the pointer, or nil.
    dragged_tab: id,
    /// The selected tab, number of tabs and width that the tab bar last scrolled to.
    scrolled_to: (isize, isize, f64),
    /// Icons of sites visited in normal tabs, by host.
    icons: HashMap<String, id>,
    find_open: bool,
    /// Identifies the latest search, so a late answer to an old one is ignored.
    find_serial: u64,
    /// The compiled blocking rules, or nil.
    rules: id,
    rules_error: Option<String>,
    rules_serial: u64,
    /// Pages wait in `waiting` until this is true.
    rules_ready: bool,
    waiting: Vec<(id, String)>,
    /// A page to reload once new rules are in place, or nil.
    reload_with_rules: id,
    /// Keys the canvas noise: one for normal tabs, one per private tab.
    seed: SessionSeed,
    seeds: HashMap<usize, SessionSeed>,
    panel: settings::Panel,
    /// The logins shown in the panel, in order.
    listed: Vec<keychain::Login>,
    /// Bytes of cache by profile id, once measured.
    caches: HashMap<String, u64>,
    /// The profiles in the panel's storage section, in order.
    cache_rows: Vec<String>,
    offer: Option<passwords::Offer>,
    update: updates::State,
}

/// The controller's Rust state. Everything runs on the main thread; keep each
/// borrow short, because AppKit can call back into the controller.
unsafe fn shell(this: &Object) -> *mut Shell {
    let pointer: *mut c_void = *this.get_ivar("shell");
    pointer.cast()
}

unsafe fn tab_state(this: &Object, view: id) -> *mut TabState {
    (*shell(this)).tabs.entry(view as usize).or_default()
}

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
    // Before macOS 14, NSURL rejects addresses with unescaped characters.
    let encoded = url::Url::parse(url).map_or_else(|_| url.to_owned(), String::from);
    let value = string(&encoded);
    let target: id = msg_send![class!(NSURL), URLWithString: value];
    let _: () = msg_send![value, release];
    if target == nil {
        eprintln!("RustChrome: invalid URL: {url}");
        return;
    }
    let request: id = msg_send![class!(NSURLRequest), requestWithURL: target];
    let _: id = msg_send![view, loadRequest: request];
}

unsafe fn report_error(context: &'static str, error: &dyn std::fmt::Display) {
    eprintln!("RustChrome: {context}: {error}");
    let alert: id = msg_send![class!(NSAlert), new];
    let title = string(tr(context));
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

/// Title and address of a web page, or `None` for blank and error pages.
unsafe fn page_details(this: &Object, view: id) -> Option<(String, String)> {
    if view == nil || (*tab_state(this, view)).failed_url.is_some() {
        return None;
    }
    let url = page_url(this, view).filter(|url| crate::navigation::is_web(url))?;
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

/// WebKit's address for the view: the destination, while a page is loading.
unsafe fn webkit_url(view: id) -> Option<String> {
    let url: id = msg_send![view, URL];
    if url == nil {
        return None;
    }
    let absolute: id = msg_send![url, absoluteString];
    text(absolute)
}

/// The address of the page on screen, or the address that failed to load.
unsafe fn page_url(this: &Object, view: id) -> Option<String> {
    if view == nil {
        return None;
    }
    let state = &*tab_state(this, view);
    state.failed_url.clone().or_else(|| state.url.clone())
}

/// What the address field shows: the address the user has just opened, if any.
unsafe fn shown_url(this: &Object, view: id) -> Option<String> {
    if view == nil {
        return None;
    }
    let pending = (*tab_state(this, view)).pending.clone();
    pending.or_else(|| page_url(this, view))
}

unsafe fn set_text(control: id, value: &str) {
    let value = string(value);
    let _: () = msg_send![control, setStringValue: value];
    let _: () = msg_send![value, release];
}

unsafe fn is_editing(field: id) -> bool {
    let editor: id = msg_send![field, currentEditor];
    editor != nil
}

/// Show the active page's address, unless the user is typing.
unsafe fn sync_address(this: &Object) {
    let field: id = *this.get_ivar("address");
    if is_editing(field) {
        return;
    }
    let url = shown_url(this, active_view(this)).unwrap_or_default();
    set_text(field, &crate::navigation::omnibox(&url));
}

/// Load an address chosen by the user, leaving any error page behind.
unsafe fn load(this: &Object, view: id, url: &str) {
    if view != nil {
        (*tab_state(this, view)).failed_url = None;
        (*tab_state(this, view)).pending = Some(url.to_owned());
        if !(*shell(this)).rules_ready {
            (*shell(this)).waiting.push((view, url.to_owned()));
            return;
        }
    }
    navigate(view, url);
}

unsafe fn focus_page(this: &Object) {
    let window: id = *this.get_ivar("window");
    let _: BOOL = msg_send![window, makeFirstResponder: active_view(this)];
}

/// Where normal tabs keep cookies and site data.
unsafe fn normal_store() -> id {
    // The self-test must not touch the data of a browser the user runs.
    #[cfg(feature = "ui-test")]
    if let Some(identifier) = std::env::var("RUSTCHROME_TEST_STORE")
        .ok()
        .filter(|_| profiles::current() == crate::profiles::FIRST)
    {
        let value = string(&identifier);
        let uuid: id = msg_send![class!(NSUUID), alloc];
        let uuid: id = msg_send![uuid, initWithUUIDString: value];
        let _: () = msg_send![value, release];
        assert!(uuid != nil, "RUSTCHROME_TEST_STORE must be a UUID");
        return msg_send![class!(WKWebsiteDataStore), dataStoreForIdentifier: uuid];
    }
    profiles::store()
}

unsafe fn new_configuration(this: &Object, store: id) -> id {
    let config: id = msg_send![class!(WKWebViewConfiguration), new];
    let _: () = msg_send![config, setWebsiteDataStore: store];
    let content: id = msg_send![class!(WKUserContentController), new];
    // A new object can reuse the address of one that is gone.
    (*shell(this)).seeds.remove(&(content as usize));
    let persistent: BOOL = msg_send![store, isPersistent];
    privacy::configure(this, content, persistent == NO);
    let _: () = msg_send![config, setUserContentController: content];
    let _: () = msg_send![content, release];
    msg_send![config, autorelease]
}

/// Create a web view from `config` and add it as a tab, without loading anything.
unsafe fn attach_tab(
    this: &Object,
    config: id,
    index: Option<isize>,
    select: bool,
    opened_by_page: bool,
) -> Result<id, &'static str> {
    let tabs: id = *this.get_ivar("tabs");
    let preferences: id = msg_send![config, preferences];
    // macOS allows pop-ups without a click unless told otherwise.
    let _: () = msg_send![preferences, setJavaScriptCanOpenWindowsAutomatically: NO];
    let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(1000.0, 600.0));
    let view: id = msg_send![class!(WKWebView), alloc];
    let view: id = msg_send![view, initWithFrame: frame configuration: config];
    if view == nil {
        return Err("could not create WKWebView");
    }
    let controller = this as *const Object as id;
    let _: () = msg_send![view, setNavigationDelegate: controller];
    let _: () = msg_send![view, setUIDelegate: controller];
    let _: () = msg_send![view, setAllowsBackForwardNavigationGestures: YES];
    let _: () = msg_send![view, setAllowsMagnification: YES];
    (*shell(this)).tabs.insert(
        view as usize,
        TabState {
            opened_by_page,
            ..Default::default()
        },
    );
    for key in OBSERVED {
        let key = string(key);
        let _: () = msg_send![view, addObserver: controller forKeyPath: key
            options: 0usize context: std::ptr::null_mut::<c_void>()];
        let _: () = msg_send![key, release];
    }
    let identifier: id = msg_send![class!(NSObject), new];
    let item: id = msg_send![class!(NSTabViewItem), alloc];
    let item: id = msg_send![item, initWithIdentifier: identifier];
    let _: () = msg_send![identifier, release];
    let _: () = msg_send![item, setView: view];
    (*tab_state(this, view)).tab = tab_strip::new_tab_view(controller, item);
    let strip: id = *this.get_ivar("tabStrip");
    let _: () = msg_send![strip, addSubview: (*tab_state(this, view)).tab];
    set_tab_label(this, item, view);
    let count: isize = msg_send![tabs, numberOfTabViewItems];
    let index = index.unwrap_or(count).clamp(0, count);
    let _: () = msg_send![tabs, insertTabViewItem: item atIndex: index];
    if select {
        let _: () = msg_send![tabs, selectTabViewItem: item];
    }
    let _: () = msg_send![item, release];
    let _: () = msg_send![view, release];
    chrome::layout(this);
    Ok(view)
}

/// Detach a web view from the controller before its tab is removed.
unsafe fn detach_view(this: &Object, view: id) {
    let controller = this as *const Object as id;
    for key in OBSERVED {
        let key = string(key);
        let _: () = msg_send![view, removeObserver: controller forKeyPath: key];
        let _: () = msg_send![key, release];
    }
    let _: () = msg_send![view, stopLoading];
    let _: () = msg_send![view, setNavigationDelegate: nil];
    let _: () = msg_send![view, setUIDelegate: nil];
    let state = shell(this);
    (*state).waiting.retain(|(waiting, _)| *waiting != view);
    if let Some(tab) = (*state).tabs.remove(&(view as usize)) {
        if (*state).dragged_tab == tab.tab {
            (*state).dragged_tab = nil;
        }
        let _: () = msg_send![tab.tab, removeFromSuperview];
        let _: () = msg_send![tab.tab, release];
    }
}

unsafe fn add_tab(this: &Object, url: &str, private: bool) -> Result<(), &'static str> {
    let store: id = if private {
        msg_send![class!(WKWebsiteDataStore), nonPersistentDataStore]
    } else {
        normal_store()
    };
    if store == nil {
        return Err("could not create website data store");
    }
    let view = attach_tab(this, new_configuration(this, store), None, true, false)?;
    load(this, view, url);
    Ok(())
}

unsafe fn open_new_tab(this: &Object, private: bool) {
    let home = (*shell(this)).prefs.home.clone();
    match add_tab(this, &home, private) {
        Ok(()) => chrome::focus_address(this),
        Err(error) => report_error("Could not open a new tab", &error),
    }
}

extern "C" fn new_tab(this: &Object, _: Sel, _: id) {
    unsafe {
        let view = active_view(this);
        // Guest tabs share one session, although nothing in it is kept.
        let private = !profiles::is_guest() && view != nil && is_private(view);
        open_new_tab(this, private);
    }
}

extern "C" fn new_private_tab(this: &Object, _: Sel, _: id) {
    unsafe { open_new_tab(this, true) }
}

extern "C" fn new_normal_tab(this: &Object, _: Sel, _: id) {
    unsafe { open_new_tab(this, false) }
}

extern "C" fn reopen_closed_tab(this: &Object, _: Sel, _: id) {
    unsafe {
        let Some(url) = (*shell(this)).closed.take_closed() else {
            let _: () = msg_send![class!(NSSound), beep];
            return;
        };
        if let Err(error) = add_tab(this, &url, false) {
            report_error("Could not reopen the tab", &error);
        }
    }
}

extern "C" fn go_home(this: &Object, _: Sel, _: id) {
    unsafe {
        let home = (*shell(this)).prefs.home.clone();
        load(this, active_view(this), &home);
    }
}

/// The item's position, or `None` once its tab has closed: a view may outlive
/// its tab, and AppKit then answers `NSNotFound`, a large positive number.
unsafe fn tab_index(this: &Object, item: id) -> Option<isize> {
    if item == nil {
        return None;
    }
    let tabs: id = *this.get_ivar("tabs");
    let count: isize = msg_send![tabs, numberOfTabViewItems];
    let index: isize = msg_send![tabs, indexOfTabViewItem: item];
    (0..count).contains(&index).then_some(index)
}

unsafe fn close_tab_item(this: &Object, item: id) {
    let tabs: id = *this.get_ivar("tabs");
    let count: isize = msg_send![tabs, numberOfTabViewItems];
    let Some(index) = tab_index(this, item) else {
        return;
    };
    if count <= 1 {
        let window: id = *this.get_ivar("window");
        let _: () = msg_send![window, performClose: nil];
        return;
    }
    let view: id = msg_send![item, view];
    if !is_private(view) {
        if let Some(url) = shown_url(this, view).filter(|url| crate::navigation::is_web(url)) {
            (*shell(this)).closed.push_closed(&url);
        }
    }
    let selected: id = msg_send![tabs, selectedTabViewItem];
    if selected == item {
        let to_opener = (*tab_state(this, view)).opened_by_page && index > 0;
        let next = if to_opener || index + 1 == count {
            index - 1
        } else {
            index + 1
        };
        let _: () = msg_send![tabs, selectTabViewItemAtIndex: next];
    }
    detach_view(this, view);
    let _: () = msg_send![tabs, removeTabViewItem: item];
    chrome::layout(this);
}

unsafe fn item_for_view(this: &Object, view: id) -> id {
    let tabs: id = *this.get_ivar("tabs");
    let count: isize = msg_send![tabs, numberOfTabViewItems];
    for index in 0..count {
        let item: id = msg_send![tabs, tabViewItemAtIndex: index];
        let item_view: id = msg_send![item, view];
        if item_view == view {
            return item;
        }
    }
    nil
}

extern "C" fn close_tab(this: &Object, _: Sel, _: id) {
    unsafe {
        let window: id = *this.get_ivar("window");
        let app: id = msg_send![class!(NSApplication), sharedApplication];
        let front: id = msg_send![app, keyWindow];
        if front != nil && front != window {
            let _: () = msg_send![front, performClose: nil]; // the profiles window
            return;
        }
        let tabs: id = *this.get_ivar("tabs");
        let item: id = msg_send![tabs, selectedTabViewItem];
        close_tab_item(this, item);
    }
}

extern "C" fn close_view(this: &Object, _: Sel, view: id) {
    unsafe { close_tab_item(this, item_for_view(this, view)) }
}

/// `window.close()`: only honoured for tabs a page opened.
extern "C" fn page_closed(this: &Object, _: Sel, view: id) {
    unsafe {
        if (*tab_state(this, view)).opened_by_page {
            let _: () = msg_send![this as *const Object as id, performSelector: sel!(closeView:)
                withObject: view afterDelay: 0.0f64];
        }
    }
}

/// Cmd+1 to Cmd+9. The menu item's tag is the number.
extern "C" fn select_numbered_tab(this: &Object, _: Sel, sender: id) {
    unsafe {
        let tabs: id = *this.get_ivar("tabs");
        let count: isize = msg_send![tabs, numberOfTabViewItems];
        let number: isize = msg_send![sender, tag];
        if let Some(index) = crate::tabs::numbered(number as usize, count as usize) {
            let _: () = msg_send![tabs, selectTabViewItemAtIndex: index as isize];
        }
    }
}

unsafe fn set_tab_label(this: &Object, item: id, view: id) {
    let title: id = msg_send![view, title];
    let title = text(title)
        .filter(|title| !title.is_empty())
        .or_else(|| {
            page_url(this, view)
                .map(|url| crate::navigation::display(&url))
                .filter(|host| !host.is_empty())
        })
        .unwrap_or_else(|| tr("New Tab").into());
    let label = string(&if is_private(view) && !profiles::is_guest() {
        say!("Private: {}", title)
    } else {
        title
    });
    let _: () = msg_send![item, setLabel: label];
    let _: () = msg_send![label, release];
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
        if item == nil {
            return;
        }
        // Drop a half-typed address: it belonged to the other tab.
        focus_page(this);
        chrome::close_find_bar(this);
        passwords::dismiss_offer(this);
        passwords::update_key(this);
        chrome::layout(this);
        chrome::update_page_controls(this);
    }
}

extern "C" fn observe(this: &Object, _: Sel, key: id, view: id, _: id, _: *mut c_void) {
    unsafe {
        let active = view == active_view(this);
        match text(key).as_deref() {
            Some("title") => {
                let item = item_for_view(this, view);
                if item != nil {
                    set_tab_label(this, item, view);
                    tab_strip::refresh(this);
                }
                if active {
                    chrome::update_window_title(this);
                }
            }
            Some("URL") => {
                // `pushState` moves within a site without a new page. Any other
                // change waits until the new page is on screen.
                let state = &mut *tab_state(this, view);
                let moved = webkit_url(view).filter(|url| {
                    let shown = state.url.as_deref().unwrap_or_default();
                    crate::navigation::same_origin(shown, url)
                });
                if moved.is_some() {
                    state.url = moved;
                }
                if active {
                    chrome::update_page_controls(this);
                }
            }
            Some("estimatedProgress") if active => chrome::update_progress(this),
            _ if active => chrome::update_page_controls(this),
            _ => {}
        }
    }
}

unsafe fn go(this: &Object) {
    let field: id = *this.get_ivar("address");
    let value: id = msg_send![field, stringValue];
    let input = text(value).unwrap_or_default();
    if input.trim().is_empty() {
        return;
    }
    let prefs = rc_core::store::Prefs::load();
    if let Some(url) = crate::navigation::address(&input, &prefs.engine) {
        load(this, active_view(this), &url);
        focus_page(this);
    } else {
        eprintln!("RustChrome: unsupported address");
        let _: () = msg_send![class!(NSSound), beep];
    }
}

extern "C" fn back(this: &Object, _: Sel, _: id) {
    unsafe {
        let view = active_view(this);
        if view != nil {
            let _: id = msg_send![view, goBack];
        }
    }
}

extern "C" fn forward(this: &Object, _: Sel, _: id) {
    unsafe {
        let view = active_view(this);
        if view != nil {
            let _: id = msg_send![view, goForward];
        }
    }
}

extern "C" fn reload(this: &Object, _: Sel, _: id) {
    unsafe {
        let view = active_view(this);
        if view == nil {
            return;
        }
        let failed = (*tab_state(this, view)).failed_url.clone();
        if let Some(url) = failed {
            load(this, view, &url);
        } else {
            let _: id = msg_send![view, reload];
        }
    }
}

extern "C" fn stop(this: &Object, _: Sel, _: id) {
    unsafe {
        let view = active_view(this);
        if view != nil {
            let _: () = msg_send![view, stopLoading];
            (*tab_state(this, view)).pending = None;
            sync_address(this);
        }
    }
}

/// The toolbar button reloads, or stops while the page is loading.
extern "C" fn reload_or_stop(this: &Object, selector: Sel, sender: id) {
    unsafe {
        let view = active_view(this);
        if view == nil {
            return;
        }
        let loading: BOOL = msg_send![view, isLoading];
        if loading == YES {
            stop(this, selector, sender);
        } else {
            reload(this, selector, sender);
        }
    }
}

extern "C" fn print_page(this: &Object, _: Sel, _: id) {
    unsafe {
        let view = active_view(this);
        if view == nil {
            return;
        }
        let window: id = *this.get_ivar("window");
        let info: id = msg_send![class!(NSPrintInfo), sharedPrintInfo];
        let operation: id = msg_send![view, printOperationWithPrintInfo: info];
        if operation == nil {
            report_error(
                "Could not print",
                &tr("WebKit did not provide a print job."),
            );
            return;
        }
        // WebKit prints blank pages unless its print view has a size.
        let print_view: id = msg_send![operation, view];
        let bounds: NSRect = msg_send![view, bounds];
        let _: () = msg_send![print_view, setFrame: bounds];
        let _: () = msg_send![operation, runOperationModalForWindow: window delegate: nil
            didRunSelector: std::ptr::null::<c_void>() contextInfo: std::ptr::null_mut::<c_void>()];
    }
}

unsafe fn zoom(this: &Object, next: impl Fn(f64) -> f64) {
    let view = active_view(this);
    if view == nil || (*tab_state(this, view)).failed_url.is_some() {
        return;
    }
    let current: f64 = msg_send![view, pageZoom];
    let value = next(current);
    let _: () = msg_send![view, setPageZoom: value];
    if is_private(view) {
        return;
    }
    if let Some(url) = page_url(this, view).filter(|url| crate::navigation::is_web(url)) {
        let mut zooms = rc_core::filter::load_zooms();
        rc_core::filter::remember_zoom(&mut zooms, &url, value);
        if let Err(error) = rc_core::filter::save_zooms(&zooms) {
            eprintln!("RustChrome: could not save zoom: {error}");
        }
    }
}

extern "C" fn zoom_in(this: &Object, _: Sel, _: id) {
    unsafe { zoom(this, |value| crate::zoom::step(value, true)) }
}

extern "C" fn zoom_out(this: &Object, _: Sel, _: id) {
    unsafe { zoom(this, |value| crate::zoom::step(value, false)) }
}

extern "C" fn zoom_reset(this: &Object, _: Sel, _: id) {
    unsafe { zoom(this, |_| 1.0) }
}

/// Add or remove a bookmark for the current page.
extern "C" fn toggle_bookmark(this: &Object, _: Sel, _: id) {
    unsafe {
        if is_private(active_view(this)) {
            report_error(
                "Bookmarks unavailable",
                &tr("Bookmarks cannot be saved from private tabs."),
            );
            return;
        }
        let Some((title, url)) = page_details(this, active_view(this)) else {
            let _: () = msg_send![class!(NSSound), beep];
            return;
        };
        let path = rc_core::store::bookmarks_path();
        let result = crate::bookmarks::contains(&path, &url).and_then(|saved| {
            if saved {
                crate::bookmarks::remove(&path, &url)
            } else {
                crate::bookmarks::save(&path, &title, &url)
            }
        });
        if let Err(error) = result {
            report_error("Could not change bookmarks", &error);
        }
        // Also saves the icon, if the page is now bookmarked.
        favicons::fetch(this, active_view(this), &url);
        chrome::refresh_favourites(this);
        chrome::layout(this);
        chrome::update_page_controls(this);
    }
}

extern "C" fn open_saved(this: &Object, _: Sel, sender: id) {
    unsafe {
        if is_private(active_view(this)) {
            report_error(
                "Saved pages unavailable",
                &tr("Switch to a normal tab to open saved pages."),
            );
            return;
        }
        let value: id = msg_send![sender, representedObject];
        if let Some(url) = text(value).filter(|url| crate::navigation::is_web(url)) {
            load(this, active_view(this), &url);
        } else {
            report_error("Could not open saved page", &tr("Unsupported URL"));
        }
    }
}

extern "C" fn clear_history(this: &Object, _: Sel, _: id) {
    unsafe {
        if is_private(active_view(this)) {
            report_error(
                "History unavailable",
                &tr("Switch to a normal tab to clear history."),
            );
            return;
        }
        let alert: id = msg_send![class!(NSAlert), new];
        let title = string(tr("Clear browsing history?"));
        let details = string(tr("This removes saved history, not cookies or bookmarks. New visits will still be recorded."));
        let confirm = string(tr("Clear History"));
        let cancel = string(tr("Cancel"));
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

pub unsafe fn empty_menu_item(menu: id, title: &str) {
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

extern "C" fn decide_navigation(
    this: &Object,
    _: Sel,
    view: id,
    action: id,
    preferences: id,
    handler: id,
) {
    unsafe {
        privacy::prefer_https(this, preferences);
        let request: id = msg_send![action, request];
        let value = request_url(request);
        let supports_download: BOOL =
            msg_send![action, respondsToSelector: sel!(shouldPerformDownload)];
        let download = supports_download == YES && {
            let requested: BOOL = msg_send![action, shouldPerformDownload];
            requested == YES
        };
        let target: id = msg_send![action, targetFrame];
        let kind: isize = msg_send![action, navigationType];
        let modifiers: usize = msg_send![action, modifierFlags];
        let web = value.as_deref().is_some_and(crate::navigation::is_web);
        // Scripts can fake a click with Command, so check the real keyboard too.
        let keyboard: usize = msg_send![class!(NSEvent), modifierFlags];
        let in_background = !download && kind == 0 && modifiers & keyboard & COMMAND != 0 && web;
        let in_frame = target != nil && {
            let main: BOOL = msg_send![target, isMainFrame];
            main == NO
        };
        let allowed = if download {
            value
                .as_deref()
                .is_some_and(crate::downloads::allowed_download_url)
        } else if target == nil {
            allowed_new_window(value.as_deref())
        } else if in_frame {
            value
                .as_deref()
                .is_some_and(crate::navigation::allowed_in_frame)
        } else {
            let ours = value.as_deref() == Some(crate::error_page::ADDRESS)
                && (*tab_state(this, view)).failed_url.is_some();
            ours || value.as_deref().is_some_and(crate::navigation::allowed)
        };
        let policy = match (allowed, in_background, download) {
            (false, _, _) | (_, true, _) => 0,
            (true, false, false) => 1,
            (true, false, true) => 2,
        };
        let handler = &*(handler as *const Block<(isize, id), ()>);
        handler.call((policy, preferences));
        if in_background {
            open_in_background(this, view, request);
        }
    }
}

unsafe fn request_url(request: id) -> Option<String> {
    let url: id = msg_send![request, URL];
    if url == nil {
        return None;
    }
    let absolute: id = msg_send![url, absoluteString];
    text(absolute)
}

/// `window.open()` without an address starts empty and is filled in by script.
fn allowed_new_window(url: Option<&str>) -> bool {
    url.is_none_or(|url| url.is_empty() || crate::navigation::allowed(url))
}

/// Cmd+click: a background tab in the opener's session, right after it.
unsafe fn open_in_background(this: &Object, opener: id, request: id) {
    let configuration: id = msg_send![opener, configuration];
    let store: id = msg_send![configuration, websiteDataStore];
    let index = after(this, opener);
    match attach_tab(
        this,
        new_configuration(this, store),
        Some(index),
        false,
        false,
    ) {
        Ok(view) => {
            let _: id = msg_send![view, loadRequest: request];
        }
        Err(error) => report_error("Could not open the link", &error),
    }
}

unsafe fn after(this: &Object, view: id) -> isize {
    tab_index(this, item_for_view(this, view)).map_or(isize::MAX, |index| index + 1)
}

/// `target="_blank"` and `window.open`. WebKit loads the request itself.
extern "C" fn create_web_view(
    this: &Object,
    _: Sel,
    opener: id,
    config: id,
    action: id,
    _: id,
) -> id {
    unsafe {
        let request: id = msg_send![action, request];
        if !allowed_new_window(request_url(request).as_deref()) {
            return nil;
        }
        let index = after(this, opener);
        attach_tab(this, config, Some(index), true, true).unwrap_or_else(|error| {
            eprintln!("RustChrome: could not open window: {error}");
            nil
        })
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
        let policy = if !download { 1 } else { 2 };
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
        let tabs: id = *this.get_ivar("tabs");
        let count: isize = msg_send![tabs, numberOfTabViewItems];
        if !(*tab_state(this, view)).committed && count > 1 {
            // The tab never showed a page: it existed only to start this download.
            let _: () = msg_send![this as *const Object as id, performSelector: sel!(closeView:)
                withObject: view afterDelay: 0.0f64];
        }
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
                        &tr("The save dialog failed."),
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
                    &tr("The selected destination is invalid."),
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
                &text(description).unwrap_or_else(|| tr("Unknown error").into()),
            );
        }
        let downloads: id = *this.get_ivar("downloads");
        let _: () = msg_send![downloads, removeObject: download];
        refresh_download_menu(this, sel!(refreshDownloadMenu:), nil);
    }
}

#[cfg(feature = "ui-test")]
extern "C" fn accept_test_alert(_: &Object, _: Sel, _: id) {
    unsafe {
        let app: id = msg_send![class!(NSApplication), sharedApplication];
        let _: () = msg_send![app, stopModalWithCode: 1000isize];
    }
}

#[cfg(feature = "ui-test")]
extern "C" fn dismiss_test_alert(_: &Object, _: Sel, _: id) {
    unsafe {
        let app: id = msg_send![class!(NSApplication), sharedApplication];
        let _: () = msg_send![app, stopModal];
    }
}

extern "C" fn committed(this: &Object, _: Sel, view: id, navigation: id) {
    unsafe {
        let state = &mut *tab_state(this, view);
        state.committed = true;
        state.url = webkit_url(view);
        state.pending = None;
        state.dialogs = 0;
        state.dialogs_blocked = false;
        // Anything but the error page itself ends the error, about:blank included.
        // Otherwise a script could fill a blank page under the failed address.
        if state.error_navigation.take() != Some(navigation as usize) {
            state.failed_url = None;
        }
        let item = item_for_view(this, view);
        if item != nil {
            set_tab_label(this, item, view);
            tab_strip::refresh(this);
        }
        if view == active_view(this) {
            passwords::update_key(this);
            chrome::layout(this);
        }
        let Some((_, url)) = page_details(this, view) else {
            favicons::committed(this, view, "");
            chrome::update_page_controls(this);
            return; // about:blank, or our own error page
        };
        favicons::committed(this, view, &url);
        if !is_private(view) {
            let zoom = rc_core::filter::zoom_for(&rc_core::filter::load_zooms(), &url)
                .unwrap_or_else(|| rc_core::store::Prefs::load().zoom);
            let _: () = msg_send![view, setPageZoom: crate::zoom::supported(zoom)];
        }
        chrome::update_page_controls(this);
    }
}

extern "C" fn finished(this: &Object, _: Sel, view: id, _: id) {
    unsafe {
        if let Some((_, url)) = page_details(this, view) {
            favicons::fetch(this, view, &url);
        }
        if is_private(view) {
            return;
        }
        // The error page has no web address, so it is never recorded.
        if let Some((title, url)) = page_details(this, view) {
            if let Err(error) = crate::history::record(&crate::history::path(), &title, &url) {
                eprintln!("RustChrome: could not save history: {error}");
            }
        }
    }
}

/// Replace the page with a local explanation, keeping the address that failed.
unsafe fn show_error(this: &Object, view: id, url: String, reason: &str) {
    let html = string(&crate::error_page::html(&url, reason));
    (*tab_state(this, view)).failed_url = Some(url);
    // An address of its own: a blank one would share the origin of the page that
    // opened this tab, and that page could then rewrite the text.
    let address = string(crate::error_page::ADDRESS);
    let base: id = msg_send![class!(NSURL), URLWithString: address];
    let _: () = msg_send![address, release];
    let navigation: id = msg_send![view, loadHTMLString: html baseURL: base];
    (*tab_state(this, view)).error_navigation = Some(navigation as usize);
    let _: () = msg_send![html, release];
    chrome::update_page_controls(this);
}

extern "C" fn failed_to_open(this: &Object, _: Sel, view: id, _: id, error: id) {
    unsafe {
        (*tab_state(this, view)).pending = None;
        if view == active_view(this) {
            sync_address(this);
        }
        let domain: id = msg_send![error, domain];
        let code: isize = msg_send![error, code];
        if !crate::error_page::is_failure(text(domain).as_deref().unwrap_or(""), code) {
            return;
        }
        let description: id = msg_send![error, localizedDescription];
        let reason = text(description).unwrap_or_else(|| tr("Unknown error").into());
        let info: id = msg_send![error, userInfo];
        let key = string("NSErrorFailingURLKey");
        let url: id = msg_send![info, objectForKey: key];
        let _: () = msg_send![key, release];
        // By now the view's own address is back to the previous page's.
        let failed = if url == nil {
            None
        } else {
            let absolute: id = msg_send![url, absoluteString];
            text(absolute)
        };
        if let Some(url) = failed.or_else(|| page_url(this, view)) {
            show_error(this, view, url, &reason);
        }
    }
}

extern "C" fn failed(_: &Object, _: Sel, _: id, _: id, error: id) {
    unsafe {
        let description: id = msg_send![error, localizedDescription];
        eprintln!(
            "RustChrome: page did not finish loading: {}",
            text(description).unwrap_or_else(|| "unknown error".into())
        );
    }
}

extern "C" fn page_crashed(this: &Object, _: Sel, view: id) {
    unsafe {
        if let Some(url) = shown_url(this, view) {
            show_error(this, view, url, tr("The page stopped unexpectedly."));
        }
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

extern "C" fn window_resized(this: &Object, _: Sel, _: id) {
    unsafe { chrome::layout(this) }
}

extern "C" fn launched(this: &Object, _: Sel, _: id) {
    unsafe {
        // A link that started the app has already opened its own tab.
        if active_view(this) == nil {
            let mut urls = profiles::handed_over();
            if urls.is_empty() {
                urls.push((*shell(this)).start_url.clone());
            }
            for url in urls {
                if let Err(error) = add_tab(this, &url, false) {
                    report_error("Could not open the start page", &error);
                }
            }
        }
        #[cfg(feature = "ui-test")]
        if std::env::var_os("RUSTCHROME_UI_SELFTEST").is_some() {
            let _: () = msg_send![this as *const Object as id,
                performSelector: sel!(runUiSelfTest:) withObject: nil afterDelay: 0.1f64];
        }
    }
}

/// Links from other apps always open in normal tabs, whatever tab is selected.
extern "C" fn open_urls(this: &Object, _: Sel, _: id, urls: id) {
    unsafe {
        let count: usize = msg_send![urls, count];
        for index in 0..count {
            let url: id = msg_send![urls, objectAtIndex: index];
            let absolute: id = msg_send![url, absoluteString];
            if let Some(url) = text(absolute).filter(|url| crate::navigation::is_web(url)) {
                if let Err(error) = add_tab(this, &url, false) {
                    report_error("Could not open the link", &error);
                }
            }
        }
        let window: id = *this.get_ivar("window");
        let _: () = msg_send![window, makeKeyAndOrderFront: nil];
    }
}

extern "C" fn secure_restorable_state(_: &Object, _: Sel, _: id) -> BOOL {
    YES
}

/// WebKit's processes, or `None` when this version of WebKit does not tell. The
/// properties are private, so ask before using them.
unsafe fn helper_processes(this: &Object) -> Option<Vec<i32>> {
    let ask = |object: id, selector: Sel| -> Option<i32> {
        let known: BOOL = msg_send![object, respondsToSelector: selector];
        if known == NO {
            return None;
        }
        let send: unsafe extern "C" fn(id, Sel) -> i32 =
            std::mem::transmute(objc_msgSend as *const c_void);
        Some(send(object, selector))
    };
    let mut found = Vec::new();
    let tabs: id = *this.get_ivar("tabs");
    let count: isize = msg_send![tabs, numberOfTabViewItems];
    for index in 0..count {
        let item: id = msg_send![tabs, tabViewItemAtIndex: index];
        let view: id = msg_send![item, view];
        found.push(ask(view, sel!(_webProcessIdentifier))?);
        found.extend(ask(view, sel!(_gpuProcessIdentifier)));
        let configuration: id = msg_send![view, configuration];
        let store: id = msg_send![configuration, websiteDataStore];
        found.extend(ask(store, sel!(_networkProcessIdentifier)));
    }
    Some(found)
}

extern "C" fn update_resources(this: &Object, _: Sel, _: id) {
    unsafe {
        if !(*shell(this)).prefs.show_resources {
            return;
        }
        let monitor: *mut c_void = *this.get_ivar("resourceMonitor");
        let monitor = &mut *monitor.cast::<crate::resources::Monitor>();
        let helpers = helper_processes(this);
        let message = match monitor.update(helpers.as_deref().unwrap_or_default()) {
            Ok(usage) => crate::resources::label(&usage, helpers.is_some()),
            Err(error) => {
                eprintln!("RustChrome: resource sample failed: {error}");
                tr("Resource usage is unavailable").to_owned()
            }
        };
        set_text(*this.get_ivar("resourceLabel"), &message);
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
        decl.add_ivar::<*mut c_void>("shell");
        for name in chrome::VIEW_IVARS {
            decl.add_ivar::<id>(name);
        }
        decl.add_ivar::<id>("resourceLabel");
        decl.add_ivar::<*mut c_void>("resourceMonitor");
        #[cfg(feature = "ui-test")]
        decl.add_ivar::<usize>("testDownloadFailures");
        #[cfg(feature = "ui-test")]
        decl.add_ivar::<usize>("testSaveResponses");
        let actions: [(Sel, extern "C" fn(&Object, Sel, id)); 71] = [
            (sel!(newTab:), new_tab),
            (sel!(newPrivateTab:), new_private_tab),
            (sel!(newNormalTab:), new_normal_tab),
            (sel!(reopenClosedTab:), reopen_closed_tab),
            (sel!(closeTab:), close_tab),
            (sel!(closeView:), close_view),
            (sel!(selectNumberedTab:), select_numbered_tab),
            (sel!(nextTab:), next_tab),
            (sel!(previousTab:), previous_tab),
            (sel!(back:), back),
            (sel!(forward:), forward),
            (sel!(reload:), reload),
            (sel!(stop:), stop),
            (sel!(reloadOrStop:), reload_or_stop),
            (sel!(printPage:), print_page),
            (sel!(zoomIn:), zoom_in),
            (sel!(zoomOut:), zoom_out),
            (sel!(zoomReset:), zoom_reset),
            (sel!(toggleBookmark:), toggle_bookmark),
            (sel!(openSaved:), open_saved),
            (sel!(clearHistory:), clear_history),
            (sel!(openLocation:), chrome::open_location),
            (sel!(addressWillFocus:), chrome::address_will_focus),
            (sel!(selectAddress:), chrome::select_address),
            (sel!(openFavourite:), chrome::open_favourite),
            (sel!(toggleFavourites:), chrome::toggle_favourites),
            (sel!(toggleStatus:), chrome::toggle_status),
            (sel!(openFind:), chrome::open_find),
            (sel!(findNext:), chrome::find_next),
            (sel!(findPrevious:), chrome::find_previous),
            (sel!(closeFind:), chrome::close_find),
            (sel!(showDownloads:), chrome::show_downloads),
            (sel!(showMainMenu:), chrome::show_main_menu),
            (sel!(goHome:), go_home),
            (sel!(showProfileMenu:), profiles::show_menu),
            (sel!(cacheMeasured:), cache::measured),
            (sel!(clearCache:), cache::clear_one),
            (sel!(clearAllCaches:), cache::clear_all),
            (
                sel!(applicationWillTerminate:),
                profiles::will_terminate,
            ),
            (
                sel!(windowWillEnterFullScreen:),
                chrome::will_enter_full_screen,
            ),
            (
                sel!(windowDidExitFullScreen:),
                chrome::did_exit_full_screen,
            ),
            (
                sel!(windowDidFailToEnterFullScreen:),
                chrome::did_exit_full_screen,
            ),
            (sel!(showTabList:), tab_strip::show_tab_list),
            (sel!(selectListedTab:), tab_strip::select_listed_tab),
            (sel!(showSiteMenu:), privacy::show_site_menu),
            (sel!(toggleShield:), privacy::toggle_shield),
            (sel!(clearSiteData:), privacy::clear_site_data),
            (sel!(clearBrowsingData:), privacy::clear_browsing_data),
            (sel!(stopWaiting:), privacy::stop_waiting),
            (sel!(showLogins:), passwords::show_logins),
            (sel!(fillLogin:), passwords::fill_login),
            (sel!(savePassword:), passwords::save_password),
            (sel!(dismissPassword:), passwords::dismiss_password),
            (sel!(neverSavePassword:), passwords::never_save_password),
            (sel!(clearClipboard:), passwords::clear_clipboard),
            (sel!(settingChanged:), settings::control_changed),
            (sel!(rebuildSettings:), settings::rebuild),
            (sel!(openSettings:), settings::open_settings),
            (sel!(checkUpdates:), updates::show_and_check),
            (sel!(checkUpdatesIfDue:), updates::check_if_due),
            (sel!(updateInstalled:), updates::installed),
            (sel!(nextUpdateStep:), updates::next_step),
            (sel!(closeSettings:), settings::close_settings),
            (sel!(managePasswords:), settings::manage_passwords),
            (sel!(copyLogin:), settings::copy_login),
            (sel!(deleteLogin:), settings::delete_login),
            (sel!(forgetNever:), settings::forget_never),
            (sel!(menuNeedsUpdate:), chrome::update_menu),
            (sel!(controlTextDidEndEditing:), chrome::text_ended),
            (sel!(webViewDidClose:), page_closed),
            (sel!(webViewWebContentProcessDidTerminate:), page_crashed),
        ];
        for (selector, function) in actions {
            decl.add_method(selector, function);
        }
        decl.add_method(
            sel!(control:textView:doCommandBySelector:),
            chrome::field_command as extern "C" fn(&Object, Sel, id, id, Sel) -> BOOL,
        );
        decl.add_method(
            sel!(observeValueForKeyPath:ofObject:change:context:),
            observe as extern "C" fn(&Object, Sel, id, id, id, *mut c_void),
        );
        decl.add_method(
            sel!(applicationDidFinishLaunching:),
            launched as extern "C" fn(&Object, Sel, id),
        );
        decl.add_method(
            sel!(application:openURLs:),
            open_urls as extern "C" fn(&Object, Sel, id, id),
        );
        decl.add_method(
            sel!(applicationSupportsSecureRestorableState:),
            secure_restorable_state as extern "C" fn(&Object, Sel, id) -> BOOL,
        );
        decl.add_method(
            sel!(webView:createWebViewWithConfiguration:forNavigationAction:windowFeatures:),
            create_web_view as extern "C" fn(&Object, Sel, id, id, id, id) -> id,
        );
        decl.add_method(
            sel!(webView:didCommitNavigation:),
            committed as extern "C" fn(&Object, Sel, id, id),
        );
        dialogs::register(&mut decl);
        decl.add_method(
            sel!(updateResources:),
            update_resources as extern "C" fn(&Object, Sel, id),
        );
        decl.add_method(
            sel!(tabView:didSelectTabViewItem:),
            selected_tab as extern "C" fn(&Object, Sel, id, id),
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
            sel!(applicationShouldTerminate:),
            privacy::should_terminate as extern "C" fn(&Object, Sel, id) -> usize,
        );
        decl.add_method(
            sel!(userContentController:didReceiveScriptMessage:),
            passwords::login_submitted as extern "C" fn(&Object, Sel, id, id),
        );
        decl.add_method(
            sel!(webView:decidePolicyForNavigationAction:preferences:decisionHandler:),
            decide_navigation as extern "C" fn(&Object, Sel, id, id, id, id),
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
            failed_to_open as extern "C" fn(&Object, Sel, id, id, id),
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
            ui_test::run_ui_self_test as extern "C" fn(&Object, Sel, id),
        );
        #[cfg(feature = "ui-test")]
        decl.add_method(
            sel!(acceptTestAlert:),
            accept_test_alert as extern "C" fn(&Object, Sel, id),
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

pub fn run() -> Result<(), String> {
    // The self-test clears cookies and edits bookmarks. Never the user's.
    #[cfg(feature = "ui-test")]
    if std::env::var_os("RUSTCHROME_UI_SELFTEST").is_some() {
        for name in ["XDG_DATA_HOME", "RUSTCHROME_TEST_STORE"] {
            if std::env::var_os(name).is_none() {
                return Err(format!(
                    "the self-test needs {name}; use scripts/macos_ui_test.py"
                ));
            }
        }
    }
    privacy::tighten_permissions();
    if !unsafe { profiles::begin() }? {
        return Ok(());
    }
    let prefs = crate::mac_prefs::load();
    unsafe { languages::apply(prefs.language) };
    let start_url = match std::env::var("RUSTCHROME_START_URL") {
        Ok(input) => crate::navigation::address(&input, &rc_core::store::Prefs::load().engine)
            .ok_or_else(|| "RUSTCHROME_START_URL is empty or unsupported".to_string())?,
        Err(std::env::VarError::NotPresent) => prefs.home.clone(),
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
        let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(1100.0, 760.0));
        let window: id = msg_send![class!(NSWindow), alloc];
        let window: id = msg_send![window, initWithContentRect: frame
            styleMask: 0x800fusize backing: 2usize defer: NO];
        if window == nil {
            return Err("could not create window".into());
        }
        let title = string("RustChrome");
        let _: () = msg_send![window, setTitle: title];
        let _: () = msg_send![title, release];
        let _: () = msg_send![window, setReleasedWhenClosed: NO];
        let _: () =
            msg_send![window, setContentMinSize: NSSize::new(crate::layout::MIN_WIDTH, 300.0)];
        let _: () = msg_send![window, center];
        let content: id = msg_send![window, contentView];

        let controller: id = msg_send![controller_class(), new];
        let downloads: id = msg_send![class!(NSMutableSet), new];
        (*controller).set_ivar("downloads", downloads);
        let tracker = Box::into_raw(Box::new(crate::downloads::Tracker::default()));
        (*controller).set_ivar("downloadTracker", tracker.cast::<c_void>());
        (*controller).set_ivar("window", window);
        let state = Shell {
            tabs: HashMap::new(),
            closed: SessionState::default(),
            start_url,
            prefs,
            show_favourites: rc_core::store::Prefs::load().show_bookmarks,
            full_screen: false,
            page_area: chrome::rect(0.0, 0.0, 0.0, 0.0),
            dragged_tab: nil,
            scrolled_to: (-1, 0, 0.0),
            icons: HashMap::new(),
            find_open: false,
            find_serial: 0,
            rules: nil,
            rules_error: None,
            rules_serial: 0,
            rules_ready: false,
            waiting: Vec::new(),
            reload_with_rules: nil,
            seed: SessionSeed::new(),
            seeds: HashMap::new(),
            panel: settings::Panel::Closed,
            listed: Vec::new(),
            caches: HashMap::new(),
            cache_rows: Vec::new(),
            offer: None,
            update: updates::State::Idle,
        };
        (*controller).set_ivar("shell", Box::into_raw(Box::new(state)).cast::<c_void>());
        let monitor = Box::into_raw(Box::new(crate::resources::Monitor::default()));
        (*controller).set_ivar("resourceMonitor", monitor.cast::<c_void>());
        if (*shell(&*controller)).prefs.appearance != Appearance::System {
            settings::apply_appearance(&*controller);
        }
        chrome::install(window, content, controller);
        privacy::rebuild(&*controller);
        update_resources(&*controller, sel!(updateResources:), nil);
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
        updates::start(controller);
        let _: () = msg_send![window, setDelegate: controller];
        let _: () = msg_send![app, setDelegate: controller];
        let _: () = msg_send![window, makeKeyAndOrderFront: nil];
        let _: () = msg_send![app, activateIgnoringOtherApps: YES];
        let _: () = msg_send![app, run];
        let _: () = msg_send![pool, drain];
    }
    Ok(())
}
