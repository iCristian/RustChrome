//! The window around the page: toolbar, bookmarks bar, find bar, status line and
//! menus. The tabs are in `tab_strip.rs` and the settings in `settings.rs`.

use super::*;
use crate::layout::{self, Row, Rows};

/// Views the controller refers to. The window owns them for the app's lifetime.
pub const VIEW_IVARS: [&str; 29] = [
    "tabBar",
    "tabScroll",
    "tabStrip",
    "tabSearchButton",
    "newTabButton",
    "surface",
    "toolbarRow",
    "omnibox",
    "omniboxRing",
    "favourites",
    "findBar",
    "findField",
    "findResult",
    "progress",
    "privateBadge",
    "backButton",
    "forwardButton",
    "reloadButton",
    "homeButton",
    "siteButton",
    "keyButton",
    "bookmarkButton",
    "downloadsButton",
    "profileButton",
    "menuButton",
    "settingsPanel",
    "settingsTitle",
    "settingsScroll",
    "settingsLine",
];

const HISTORY_FIXED_ITEMS: isize = 6;
const BOOKMARKS_FIXED_ITEMS: isize = 3;
const FAVOURITE_MAX_WIDTH: f64 = 170.0;
const OMNIBOX_HEIGHT: f64 = 32.0;
const FIND_WIDTH: f64 = 400.0;
const FIND_HEIGHT: f64 = 40.0;

pub fn rect(x: f64, y: f64, width: f64, height: f64) -> NSRect {
    NSRect::new(NSPoint::new(x, y), NSSize::new(width, height))
}

unsafe fn remove_subviews(parent: id) {
    let children: id = msg_send![parent, subviews];
    let children: id = msg_send![children, copy];
    let count: usize = msg_send![children, count];
    for index in 0..count {
        let child: id = msg_send![children, objectAtIndex: index];
        let _: () = msg_send![child, removeFromSuperview];
    }
    let _: () = msg_send![children, release];
}

pub unsafe fn set_label(control: id, label: &str) {
    let label = string(label);
    let _: () = msg_send![control, setToolTip: label];
    let _: () = msg_send![control, setAccessibilityLabel: label];
    let _: () = msg_send![label, release];
}

/// Use a system symbol, or the label as text when the symbol is missing.
pub unsafe fn set_symbol(button: id, symbol: &str, label: &str) {
    let name = string(symbol);
    let description = string(label);
    let image: id = msg_send![class!(NSImage), imageWithSystemSymbolName: name
        accessibilityDescription: description];
    let _: () = msg_send![button, setTitle: description];
    if image != nil {
        let _: () = msg_send![button, setImage: image];
        let _: () = msg_send![button, setImagePosition: 1usize]; // image only
    }
    let _: () = msg_send![name, release];
    let _: () = msg_send![description, release];
    set_label(button, label);
}

unsafe fn plain_button(frame: NSRect, target: id, action: Sel) -> id {
    let button: id = msg_send![class!(NSButton), alloc];
    let button: id = msg_send![button, initWithFrame: frame];
    let _: () = msg_send![button, setBordered: NO];
    let _: () = msg_send![button, setTarget: target];
    let _: () = msg_send![button, setAction: action];
    msg_send![button, autorelease]
}

pub unsafe fn symbol_button(
    frame: NSRect,
    symbol: &str,
    label: &str,
    target: id,
    action: Sel,
) -> id {
    let button = plain_button(frame, target, action);
    set_symbol(button, symbol, label);
    button
}

/// A borderless text button that shortens long titles with an ellipsis.
pub unsafe fn text_button(frame: NSRect, title: &str, target: id, action: Sel) -> id {
    let button = plain_button(frame, target, action);
    let value = string(title);
    let _: () = msg_send![button, setTitle: value];
    let _: () = msg_send![value, release];
    let cell: id = msg_send![button, cell];
    let _: () = msg_send![cell, setLineBreakMode: 4usize];
    set_label(button, title);
    button
}

/// Show a soft background under the pointer, as toolbar buttons do.
pub unsafe fn hover_style(button: id) {
    let _: () = msg_send![button, setBordered: YES];
    let _: () = msg_send![button, setBezelStyle: 13usize]; // accessory bar
    let _: () = msg_send![button, setShowsBorderOnlyWhileMouseInside: YES];
}

/// A filled rounded rectangle whose colour follows light and dark mode.
pub unsafe fn filled_box(frame: NSRect, colour: id, radius: f64) -> id {
    let fill: id = msg_send![class!(NSBox), alloc];
    let fill: id = msg_send![fill, initWithFrame: frame];
    let _: () = msg_send![fill, setBoxType: 4usize]; // custom
    let _: () = msg_send![fill, setTitlePosition: 0usize];
    let _: () = msg_send![fill, setBorderWidth: 0.0f64];
    let _: () = msg_send![fill, setCornerRadius: radius];
    let _: () = msg_send![fill, setFillColor: colour];
    msg_send![fill, autorelease]
}

pub unsafe fn text_label(value: &str, size: f64) -> id {
    let value = string(value);
    let label: id = msg_send![class!(NSTextField), labelWithString: value];
    let _: () = msg_send![value, release];
    let font: id = msg_send![class!(NSFont), systemFontOfSize: size];
    let _: () = msg_send![label, setFont: font];
    label
}

// ---------------------------------------------------------------------- rows

