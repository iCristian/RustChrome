//! Tracker blocking, fingerprint protection, HTTPS upgrades and stored site data.

use super::*;
use crate::content_rules::{self, Sources};
use crate::mac_prefs::Fingerprint;
use rc_core::privacy::SessionSeed;
use rc_core::store::Prefs;

// ------------------------------------------------------------------- blocking

/// Compile the blocking rules and hand them to every tab. Pages asked for
/// before the first compilation ends wait for it, so none loads unprotected.
pub unsafe fn rebuild(this: &Object) {
    let prefs = Prefs::load();
    let filters = rc_core::filter::load_filters();
    let hosts = rc_core::filter::guard_hosts(&filters, prefs.block_ads, prefs.block_trackers);
    let source = content_rules::build(&Sources {
        hosts: &hosts,
        cosmetics: if prefs.block_ads {
            &filters.cosmetics
        } else {
            &[]
        },
        third_party_cookies: (*shell(this)).prefs.block_third_party_cookies,
        shields: &rc_core::filter::load_shields(),
    });
    let state = shell(this);
    (*state).rules_serial += 1;
    let serial = (*state).rules_serial;
    let controller = this as *const Object as id;
    let Some(source) = source else {
        use_rules(this, nil, None);
        return;
    };
    let done = ConcreteBlock::new(move |list: id, error: id| {
        let this = &*controller;
        if (*shell(this)).rules_serial != serial {
            return; // the settings changed again meanwhile
        }
        if list == nil {
            let reason: id = msg_send![error, localizedDescription];
            let reason = text(reason).unwrap_or_else(|| "unknown error".into());
            eprintln!("RustChrome: could not prepare the blocking rules: {reason}");
            // Older rules, if any, are better than none.
            use_rules(this, (*shell(this)).rules, Some(reason));
        } else {
            use_rules(this, list, None);
        }
    })
    .copy();
    let store = rule_store();
    let name = string("RustChrome");
    let source = string(&source);
    let _: () = msg_send![store, compileContentRuleListForIdentifier: name
        encodedContentRuleList: source completionHandler: &*done];
    let _: () = msg_send![name, release];
    let _: () = msg_send![source, release];
}

/// Compiled rules name the sites that are exempt, so they stay in our own folder.
unsafe fn rule_store() -> id {
    let folder = rc_core::data_dir().join("macos-rules");
    if let Err(error) = std::fs::create_dir_all(&folder) {
        eprintln!("RustChrome: could not create the rules folder: {error}");
    }
    let path = string(&folder.to_string_lossy());
    let url: id = msg_send![class!(NSURL), fileURLWithPath: path];
    let _: () = msg_send![path, release];
    msg_send![class!(WKContentRuleListStore), storeWithURL: url]
}

unsafe fn use_rules(this: &Object, list: id, error: Option<String>) {
    let state = shell(this);
    let previous = (*state).rules;
    if list != nil {
        let _: id = msg_send![list, retain];
    }
    (*state).rules = list;
    if previous != nil {
        let _: () = msg_send![previous, release];
    }
    (*state).rules_error = error;
    apply(this);
    (*state).rules_ready = true;
    for (view, url) in std::mem::take(&mut (*state).waiting) {
        if item_for_view(this, view) != nil {
            navigate(view, &url);
        }
    }
    let reload = std::mem::replace(&mut (*state).reload_with_rules, nil);
    if reload != nil && item_for_view(this, reload) != nil {
        let _: id = msg_send![reload, reload];
    }
    settings::refresh(this);
}

/// Update the open tabs. Pages that are already loaded keep what they started with.
pub unsafe fn apply(this: &Object) {
    let tabs: id = *this.get_ivar("tabs");
    let count: isize = msg_send![tabs, numberOfTabViewItems];
    for index in 0..count {
        let item: id = msg_send![tabs, tabViewItemAtIndex: index];
        let view: id = msg_send![item, view];
        let configuration: id = msg_send![view, configuration];
        let content: id = msg_send![configuration, userContentController];
        configure(this, content, is_private(view));
    }
}

/// Install the rules and scripts for one session. Pop-ups share their opener's.
pub unsafe fn configure(this: &Object, content: id, private: bool) {
    let state = &mut *shell(this);
    let _: () = msg_send![content, removeAllUserScripts];
    let _: () = msg_send![content, removeAllContentRuleLists];
    if state.rules != nil {
        let _: () = msg_send![content, addContentRuleList: state.rules];
    }
    let normal = state.seed;
    let seed = *state
        .seeds
        .entry(content as usize)
        // A private tab must not draw the same canvas as a normal one.
        .or_insert_with(|| if private { SessionSeed::new() } else { normal });
    let protect = match state.prefs.fingerprint {
        Fingerprint::Off => false,
        Fingerprint::Private => private,
        Fingerprint::All => true,
    };
    if protect {
        let page: id = msg_send![class!(WKContentWorld), pageWorld];
        let source = rc_core::privacy::antifp_js(seed, Prefs::load().strict);
        add_script(content, &source, 0, false, page);
    }
    round_buttons(content);
    passwords::watch(this, content);
}