/// Place every row. Call after anything that shows, hides or resizes one.
pub unsafe fn layout(this: &Object) {
    let window: id = *this.get_ivar("window");
    let tabs: id = *this.get_ivar("tabs");
    let favourites: id = *this.get_ivar("favourites");
    let content: id = msg_send![window, contentView];
    let bounds: NSRect = msg_send![content, bounds];
    let width = bounds.size.width;
    let links: id = msg_send![favourites, subviews];
    let links: usize = msg_send![links, count];
    let private = is_private(active_view(this));
    let state = &*shell(this);
    let rows = Rows {
        favourites: state.show_favourites && links > 0 && !private,
        status: state.prefs.show_resources,
    };
    let frames = layout::frames(bounds.size.height, rows);
    let place = |name: &str, row: Row| {
        let view: id = *this.get_ivar(name);
        let _: () = msg_send![view, setHidden: if row.height > 0.0 { NO } else { YES }];
        let _: () = msg_send![view, setFrame: rect(0.0, row.y, width, row.height)];
    };
    place("tabBar", frames.tabs);
    place("toolbarRow", frames.toolbar);
    place("favourites", frames.favourites);
    // One surface under both rows, so that no seam shows between them.
    place(
        "surface",
        Row {
            y: frames.favourites.y,
            height: frames.tabs.y - frames.favourites.y,
        },
    );
    let open = state.panel != settings::Panel::Closed;
    let side = if open { layout::SETTINGS_WIDTH } else { 0.0 };
    let page = frames.page;
    let _: () = msg_send![tabs, setFrame: rect(0.0, page.y, (width - side).max(0.0), page.height)];
    let hidden = if open { NO } else { YES };
    let panel: id = *this.get_ivar("settingsPanel");
    let _: () = msg_send![panel, setHidden: hidden];
    let _: () =
        msg_send![panel, setFrame: rect(width - side, page.y, layout::SETTINGS_WIDTH, page.height)];
    let line: id = *this.get_ivar("settingsLine");
    let _: () = msg_send![line, setHidden: hidden];
    let _: () = msg_send![line, setFrame: rect(width - side, page.y, 1.0, page.height)];

    let find: id = *this.get_ivar("findBar");
    let _: () = msg_send![find, setHidden: if state.find_open { NO } else { YES }];
    let top = page.y + page.height;
    let right = width - side;
    let _: () = msg_send![find, setFrameOrigin:
        NSPoint::new((right - FIND_WIDTH - 12.0).max(0.0), top - FIND_HEIGHT - 8.0)];
    let below_find = if state.find_open {
        FIND_HEIGHT + 8.0
    } else {
        0.0
    };
    passwords::place_offer(this, right, top - below_find);

    let status: id = *this.get_ivar("resourceLabel");
    let _: () = msg_send![status, setHidden: if rows.status { NO } else { YES }];
    place_toolbar(this, width, private);
    tab_strip::refresh(this);
    update_progress(this);
}

/// Buttons keep their size and the address field takes the rest.
unsafe fn place_toolbar(this: &Object, width: f64, private: bool) {
    const SIDE: f64 = 32.0;
    let y = (layout::TOOLBAR_HEIGHT - SIDE) / 2.0;
    let put = |name: &str, x: f64, width: f64| {
        let view: id = *this.get_ivar(name);
        let _: () = msg_send![view, setFrame: rect(x, y, width, SIDE)];
    };
    let mut left = 8.0;
    for name in ["backButton", "forwardButton", "reloadButton", "homeButton"] {
        put(name, left, SIDE);
        left += SIDE + 2.0;
    }
    let mut right = width - 8.0;
    for name in ["menuButton", "profileButton", "downloadsButton"] {
        right -= SIDE;
        put(name, right, SIDE);
        right -= 2.0;
    }
    let badge: id = *this.get_ivar("privateBadge");
    let _: () = msg_send![badge, setHidden: if private { NO } else { YES }];
    if private {
        right -= 60.0;
        let _: () = msg_send![badge, setFrame: rect(right, y + 8.0, 56.0, 16.0)];
    }
    let x = left + 6.0;
    let room = (right - 6.0 - x).max(0.0);
    for name in ["omnibox", "omniboxRing"] {
        put(name, x, room);
    }
    let key: id = *this.get_ivar("keyButton");
    let no_key: BOOL = msg_send![key, isHidden];
    let inner = 24.0;
    let place = |name: &str, x: f64, width: f64, height: f64| {
        let view: id = *this.get_ivar(name);
        let y = (OMNIBOX_HEIGHT - height) / 2.0;
        let _: () = msg_send![view, setFrame: rect(x, y, width, height)];
    };
    place("siteButton", 6.0, inner, inner);
    place("bookmarkButton", room - inner - 6.0, inner, inner);
    place("keyButton", room - 2.0 * inner - 8.0, inner, inner);
    let end = room - inner - 10.0 - if no_key == YES { 0.0 } else { inner };
    place("address", 36.0, (end - 36.0).max(0.0), 18.0);
}

/// Rebuild the favourites bar from disk. Links that do not fit stay reachable
/// through the Bookmarks menu.
pub unsafe fn refresh_favourites(this: &Object) {
    let bar: id = *this.get_ivar("favourites");
    remove_subviews(bar);
    let bookmarks = match crate::bookmarks::load(&rc_core::store::bookmarks_path()) {
        Ok(bookmarks) => bookmarks,
        Err(error) => {
            eprintln!("RustChrome: could not read bookmarks: {error}");
            return;
        }
    };
    let hosts: Vec<_> = bookmarks
        .iter()
        .filter_map(|bookmark| rc_core::features::host_of(&bookmark.url))
        .collect();
    favicons::prune(&hosts);
    let mut x = 8.0;
    for bookmark in bookmarks.iter().take(40) {
        let button = text_button(
            rect(x, 4.0, FAVOURITE_MAX_WIDTH, 24.0),
            &bookmark.title,
            this as *const Object as id,
            sel!(openFavourite:),
        );
        let font: id = msg_send![class!(NSFont), systemFontOfSize: 12.0f64];
        let _: () = msg_send![button, setFont: font];
        hover_style(button);
        let _: () = msg_send![button, setImage: favicons::for_bookmark(this, &bookmark.url)];
        let _: () = msg_send![button, setImagePosition: 2usize]; // left of the title
        let _: () = msg_send![button, setImageHugsTitle: YES];
        let fitted: NSSize = msg_send![button, fittingSize];
        let width = (fitted.width + 6.0).min(FAVOURITE_MAX_WIDTH);
        let _: () = msg_send![button, setFrameSize: NSSize::new(width, 24.0)];
        let url = string(&bookmark.url);
        let _: () = msg_send![button, setToolTip: url];
        objc_setAssociatedObject(button, (&LINK_KEY as *const u8).cast(), url, 1);
        let _: () = msg_send![url, release];
        let _: () = msg_send![bar, addSubview: button];
        x += width + 4.0;
    }
}

pub extern "C" fn open_favourite(this: &Object, _: Sel, sender: id) {
    unsafe {
        let url = objc_getAssociatedObject(sender, (&LINK_KEY as *const u8).cast());
        if let Some(url) = text(url).filter(|url| crate::navigation::is_web(url)) {
            load(this, active_view(this), &url);
        }
    }
}

pub extern "C" fn toggle_favourites(this: &Object, _: Sel, _: id) {
    unsafe {
        let show = !(*shell(this)).show_favourites;
        settings::set(this, "show_bookmarks", &show.to_string());
    }
}

pub extern "C" fn toggle_status(this: &Object, _: Sel, _: id) {
    unsafe {
        let show = !(*shell(this)).prefs.show_resources;
        settings::set(this, "show_resources", &show.to_string());
    }
}

// -------------------------------------------------------------- page controls

/// Bring the toolbar and address in line with the active page.
pub unsafe fn update_page_controls(this: &Object) {
    let view = active_view(this);
    if view == nil {
        return;
    }
    let can_go_back: BOOL = msg_send![view, canGoBack];
    let can_go_forward: BOOL = msg_send![view, canGoForward];
    let loading: BOOL = msg_send![view, isLoading];
    for (name, enabled) in [
        ("backButton", can_go_back),
        ("forwardButton", can_go_forward),
    ] {
        let button: id = *this.get_ivar(name);
        let _: () = msg_send![button, setEnabled: enabled];
    }
    let (symbol, label) = if loading == YES {
        ("xmark", "Stop")
    } else {
        ("arrow.clockwise", "Reload")
    };
    set_symbol(*this.get_ivar("reloadButton"), symbol, label);

    let details = page_details(this, view).filter(|_| !is_private(view));
    let saved = details.as_ref().is_some_and(|(_, url)| {
        crate::bookmarks::contains(&rc_core::store::bookmarks_path(), url).unwrap_or(false)
    });
    let (symbol, label) = if saved {
        ("star.fill", "Remove Bookmark")
    } else {
        ("star", "Bookmark This Page")
    };
    let star: id = *this.get_ivar("bookmarkButton");
    set_symbol(star, symbol, label);
    let _: () = msg_send![star, setEnabled: if details.is_some() { YES } else { NO }];
    let site: id = *this.get_ivar("siteButton");
    let url = page_url(this, view).unwrap_or_default();
    // While the address field names a page that is not there, claim nothing.
    let settled = view != nil && {
        let state = &*tab_state(this, view);
        state.pending.is_none() && state.failed_url.is_none()
    };
    let (symbol, label) = if !settled && !url.is_empty() {
        ("info.circle", "Site Information")
    } else if url.starts_with("https:") {
        ("lock", "Site Information")
    } else if crate::navigation::is_web(&url) {
        ("exclamationmark.triangle", "Site Information: Not Secure")
    } else {
        ("magnifyingglass", "Site Information")
    };
    set_symbol(site, symbol, label);
    sync_address(this);
    update_window_title(this);
    update_progress(this);
}

pub unsafe fn update_window_title(this: &Object) {
    let view = active_view(this);
    let title = if is_private(view) {
        if profiles::is_guest() {
            "RustChrome — Guest".to_owned()
        } else {
            "RustChrome — Private".to_owned()
        }
    } else {
        page_details(this, view).map_or_else(|| "RustChrome".into(), |(title, _)| title)
    };
    let window: id = *this.get_ivar("window");
    let title = string(&title);
    let _: () = msg_send![window, setTitle: title];
    let _: () = msg_send![title, release];
}

pub unsafe fn update_progress(this: &Object) {
    let line: id = *this.get_ivar("progress");
    let view = active_view(this);
    if view == nil {
        return;
    }
    let loading: BOOL = msg_send![view, isLoading];
    let fraction: f64 = msg_send![view, estimatedProgress];
    let tabs: id = *this.get_ivar("tabs");
    let page: NSRect = msg_send![tabs, frame];
    let _: () = msg_send![line, setHidden: if loading == YES { NO } else { YES }];
    let _: () = msg_send![line, setFrame: rect(
        0.0,
        page.origin.y + page.size.height - 2.0,
        page.size.width * fraction,
        2.0,
    )];
}

// ------------------------------------------------------------- address field

extern "C" fn address_become_first_responder(this: &Object, _: Sel) -> BOOL {
    unsafe {
        let field = this as *const Object as id;
        let delegate: id = msg_send![field, delegate];
        if delegate != nil {
            let _: () = msg_send![delegate, addressWillFocus: field];
        }
        msg_send![super(field, class!(NSTextField)), becomeFirstResponder]
    }
}

/// A text field that reports focus. AppKit's own "did begin editing" arrives
/// only with the first change, too late to swap the host for the full address.
fn address_class() -> &'static Class {
    static REGISTER: Once = Once::new();
    REGISTER.call_once(|| unsafe {
        let mut decl = ClassDecl::new("RustChromeAddressField", class!(NSTextField))
            .expect("RustChrome address class already exists");
        decl.add_method(
            sel!(becomeFirstResponder),
            address_become_first_responder as extern "C" fn(&Object, Sel) -> BOOL,
        );
        decl.register();
    });
    Class::get("RustChromeAddressField").expect("address class registration failed")
}

pub extern "C" fn address_will_focus(this: &Object, _: Sel, field: id) {
    unsafe {
        if is_editing(field) {
            return;
        }
        let url = shown_url(this, active_view(this))
            .filter(|url| url != "about:blank")
            .unwrap_or_default();
        set_text(field, &url);
        let ring: id = *this.get_ivar("omniboxRing");
        let _: () = msg_send![ring, setHidden: NO];
        // A mouse click places the cursor after this returns; select afterwards.
        let _: () = msg_send![this as *const Object as id,
            performSelector: sel!(selectAddress:) withObject: nil afterDelay: 0.0f64];
    }
}