/// WebKit draws a button with Apple's look until the page styles any part of it.
/// Then it falls back to a square with a raised edge, as in the nineties. This
/// replaces only that fallback: as a user style sheet it gives way to every rule
/// of the page, and buttons with a class, which sites design, keep their corners.
const BUTTONS: &str = "
button, input:is([type=button], [type=submit], [type=reset]) {
  border-style: solid; border-color: transparent;
}
button:not([class]), input:is([type=button], [type=submit], [type=reset]):not([class]) {
  border-radius: 6px;
}";

/// WebKit has no public way to add a user style sheet, so check for the private
/// one first. Without it, pages look as they do in any other WebKit app.
unsafe fn round_buttons(content: id) {
    let Some(class) = Class::get("_WKUserStyleSheet") else {
        return;
    };
    let init = sel!(initWithSource:forWKWebView:forMainFrameOnly:includeMatchPatternStrings:excludeMatchPatternStrings:baseURL:level:contentWorld:);
    let creates: BOOL = msg_send![class, instancesRespondToSelector: init];
    let mut supported = creates == YES;
    for selector in [sel!(_addUserStyleSheet:), sel!(_removeAllUserStyleSheets)] {
        let known: BOOL = msg_send![content, respondsToSelector: selector];
        supported &= known == YES;
    }
    if !supported {
        return;
    }
    let _: () = msg_send![content, _removeAllUserStyleSheets];
    let source = string(BUTTONS);
    let world: id = msg_send![class!(WKContentWorld), pageWorld];
    let sheet: id = msg_send![class, alloc];
    let sheet: id = msg_send![sheet, initWithSource: source forWKWebView: nil
        forMainFrameOnly: NO includeMatchPatternStrings: nil excludeMatchPatternStrings: nil
        baseURL: nil level: 0isize contentWorld: world];
    let _: () = msg_send![content, _addUserStyleSheet: sheet];
    let _: () = msg_send![sheet, release];
    let _: () = msg_send![source, release];
}

pub unsafe fn add_script(content: id, source: &str, time: isize, main_only: bool, world: id) {
    let source = string(source);
    let script: id = msg_send![class!(WKUserScript), alloc];
    let script: id = msg_send![script, initWithSource: source injectionTime: time
        forMainFrameOnly: if main_only { YES } else { NO } inContentWorld: world];
    let _: () = msg_send![content, addUserScript: script];
    let _: () = msg_send![script, release];
    let _: () = msg_send![source, release];
}

/// Try HTTPS first for plain addresses. WebKit goes back to HTTP by itself when
/// the site has no HTTPS. Needs macOS 15.2.
pub unsafe fn prefer_https(this: &Object, preferences: id) {
    let selector = sel!(setPreferredHTTPSNavigationPolicy:);
    let supported: BOOL = msg_send![preferences, respondsToSelector: selector];
    if supported == YES {
        let policy = isize::from((*shell(this)).prefs.https_first);
        let _: () = msg_send![preferences, setPreferredHTTPSNavigationPolicy: policy];
    }
}

// ------------------------------------------------------------------ site menu

unsafe fn site_host(this: &Object) -> Option<String> {
    let url = page_url(this, active_view(this))?;
    rc_core::features::host_of(&url).filter(|_| crate::navigation::is_web(&url))
}