pub extern "C" fn select_address(this: &Object, _: Sel, _: id) {
    unsafe {
        let field: id = *this.get_ivar("address");
        let editor: id = msg_send![field, currentEditor];
        if editor != nil {
            let _: () = msg_send![editor, selectAll: nil];
        }
    }
}

pub unsafe fn focus_address(this: &Object) {
    let window: id = *this.get_ivar("window");
    let field: id = *this.get_ivar("address");
    if is_editing(field) {
        select_address(this, sel!(selectAddress:), nil);
    } else {
        let _: BOOL = msg_send![window, makeFirstResponder: field];
    }
}

pub extern "C" fn open_location(this: &Object, _: Sel, _: id) {
    unsafe { focus_address(this) }
}

pub extern "C" fn text_ended(this: &Object, _: Sel, notification: id) {
    unsafe {
        let field: id = msg_send![notification, object];
        if field == *this.get_ivar::<id>("address") {
            // The field still counts as editing until this returns.
            let url = shown_url(this, active_view(this)).unwrap_or_default();
            set_text(field, &crate::navigation::omnibox(&url));
            let ring: id = *this.get_ivar("omniboxRing");
            let _: () = msg_send![ring, setHidden: YES];
        }
    }
}

/// Return and Escape in the address and find fields.
pub extern "C" fn field_command(
    this: &Object,
    _: Sel,
    field: id,
    editor: id,
    command: Sel,
) -> BOOL {
    unsafe {
        let is_address = field == *this.get_ivar::<id>("address");
        if command == sel!(insertNewline:) {
            if is_address {
                go(this);
            } else {
                find(this, false);
            }
        } else if command == sel!(cancelOperation:) {
            if is_address {
                focus_page(this);
            } else {
                close_find(this, command, editor);
            }
        } else {
            return NO;
        }
        YES
    }
}

// ----------------------------------------------------------------- find bar

unsafe fn find(this: &Object, backwards: bool) {
    let field: id = *this.get_ivar("findField");
    let query: id = msg_send![field, stringValue];
    let view = active_view(this);
    if view == nil || !(*shell(this)).find_open || text(query).unwrap_or_default().is_empty() {
        open_find(this, sel!(openFind:), nil);
        return;
    }
    let case_sensitive = rc_core::store::Prefs::load().find_case;
    let config: id = msg_send![class!(WKFindConfiguration), new];
    let _: () = msg_send![config, setBackwards: if backwards { YES } else { NO }];
    let _: () = msg_send![config, setCaseSensitive: if case_sensitive { YES } else { NO }];
    let _: () = msg_send![config, setWraps: YES];
    let result_label: id = *this.get_ivar("findResult");
    let state = shell(this);
    (*state).find_serial += 1;
    let serial = (*state).find_serial;
    let done = ConcreteBlock::new(move |result: id| {
        if (*state).find_serial != serial {
            return;
        }
        let found: BOOL = msg_send![result, matchFound];
        set_text(result_label, if found == YES { "" } else { "Not found" });
    })
    .copy();
    let _: () = msg_send![view, findString: query
        withConfiguration: config completionHandler: &*done];
    let _: () = msg_send![config, release];
}

pub extern "C" fn open_find(this: &Object, _: Sel, _: id) {
    unsafe {
        (*shell(this)).find_open = true;
        layout(this);
        let field: id = *this.get_ivar("findField");
        let _: () = msg_send![field, selectText: nil];
    }
}

pub extern "C" fn find_next(this: &Object, _: Sel, _: id) {
    unsafe { find(this, false) }
}

pub extern "C" fn find_previous(this: &Object, _: Sel, _: id) {
    unsafe { find(this, true) }
}

/// Hide the bar without moving focus.
pub unsafe fn close_find_bar(this: &Object) {
    if !(*shell(this)).find_open {
        return;
    }
    (*shell(this)).find_open = false;
    (*shell(this)).find_serial += 1;
    set_text(*this.get_ivar("findResult"), "");
    // The bar closes on every tab switch, so a private query must not be left
    // behind for a normal tab. Clearing it always is simpler and safe.
    set_text(*this.get_ivar("findField"), "");
}

pub extern "C" fn close_find(this: &Object, _: Sel, _: id) {
    unsafe {
        focus_page(this);
        close_find_bar(this);
        layout(this);
    }
}

/// The find bar floats over the page's corner, so opening it moves nothing.
unsafe fn install_find_bar(content: id, controller: id) {
    let bar: id = msg_send![class!(NSView), alloc];
    let bar: id = msg_send![bar, initWithFrame: rect(0.0, 0.0, FIND_WIDTH, FIND_HEIGHT)];
    let field: id = msg_send![class!(NSTextField), alloc];
    let field: id = msg_send![field, initWithFrame: rect(14.0, 11.0, 200.0, 18.0)];
    let _: () = msg_send![field, setBordered: NO];
    let _: () = msg_send![field, setDrawsBackground: NO];
    let _: () = msg_send![field, setFocusRingType: 1usize]; // none
    let placeholder = string("Find on this page");
    let _: () = msg_send![field, setPlaceholderString: placeholder];
    let _: () = msg_send![field, setAccessibilityLabel: placeholder];
    let _: () = msg_send![placeholder, release];
    let _: () = msg_send![field, setDelegate: controller];
    let _: () = msg_send![bar, addSubview: field];
    let _: () = msg_send![field, release];
    let result = text_label("", 12.0);
    let _: () = msg_send![result, setFrame: rect(218.0, 12.0, 70.0, 16.0)];
    let _: () = msg_send![bar, addSubview: result];
    for (x, symbol, label, action) in [
        (292.0, "chevron.up", "Previous Match", sel!(findPrevious:)),
        (324.0, "chevron.down", "Next Match", sel!(findNext:)),
        (356.0, "xmark", "Close Find Bar", sel!(closeFind:)),
    ] {
        let button = symbol_button(rect(x, 6.0, 28.0, 28.0), symbol, label, controller, action);
        hover_style(button);
        let _: () = msg_send![bar, addSubview: button];
    }
    let sheet = glass::sheet(bar, FIND_HEIGHT / 2.0, true);
    let _: () = msg_send![bar, release];
    let _: () = msg_send![content, addSubview: sheet];
    (*controller).set_ivar("findBar", sheet);
    (*controller).set_ivar("findField", field);
    (*controller).set_ivar("findResult", result);
}

// ------------------------------------------------------------------ toolbar

unsafe fn install_toolbar(content: id, controller: id, width: f64) {
    let row: id = msg_send![class!(NSView), alloc];
    let row: id = msg_send![row, initWithFrame: rect(0.0, 0.0, width, layout::TOOLBAR_HEIGHT)];
    let _: () = msg_send![content, addSubview: row];
    let _: () = msg_send![row, release];
    (*controller).set_ivar("toolbarRow", row);
    let pill: id = msg_send![class!(NSView), alloc];
    let pill: id = msg_send![pill, initWithFrame: rect(0.0, 0.0, 400.0, OMNIBOX_HEIGHT)];
    for (parent, ivar, symbol, label, action) in [
        (row, "backButton", "arrow.left", "Back", sel!(back:)),
        (
            row,
            "forwardButton",
            "arrow.right",
            "Forward",
            sel!(forward:),
        ),
        (
            row,
            "reloadButton",
            "arrow.clockwise",
            "Reload",
            sel!(reloadOrStop:),
        ),
        (row, "homeButton", "house", "Home", sel!(goHome:)),
        (
            row,
            "downloadsButton",
            "arrow.down.to.line",
            "Downloads",
            sel!(showDownloads:),
        ),
        (
            row,
            "profileButton",
            "person.crop.circle",
            "Profile",
            sel!(showProfileMenu:),
        ),
        (
            row,
            "menuButton",
            "ellipsis",
            "Customize and Control RustChrome",
            sel!(showMainMenu:),
        ),
        (
            pill,
            "siteButton",
            "lock",
            "Site Information",
            sel!(showSiteMenu:),
        ),
        (
            pill,
            "keyButton",
            "key",
            "Saved Passwords",
            sel!(showLogins:),
        ),
        (
            pill,
            "bookmarkButton",
            "star",
            "Bookmark This Page",
            sel!(toggleBookmark:),
        ),
    ] {
        let button = symbol_button(
            rect(0.0, 0.0, 32.0, 32.0),
            symbol,
            label,
            controller,
            action,
        );
        hover_style(button);
        let _: () = msg_send![parent, addSubview: button];
        (*controller).set_ivar(ivar, button);
    }
    let key: id = *(*controller).get_ivar("keyButton");
    let _: () = msg_send![key, setHidden: YES];
    profiles::refresh_button(&*controller);

    let address: id = msg_send![address_class(), alloc];
    let address: id = msg_send![address, initWithFrame: rect(36.0, 7.0, 300.0, 18.0)];
    let _: () = msg_send![address, setBordered: NO];
    let _: () = msg_send![address, setDrawsBackground: NO];
    let _: () = msg_send![address, setFocusRingType: 1usize]; // the pill has its own
    let font: id = msg_send![class!(NSFont), systemFontOfSize: 13.5f64];
    let _: () = msg_send![address, setFont: font];
    let cell: id = msg_send![address, cell];
    let _: () = msg_send![cell, setUsesSingleLineMode: YES];
    let _: () = msg_send![cell, setScrollable: YES];
    let placeholder = string("Search or type a web address");
    let _: () = msg_send![address, setPlaceholderString: placeholder];
    let _: () = msg_send![placeholder, release];
    set_label(address, "Address and Search");
    let _: () = msg_send![address, setDelegate: controller];
    let _: () = msg_send![pill, addSubview: address];
    let _: () = msg_send![address, release];
    (*controller).set_ivar("address", address);
    let sheet = glass::sheet(pill, OMNIBOX_HEIGHT / 2.0, false);
    let _: () = msg_send![pill, release];
    let _: () = msg_send![row, addSubview: sheet];
    (*controller).set_ivar("omnibox", sheet);

    let clear: id = msg_send![class!(NSColor), clearColor];
    let ring = filled_box(
        rect(0.0, 0.0, 400.0, OMNIBOX_HEIGHT),
        clear,
        OMNIBOX_HEIGHT / 2.0,
    );
    let accent: id = msg_send![class!(NSColor), keyboardFocusIndicatorColor];
    let _: () = msg_send![ring, setBorderWidth: 2.0f64];
    let _: () = msg_send![ring, setBorderColor: accent];
    let _: () = msg_send![ring, setHidden: YES];
    // Behind the pill, so that clicks reach the field.
    let _: () = msg_send![row, addSubview: ring positioned: -1isize relativeTo: sheet];
    (*controller).set_ivar("omniboxRing", ring);

    let (short, long) = if profiles::is_guest() {
        ("Guest", "Guest Browsing")
    } else {
        ("Private", "Private Browsing")
    };
    let badge = text_label(short, 12.0);
    set_label(badge, long);
    let _: () = msg_send![row, addSubview: badge];
    (*controller).set_ivar("privateBadge", badge);
}

/// The window's own title bar holds the tabs. An empty toolbar makes macOS
/// centre the window's buttons on their row.
unsafe fn install_title_bar(window: id) {
    let identifier = string("RustChromeTitleBar");
    let toolbar: id = msg_send![class!(NSToolbar), alloc];
    let toolbar: id = msg_send![toolbar, initWithIdentifier: identifier];
    let _: () = msg_send![identifier, release];
    let _: () = msg_send![window, setToolbar: toolbar];
    let _: () = msg_send![toolbar, release];
    let _: () = msg_send![window, setToolbarStyle: 4isize]; // unified, compact
    let _: () = msg_send![window, setTitleVisibility: 1isize]; // hidden
    let _: () = msg_send![window, setTitlebarAppearsTransparent: YES];
    let _: () = msg_send![window, setTitlebarSeparatorStyle: 1isize]; // none
}