pub extern "C" fn show_site_menu(this: &Object, _: Sel, sender: id) {
    unsafe {
        let Some(host) = site_host(this) else {
            return;
        };
        let view = active_view(this);
        let controller = this as *const Object as id;
        let menu: id = msg_send![class!(NSMenu), new];
        let _: () = msg_send![menu, setAutoenablesItems: NO];
        let url = page_url(this, view).unwrap_or_default();
        let all_secure: BOOL = msg_send![view, hasOnlySecureContent];
        empty_menu_item(
            menu,
            if (*tab_state(this, view)).failed_url.is_some() {
                tr("This page did not load")
            } else if !url.starts_with("https:") {
                tr("Not secure: others on the network can read this page")
            } else if all_secure == YES {
                tr("Connection is encrypted")
            } else {
                tr("Encrypted, but some content on the page is not")
            },
        );
        if (*shell(this)).rules_error.is_some() {
            empty_menu_item(menu, tr("Blocking is not working: see Settings"));
        }
        chrome::separator(menu);
        let prefs = Prefs::load();
        let blocking = prefs.block_ads
            || prefs.block_trackers
            || (*shell(this)).prefs.block_third_party_cookies;
        let on = rc_core::filter::shield_enabled(&rc_core::filter::load_shields(), &host, true);
        let shield = chrome::menu_item(
            menu,
            &say!("Block Trackers on {}", host),
            "",
            0,
            sel!(toggleShield:),
            controller,
        );
        let _: () = msg_send![shield, setState: isize::from(on && blocking)];
        // The exception is saved on disk, and with it the site's name.
        let allowed = blocking && !is_private(view) && content_rules::plain_host(&host);
        let _: () = msg_send![shield, setEnabled: if allowed { YES } else { NO }];
        chrome::menu_item(
            menu,
            &say!("Clear Cookies and Data of {}…", host),
            "",
            0,
            sel!(clearSiteData:),
            controller,
        );
        chrome::separator(menu);
        chrome::menu_item(
            menu,
            tr("Privacy Settings…"),
            "",
            0,
            sel!(openSettings:),
            controller,
        );
        let _: BOOL = msg_send![menu, popUpMenuPositioningItem: nil
            atLocation: NSPoint::new(0.0, -6.0) inView: sender];
        let _: () = msg_send![menu, release];
    }
}

pub extern "C" fn toggle_shield(this: &Object, _: Sel, _: id) {
    unsafe {
        let view = active_view(this);
        let Some(host) = site_host(this).filter(|_| !is_private(view)) else {
            return;
        };
        let mut shields = rc_core::filter::load_shields();
        let on = rc_core::filter::shield_enabled(&shields, &host, true);
        content_rules::set_shield(&mut shields, &host, !on);
        if let Err(error) = rc_core::filter::save_shields(&shields) {
            report_error("Could not save the site's setting", &error);
            return;
        }
        (*shell(this)).reload_with_rules = view;
        rebuild(this);
    }
}

// ------------------------------------------------------------------ site data

pub unsafe fn ask(title: &str, details: &str, action: &str, accessory: id) -> bool {
    let alert: id = msg_send![class!(NSAlert), new];
    let title = string(title);
    let details = string(details);
    let _: () = msg_send![alert, setMessageText: title];
    let _: () = msg_send![alert, setInformativeText: details];
    let _: () = msg_send![title, release];
    let _: () = msg_send![details, release];
    for label in [tr("Cancel"), action] {
        let label = string(label);
        let _: id = msg_send![alert, addButtonWithTitle: label];
        let _: () = msg_send![label, release];
    }
    if accessory != nil {
        let _: () = msg_send![alert, setAccessoryView: accessory];
    }
    let response: isize = msg_send![alert, runModal];
    let _: () = msg_send![alert, release];
    response == 1001
}

pub unsafe fn confirm(title: &str, details: &str, action: &str) -> bool {
    ask(title, details, action, nil)
}

pub extern "C" fn clear_site_data(this: &Object, _: Sel, _: id) {
    unsafe {
        let view = active_view(this);
        let Some(host) = site_host(this) else {
            return;
        };
        if !confirm(
            &say!("Clear cookies and data of {}?", host),
            tr("You will be signed out of this site. Related subdomains are included."),
            tr("Clear"),
        ) {
            return;
        }
        let configuration: id = msg_send![view, configuration];
        let store: id = msg_send![configuration, websiteDataStore];
        let controller = this as *const Object as id;
        remove_site_data(store, host, move || {
            // The tab may have been closed in the meantime.
            if item_for_view(&*controller, view) != nil {
                let _: id = msg_send![view, reload];
            }
        });
    }
}

/// WebKit groups data by registrable domain, such as `example.co.uk`.
pub unsafe fn remove_site_data(store: id, host: String, done: impl Fn() + Clone + 'static) {
    let types: id = msg_send![class!(WKWebsiteDataStore), allWebsiteDataTypes];
    // A private tab's store goes away with the tab, so hold on to it until the end.
    let _: id = msg_send![store, retain];
    let kept = std::rc::Rc::new(RetainedObject(store));
    let found = ConcreteBlock::new(move |records: id| {
        let ours: id = msg_send![class!(NSMutableArray), array];
        let count: usize = msg_send![records, count];
        for index in 0..count {
            let record: id = msg_send![records, objectAtIndex: index];
            let name: id = msg_send![record, displayName];
            let name = text(name).unwrap_or_default();
            if !name.is_empty() && (host == name || host.ends_with(&format!(".{name}"))) {
                let _: () = msg_send![ours, addObject: record];
            }
        }
        let done = done.clone();
        let kept = kept.clone();
        let finished = ConcreteBlock::new(move || {
            let _store = &kept;
            done();
        })
        .copy();
        let _: () = msg_send![store, removeDataOfTypes: types
            forDataRecords: ours completionHandler: &*finished];
    })
    .copy();
    let _: () = msg_send![store, fetchDataRecordsOfTypes: types completionHandler: &*found];
}