/// Full screen has no window buttons, and its own title bar would cover the tabs.
unsafe fn set_full_screen(this: &Object, on: bool) {
    (*shell(this)).full_screen = on;
    let window: id = *this.get_ivar("window");
    let toolbar: id = msg_send![window, toolbar];
    let _: () = msg_send![toolbar, setVisible: if on { NO } else { YES }];
    layout(this);
}

pub extern "C" fn will_enter_full_screen(this: &Object, _: Sel, _: id) {
    unsafe { set_full_screen(this, true) }
}

pub extern "C" fn did_exit_full_screen(this: &Object, _: Sel, _: id) {
    unsafe { set_full_screen(this, false) }
}

/// A menu item that turns a setting on or off, with a check mark.
unsafe fn setting_item(menu: id, title: &str, key: &str, on: bool, controller: id) {
    let item = menu_item(menu, title, "", 0, sel!(settingChanged:), controller);
    let key = string(key);
    let _: () = msg_send![item, setIdentifier: key];
    let _: () = msg_send![key, release];
    let _: () = msg_send![item, setState: isize::from(on)];
}

/// The ⋮ menu.
pub unsafe fn main_menu(this: &Object) -> id {
    let controller = this as *const Object as id;
    let menu: id = msg_send![class!(NSMenu), new];
    let _: () = msg_send![menu, setAutoenablesItems: NO];
    let add = |title: &str, key: &str, modifiers: usize, action: Sel| {
        menu_item(menu, title, key, modifiers, action, controller);
    };
    add("New Tab", "t", COMMAND, sel!(newTab:));
    add(
        "New Private Tab",
        "N",
        COMMAND | SHIFT,
        sel!(newPrivateTab:),
    );
    add(
        "Reopen Closed Tab",
        "T",
        COMMAND | SHIFT,
        sel!(reopenClosedTab:),
    );
    separator(menu);
    add("Downloads", "", 0, sel!(showDownloads:));
    add("Passwords…", "", 0, sel!(managePasswords:));
    add("Clear Browsing Data…", "", 0, sel!(clearBrowsingData:));
    separator(menu);
    let state = &*shell(this);
    setting_item(
        menu,
        "Show Bookmarks Bar",
        "show_bookmarks",
        state.show_favourites,
        controller,
    );
    setting_item(
        menu,
        "Show Resource Usage",
        "show_resources",
        state.prefs.show_resources,
        controller,
    );
    separator(menu);
    add("Zoom In", "+", COMMAND, sel!(zoomIn:));
    add("Zoom Out", "-", COMMAND, sel!(zoomOut:));
    add("Actual Size", "0", COMMAND, sel!(zoomReset:));
    separator(menu);
    add("Find…", "f", COMMAND, sel!(openFind:));
    add("Print…", "p", COMMAND, sel!(printPage:));
    separator(menu);
    add("Settings…", ",", COMMAND, sel!(openSettings:));
    msg_send![menu, autorelease]
}

pub extern "C" fn show_main_menu(this: &Object, _: Sel, sender: id) {
    unsafe {
        let _: BOOL = msg_send![main_menu(this), popUpMenuPositioningItem: nil
            atLocation: NSPoint::new(0.0, -4.0) inView: sender];
    }
}

pub extern "C" fn show_downloads(this: &Object, _: Sel, _: id) {
    unsafe {
        let menu: id = *this.get_ivar("downloadsMenu");
        let button: id = *this.get_ivar("downloadsButton");
        let _: BOOL = msg_send![menu, popUpMenuPositioningItem: nil
            atLocation: NSPoint::new(0.0, -4.0) inView: button];
    }
}

/// Create every view and menu around the page.
pub unsafe fn install(app: id, window: id, content: id, controller: id) {
    let bounds: NSRect = msg_send![content, bounds];
    let width = bounds.size.width;

    let _: () = msg_send![content, addSubview: glass::backdrop(bounds)];
    let surface = filled_box(rect(0.0, 0.0, width, 74.0), glass::surface(), 0.0);
    let _: () = msg_send![content, addSubview: surface];
    (*controller).set_ivar("surface", surface);

    let tabs: id = msg_send![class!(NSTabView), alloc];
    let tabs: id = msg_send![tabs, initWithFrame: bounds];
    let _: () = msg_send![tabs, setTabViewType: 6usize]; // no tabs, no border
    let _: () = msg_send![content, addSubview: tabs];
    let _: () = msg_send![tabs, release];
    (*controller).set_ivar("tabs", tabs);

    let favourites: id = msg_send![class!(NSView), alloc];
    let favourites: id = msg_send![favourites, initWithFrame:
        rect(0.0, 0.0, width, layout::FAVOURITES_HEIGHT)];
    let _: () = msg_send![favourites, setClipsToBounds: YES];
    let _: () = msg_send![content, addSubview: favourites];
    let _: () = msg_send![favourites, release];
    (*controller).set_ivar("favourites", favourites);

    tab_strip::install(content, controller, width);
    install_toolbar(content, controller, width);
    settings::install(content, controller);
    let line: id = msg_send![class!(NSColor), separatorColor];
    let line = filled_box(rect(0.0, 0.0, 1.0, 10.0), line, 0.0);
    let _: () = msg_send![content, addSubview: line];
    (*controller).set_ivar("settingsLine", line);

    let status = text_label("", 11.0);
    let _: () = msg_send![status, setFrame: rect(12.0, 4.0, width - 24.0, 16.0)];
    let _: () = msg_send![status, setAutoresizingMask: 2usize];
    let _: () = msg_send![status, setSelectable: YES];
    let secondary: id = msg_send![class!(NSColor), secondaryLabelColor];
    let _: () = msg_send![status, setTextColor: secondary];
    let explanation = string(
        "The browser and the WebKit processes that work for it. CPU can exceed 100% on several cores.",
    );
    let _: () = msg_send![status, setToolTip: explanation];
    let _: () = msg_send![status, setAccessibilityHelp: explanation];
    let _: () = msg_send![explanation, release];
    let _: () = msg_send![content, addSubview: status];
    (*controller).set_ivar("resourceLabel", status);

    let accent: id = msg_send![class!(NSColor), controlAccentColor];
    let progress = filled_box(rect(0.0, 0.0, 0.0, 2.0), accent, 0.0);
    let _: () = msg_send![progress, setHidden: YES];
    let _: () = msg_send![content, addSubview: progress];
    (*controller).set_ivar("progress", progress);

    // Last, so that it floats above the page.
    install_find_bar(content, controller);
    install_title_bar(window);
    install_menus(app, controller);
    refresh_favourites(&*controller);
    let _: () = msg_send![tabs, setDelegate: controller];
    layout(&*controller);
}

// -------------------------------------------------------------------- menus

pub unsafe fn menu_item(
    menu: id,
    title: &str,
    key: &str,
    modifiers: usize,
    action: Sel,
    target: id,
) -> id {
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
    item
}

/// A second shortcut for a command that is already visible in a menu.
unsafe fn hidden_shortcut(menu: id, key: &str, modifiers: usize, action: Sel, target: id) -> id {
    let item = menu_item(menu, "", key, modifiers, action, target);
    let _: () = msg_send![item, setHidden: YES];
    let _: () = msg_send![item, setAllowsKeyEquivalentWhenHidden: YES];
    item
}

pub unsafe fn separator(menu: id) {
    let item: id = msg_send![class!(NSMenuItem), separatorItem];
    let _: () = msg_send![menu, addItem: item];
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

/// A nil target sends these to whatever has focus.
unsafe fn add_edit_menu(bar: id) -> id {
    let menu = add_menu(bar, "Edit");
    menu_item(menu, "Undo", "z", COMMAND, sel!(undo:), nil);
    menu_item(menu, "Redo", "Z", COMMAND | SHIFT, sel!(redo:), nil);
    separator(menu);
    menu_item(menu, "Cut", "x", COMMAND, sel!(cut:), nil);
    menu_item(menu, "Copy", "c", COMMAND, sel!(copy:), nil);
    menu_item(menu, "Paste", "v", COMMAND, sel!(paste:), nil);
    menu_item(menu, "Select All", "a", COMMAND, sel!(selectAll:), nil);
    menu
}

/// The menu bar while the app only asks for a profile.
pub unsafe fn install_small_menus(app: id) {
    let bar: id = msg_send![class!(NSMenu), new];
    let menu = add_menu(bar, "RustChrome");
    menu_item(menu, "Quit RustChrome", "q", COMMAND, sel!(terminate:), app);
    add_edit_menu(bar);
    let menu = add_menu(bar, "Window");
    menu_item(menu, "Close", "w", COMMAND, sel!(performClose:), nil);
    let _: () = msg_send![app, setMainMenu: bar];
    let _: () = msg_send![bar, release];
}

unsafe fn install_menus(app: id, controller: id) {
    let bar: id = msg_send![class!(NSMenu), new];

    let menu = add_menu(bar, "RustChrome");
    menu_item(
        menu,
        "About RustChrome",
        "",
        0,
        sel!(orderFrontStandardAboutPanel:),
        app,
    );
    separator(menu);
    menu_item(
        menu,
        "Settings…",
        ",",
        COMMAND,
        sel!(openSettings:),
        controller,
    );
    separator(menu);
    menu_item(menu, "Hide RustChrome", "h", COMMAND, sel!(hide:), app);
    menu_item(
        menu,
        "Hide Others",
        "h",
        COMMAND | OPTION,
        sel!(hideOtherApplications:),
        app,
    );
    menu_item(menu, "Show All", "", 0, sel!(unhideAllApplications:), app);
    separator(menu);
    menu_item(menu, "Quit RustChrome", "q", COMMAND, sel!(terminate:), app);

    let menu = add_menu(bar, "File");
    for (title, key, modifiers, action) in [
        ("New Tab", "t", COMMAND, sel!(newTab:)),
        (
            "New Private Tab",
            "N",
            COMMAND | SHIFT,
            sel!(newPrivateTab:),
        ),
        ("New Normal Tab", "", 0, sel!(newNormalTab:)),
        (
            "Reopen Closed Tab",
            "T",
            COMMAND | SHIFT,
            sel!(reopenClosedTab:),
        ),
        ("Open Location…", "l", COMMAND, sel!(openLocation:)),
        ("Close Tab", "w", COMMAND, sel!(closeTab:)),
        ("Print…", "p", COMMAND, sel!(printPage:)),
    ] {
        menu_item(menu, title, key, modifiers, action, controller);
    }

    let menu = add_edit_menu(bar);
    separator(menu);
    for (title, key, modifiers, action) in [
        ("Find…", "f", COMMAND, sel!(openFind:)),
        ("Find Next", "g", COMMAND, sel!(findNext:)),
        ("Find Previous", "G", COMMAND | SHIFT, sel!(findPrevious:)),
    ] {
        menu_item(menu, title, key, modifiers, action, controller);
    }

    let menu = add_menu(bar, "View");
    for (title, key, modifiers, action) in [
        ("Reload", "r", COMMAND, sel!(reload:)),
        ("Stop", ".", COMMAND, sel!(stop:)),
        ("Actual Size", "0", COMMAND, sel!(zoomReset:)),
        ("Zoom In", "+", COMMAND, sel!(zoomIn:)),
        ("Zoom Out", "-", COMMAND, sel!(zoomOut:)),
        ("Show or Hide Resource Usage", "", 0, sel!(toggleStatus:)),
    ] {
        menu_item(menu, title, key, modifiers, action, controller);
    }
    hidden_shortcut(menu, "=", COMMAND, sel!(zoomIn:), controller);
    menu_item(
        menu,
        "Enter or Exit Full Screen",
        "f",
        COMMAND | CONTROL,
        sel!(toggleFullScreen:),
        nil,
    );

    let menu = add_menu(bar, "History");
    menu_item(menu, "Back", "[", COMMAND, sel!(back:), controller);
    menu_item(menu, "Forward", "]", COMMAND, sel!(forward:), controller);
    separator(menu);
    menu_item(
        menu,
        "Clear History…",
        "",
        0,
        sel!(clearHistory:),
        controller,
    );
    menu_item(
        menu,
        "Clear Browsing Data…",
        "\u{8}",
        COMMAND | SHIFT,
        sel!(clearBrowsingData:),
        controller,
    );
    separator(menu);
    let _: () = msg_send![menu, setDelegate: controller];
    (*controller).set_ivar("historyMenu", menu);

    let menu = add_menu(bar, "Bookmarks");
    menu_item(
        menu,
        "Add or Remove Bookmark",
        "d",
        COMMAND,
        sel!(toggleBookmark:),
        controller,
    );
    menu_item(
        menu,
        "Show or Hide Bookmarks Bar",
        "B",
        COMMAND | SHIFT,
        sel!(toggleFavourites:),
        controller,
    );
    separator(menu);
    let _: () = msg_send![menu, setDelegate: controller];
    (*controller).set_ivar("bookmarksMenu", menu);

    let menu = add_menu(bar, "Profiles");
    profiles::fill_menu(menu, COMMAND | SHIFT);

    let menu = add_menu(bar, "Downloads");
    let _: () = msg_send![menu, setDelegate: controller];
    (*controller).set_ivar("downloadsMenu", menu);
    empty_menu_item(menu, "No downloads");

    let menu = add_menu(bar, "Window");
    menu_item(
        menu,
        "Minimise",
        "m",
        COMMAND,
        sel!(performMiniaturize:),
        nil,
    );
    menu_item(menu, "Zoom", "", 0, sel!(performZoom:), nil);
    separator(menu);
    let backwards = CONTROL | SHIFT;
    menu_item(menu, "Next Tab", "\t", CONTROL, sel!(nextTab:), controller);
    menu_item(
        menu,
        "Previous Tab",
        "\t",
        backwards,
        sel!(previousTab:),
        controller,
    );
    hidden_shortcut(menu, "}", COMMAND | SHIFT, sel!(nextTab:), controller);
    hidden_shortcut(menu, "{", COMMAND | SHIFT, sel!(previousTab:), controller);
    for number in 1..=9isize {
        let key = number.to_string();
        let item = hidden_shortcut(menu, &key, COMMAND, sel!(selectNumberedTab:), controller);
        let _: () = msg_send![item, setTag: number];
    }

    let _: () = msg_send![app, setMainMenu: bar];
    let _: () = msg_send![bar, release];
}

unsafe fn update_downloads_menu(this: &Object, menu: id) {
    let tracker = download_tracker(this);
    let entries = (*tracker).entries().to_vec();
    let _: () = msg_send![menu, removeAllItems];
    if entries.is_empty() {
        empty_menu_item(menu, "No downloads");
    }
    for entry in entries.iter().rev() {
        let active = entry.status == crate::downloads::Status::Active;
        let item = menu_item(
            menu,
            &download_label(entry),
            "",
            0,
            sel!(cancelDownload:),
            this as *const Object as id,
        );
        let token: id = msg_send![class!(NSNumber), numberWithUnsignedLongLong: entry.token];
        let _: () = msg_send![item, setRepresentedObject: token];
        let _: () = msg_send![item, setEnabled: if active { YES } else { NO }];
    }
}

/// Rebuild the saved pages below a menu's fixed commands. AppKit also calls this
/// while looking for shortcuts, so problems are shown in the menu, not an alert.
pub extern "C" fn update_menu(this: &Object, _: Sel, menu: id) {
    unsafe {
        if menu == *this.get_ivar::<id>("downloadsMenu") {
            update_downloads_menu(this, menu);
            return;
        }
        let is_history = menu == *this.get_ivar::<id>("historyMenu");
        let fixed = if is_history {
            HISTORY_FIXED_ITEMS
        } else {
            BOOKMARKS_FIXED_ITEMS
        };
        while {
            let count: isize = msg_send![menu, numberOfItems];
            count > fixed
        } {
            let _: () = msg_send![menu, removeItemAtIndex: fixed];
        }
        if is_private(active_view(this)) {
            empty_menu_item(menu, "Unavailable in private tabs");
            return;
        }
        let pages = if is_history {
            recent_history()
        } else {
            crate::bookmarks::load(&rc_core::store::bookmarks_path()).map(|items| {
                items
                    .into_iter()
                    .map(|item| (item.title, item.url))
                    .collect()
            })
        };
        match pages {
            Ok(pages) if pages.is_empty() => empty_menu_item(
                menu,
                if is_history {
                    "No history"
                } else {
                    "No bookmarks"
                },
            ),
            Ok(pages) => {
                for (title, url) in pages {
                    saved_menu_item(menu, this as *const Object as id, &title, &url);
                }
            }
            Err(error) => {
                eprintln!("RustChrome: could not read saved pages: {error}");
                empty_menu_item(menu, "Saved pages could not be read");
            }
        }
    }
}

unsafe fn recent_history() -> std::io::Result<Vec<(String, String)>> {
    const SHOWN: usize = 100;
    let visits = crate::history::load(&crate::history::path())?;
    Ok(visits
        .into_iter()
        .rev()
        .take(SHOWN)
        .map(|visit| {
            let date: id = msg_send![class!(NSDate),
                dateWithTimeIntervalSince1970: visit.visited_at as f64];
            let date: id = msg_send![class!(NSDateFormatter), localizedStringFromDate: date
                dateStyle: 2usize timeStyle: 1usize];
            let date = text(date).unwrap_or_else(|| visit.visited_at.to_string());
            (format!("{} ({date})", visit.title), visit.url)
        })
        .collect())
}