/// Remove everything sites have stored in normal tabs.
pub unsafe fn remove_all_data(cache_only: bool, done: impl Fn() + 'static) {
    let types: id = if cache_only {
        let names = [
            string("WKWebsiteDataTypeDiskCache"),
            string("WKWebsiteDataTypeMemoryCache"),
        ];
        let types: id = msg_send![class!(NSSet), setWithObjects: names.as_ptr() count: names.len()];
        for name in names {
            let _: () = msg_send![name, release];
        }
        types
    } else {
        msg_send![class!(WKWebsiteDataStore), allWebsiteDataTypes]
    };
    let since: id = msg_send![class!(NSDate), distantPast];
    let finished = ConcreteBlock::new(done).copy();
    let _: () = msg_send![normal_store(), removeDataOfTypes: types
        modifiedSince: since completionHandler: &*finished];
}

pub extern "C" fn clear_browsing_data(this: &Object, _: Sel, _: id) {
    unsafe {
        let choices: id = msg_send![class!(NSView), alloc];
        let choices: id = msg_send![choices, initWithFrame: chrome::rect(0.0, 0.0, 280.0, 72.0)];
        let mut boxes = [nil; 3];
        for (index, (label, checked)) in [
            (tr("Browsing history"), true),
            (tr("Cookies and site data (signs you out)"), true),
            (tr("Cached images and files"), true),
        ]
        .into_iter()
        .enumerate()
        {
            let label = string(label);
            let button: id = msg_send![class!(NSButton), checkboxWithTitle: label
                target: nil action: std::ptr::null::<c_void>()];
            let _: () = msg_send![label, release];
            let _: () = msg_send![button, setState: isize::from(checked)];
            let _: () = msg_send![button, setFrame:
                chrome::rect(0.0, 48.0 - 24.0 * index as f64, 280.0, 22.0)];
            let _: () = msg_send![choices, addSubview: button];
            boxes[index] = button;
        }
        let confirmed = ask(
            tr("Clear browsing data?"),
            tr("Bookmarks, downloads and saved passwords are kept."),
            tr("Clear Data"),
            choices,
        );
        let checked = boxes.map(|button| {
            let state: isize = msg_send![button, state];
            confirmed && state == 1
        });
        let _: () = msg_send![choices, release];
        let [history, data, cache] = checked;
        if history {
            if let Err(error) = crate::history::clear_if_confirmed(&crate::history::path(), true) {
                report_error("Could not clear history", &error);
            }
            (*shell(this)).closed.closed.clear();
        }
        if data || cache {
            remove_all_data(!data, || {});
        }
    }
}

/// Quitting waits for the data to go, but not forever.
pub extern "C" fn should_terminate(this: &Object, _: Sel, app: id) -> usize {
    unsafe {
        if !(*shell(this)).prefs.clear_on_quit {
            return 1; // now
        }
        remove_all_data(false, move || {
            let _: () = msg_send![app, replyToApplicationShouldTerminate: YES];
        });
        let mode = string("NSModalPanelRunLoopMode");
        let modes: id = msg_send![class!(NSArray), arrayWithObject: mode];
        let _: () = msg_send![this as *const Object as id, performSelector: sel!(stopWaiting:)
            withObject: app afterDelay: 5.0f64 inModes: modes];
        let _: () = msg_send![mode, release];
        2 // later
    }
}

pub extern "C" fn stop_waiting(_: &Object, _: Sel, app: id) {
    eprintln!("RustChrome: website data was not cleared in time");
    unsafe {
        let _: () = msg_send![app, replyToApplicationShouldTerminate: YES];
    }
}

/// Keep other accounts on this Mac out of the browser's files. `~/Library` is
/// already private; the shared data folder was not.
pub fn tighten_permissions() {
    use std::os::unix::fs::PermissionsExt;
    let restrict = |path: &std::path::Path, mode: u32| match std::fs::metadata(path) {
        Ok(found) if found.permissions().mode() & 0o077 != 0 => {
            if let Err(error) =
                std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))
            {
                eprintln!("RustChrome: could not protect {}: {error}", path.display());
            }
        }
        _ => {}
    };
    restrict(&rc_core::data_dir(), 0o700);
    let Some(home) = std::env::var_os("HOME") else {
        return;
    };
    let library = std::path::Path::new(&home).join("Library");
    let identifier = unsafe { cache::app_name() };
    restrict(&library.join("WebKit").join(&identifier), 0o700);
    let cookies = format!("{identifier}.binarycookies");
    restrict(&library.join("HTTPStorages").join(cookies), 0o600);
}
