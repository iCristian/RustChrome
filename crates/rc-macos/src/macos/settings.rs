//! The settings panel at the side of the window, and the one place where a
//! setting changes, whichever menu or control asked for it.

use super::chrome::{rect, text_button, text_label};
use super::*;
use crate::layout::SETTINGS_WIDTH;
use crate::mac_prefs::Fingerprint;
use rc_core::store::Prefs;

#[derive(Clone, Copy, Default, PartialEq)]
pub enum Panel {
    #[default]
    Closed,
    Settings,
    Passwords,
}

const MARGIN: f64 = 18.0;
const INNER: f64 = SETTINGS_WIDTH - 2.0 * MARGIN;
const ZOOMS: [f64; 8] = [0.75, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0];

// ------------------------------------------------------------------- changing

/// Save a macOS-only setting. Returns whether it worked.
pub unsafe fn change(this: &Object, edit: impl FnOnce(&mut MacPrefs)) -> bool {
    match crate::mac_prefs::update(edit) {
        Ok(prefs) => {
            (*shell(this)).prefs = prefs;
            true
        }
        Err(error) => {
            report_error("Could not save the setting", &error);
            false
        }
    }
}

/// Change a setting by name and bring the browser in line with it.
pub unsafe fn set(this: &Object, key: &str, value: &str) {
    let on = value == "true";
    let saved = match key {
        "appearance" => change(this, |prefs| {
            prefs.appearance = match value {
                "light" => Appearance::Light,
                "dark" => Appearance::Dark,
                _ => Appearance::System,
            }
        }),
        "language" => change(this, |prefs| {
            prefs.language = crate::language::Choice::from_code(value);
        }),
        "fingerprint" => change(this, |prefs| {
            prefs.fingerprint = match value {
                "all" => Fingerprint::All,
                "off" => Fingerprint::Off,
                _ => Fingerprint::Private,
            }
        }),
        "home" => {
            let engine = Prefs::load().engine;
            let home = if value.trim().is_empty() {
                Some(crate::mac_prefs::DEFAULT_HOME.to_owned())
            } else {
                crate::navigation::address(value, &engine)
            };
            match home {
                Some(home) => change(this, |prefs| prefs.home = home),
                None => {
                    let _: () = msg_send![class!(NSSound), beep];
                    false
                }
            }
        }
        "show_resources" => change(this, |prefs| prefs.show_resources = on),
        "https_first" => change(this, |prefs| prefs.https_first = on),
        "third_party_cookies" => change(this, |prefs| prefs.block_third_party_cookies = on),
        "clear_on_quit" => change(this, |prefs| prefs.clear_on_quit = on),
        "check_updates" => change(this, |prefs| prefs.check_updates = on),
        "offer_passwords" => change(this, |prefs| prefs.offer_passwords = on),
        _ => {
            let json = match key {
                "engine" => value.into(),
                "zoom" => value.parse::<f64>().unwrap_or(1.0).into(),
                _ => on.into(),
            };
            Prefs::update(key, &json)
                .inspect_err(|error| report_error("Could not save the setting", error))
                .is_ok()
        }
    };
    if saved {
        match key {
            "appearance" => apply_appearance(this),
            "language" => {
                languages::apply((*shell(this)).prefs.language);
                chrome::set_texts(this);
                profiles::rebuild_window();
            }
            "show_bookmarks" => {
                (*shell(this)).show_favourites = on;
                chrome::refresh_favourites(this);
            }
            "block_trackers" | "block_ads" | "third_party_cookies" => privacy::rebuild(this),
            "fingerprint" | "strict" | "offer_passwords" => privacy::apply(this),
            "show_resources" => update_resources(this, sel!(updateResources:), nil),
            _ => {}
        }
    }
    chrome::layout(this);
    refresh(this);
}

pub unsafe fn apply_appearance(this: &Object) {
    let name = match (*shell(this)).prefs.appearance {
        Appearance::System => None,
        Appearance::Light => Some("NSAppearanceNameAqua"),
        Appearance::Dark => Some("NSAppearanceNameDarkAqua"),
    };
    let appearance: id = match name {
        Some(name) => {
            let name = string(name);
            let appearance: id = msg_send![class!(NSAppearance), appearanceNamed: name];
            let _: () = msg_send![name, release];
            appearance
        }
        None => nil,
    };
    let app: id = msg_send![class!(NSApplication), sharedApplication];
    let _: () = msg_send![app, setAppearance: appearance];
}

/// Every control in the panel, and the matching menu commands, end up here. The
/// setting's name is the sender's identifier.
pub extern "C" fn control_changed(this: &Object, _: Sel, sender: id) {
    unsafe {
        let key: id = msg_send![sender, identifier];
        let Some(key) = text(key) else { return };
        let is = |class: &Class| -> bool {
            let result: BOOL = msg_send![sender, isKindOfClass: class];
            result == YES
        };
        let value = if is(class!(NSPopUpButton)) {
            let item: id = msg_send![sender, selectedItem];
            let value: id = msg_send![item, representedObject];
            text(value)
        } else if is(class!(NSTextField)) {
            let value: id = msg_send![sender, stringValue];
            text(value)
        } else if is(class!(NSMenuItem)) {
            let state: isize = msg_send![sender, state];
            Some((state != 1).to_string())
        } else {
            let state: isize = msg_send![sender, state];
            Some((state == 1).to_string())
        };
        if let Some(value) = value {
            set(this, &key, &value);
        }
    }
}

// --------------------------------------------------------------------- panel

/// Builds the panel from the top down.
struct Builder {
    page: id,
    controller: id,
    y: f64,
}

impl Builder {
    unsafe fn add(&mut self, view: id, x: f64, width: f64, height: f64) {
        let _: () = msg_send![view, setFrame: rect(x, self.y, width, height)];
        let _: () = msg_send![self.page, addSubview: view];
    }

    unsafe fn heading(&mut self, title: &str) {
        self.y += 14.0;
        let label = text_label(title, 13.0);
        let font: id = msg_send![class!(NSFont), boldSystemFontOfSize: 13.0f64];
        let _: () = msg_send![label, setFont: font];
        self.add(label, MARGIN, INNER, 18.0);
        self.y += 28.0;
    }

    /// Smaller text that wraps.
    unsafe fn note(&mut self, value: &str) {
        let value = string(value);
        let label: id = msg_send![class!(NSTextField), wrappingLabelWithString: value];
        let _: () = msg_send![value, release];
        let font: id = msg_send![class!(NSFont), systemFontOfSize: 11.0f64];
        let _: () = msg_send![label, setFont: font];
        let colour: id = msg_send![class!(NSColor), secondaryLabelColor];
        let _: () = msg_send![label, setTextColor: colour];
        let _: () = msg_send![label, setPreferredMaxLayoutWidth: INNER];
        let cell: id = msg_send![label, cell];
        let fitted: NSSize = msg_send![cell, cellSizeForBounds: rect(0.0, 0.0, INNER, 1000.0)];
        self.add(label, MARGIN, INNER, fitted.height);
        self.y += fitted.height + 10.0;
    }

    unsafe fn name(&self, control: id, key: &str, title: &str) {
        let key = string(key);
        let title = string(title);
        let _: () = msg_send![control, setIdentifier: key];
        let _: () = msg_send![control, setAccessibilityLabel: title];
        let _: () = msg_send![control, setTarget: self.controller];
        let _: () = msg_send![control, setAction: sel!(settingChanged:)];
        let _: () = msg_send![key, release];
        let _: () = msg_send![title, release];
    }

    unsafe fn toggle(&mut self, key: &str, title: &str, on: bool) -> id {
        let label = text_label(title, 13.0);
        self.add(label, MARGIN, INNER - 50.0, 18.0);
        let switch: id = msg_send![class!(NSSwitch), new];
        let _: () = msg_send![switch, setControlSize: 1usize]; // small
        let _: () = msg_send![switch, setState: isize::from(on)];
        self.name(switch, key, title);
        let size: NSSize = msg_send![switch, fittingSize];
        self.y -= 3.0; // centred on the label
        self.add(switch, MARGIN + INNER - size.width, size.width, size.height);
        let _: () = msg_send![switch, release];
        self.y += 31.0;
        switch
    }

    /// A menu beside its title.
    unsafe fn choice(&mut self, key: &str, title: &str, options: &[(&str, &str)], current: &str) {
        let label = text_label(title, 13.0);
        self.y += 3.0;
        self.add(label, MARGIN, 130.0, 18.0);
        self.y -= 3.0;
        self.menu(key, title, options, current, 134.0);
    }

    /// A menu below its title, for longer options.
    unsafe fn wide_choice(
        &mut self,
        key: &str,
        title: &str,
        options: &[(&str, &str)],
        current: &str,
    ) {
        self.add(text_label(title, 13.0), MARGIN, INNER, 18.0);
        self.y += 23.0;
        self.menu(key, title, options, current, 0.0);
    }

    unsafe fn menu(
        &mut self,
        key: &str,
        title: &str,
        options: &[(&str, &str)],
        current: &str,
        indent: f64,
    ) {
        let menu: id = msg_send![class!(NSPopUpButton), alloc];
        let menu: id = msg_send![menu, initWithFrame: rect(0.0, 0.0, 100.0, 26.0) pullsDown: NO];
        for (value, title) in options {
            let name = string(title);
            let _: () = msg_send![menu, addItemWithTitle: name];
            let _: () = msg_send![name, release];
            let item: id = msg_send![menu, lastItem];
            let object = string(value);
            let _: () = msg_send![item, setRepresentedObject: object];
            let _: () = msg_send![object, release];
            if *value == current {
                let _: () = msg_send![menu, selectItem: item];
            }
        }
        chrome::capsule_shape(menu);
        self.name(menu, key, title);
        self.add(menu, MARGIN + indent, INNER - indent, 26.0);
        let _: () = msg_send![menu, release];
        self.y += 34.0;
    }

    unsafe fn field(&mut self, key: &str, title: &str, value: &str) {
        let label = text_label(title, 13.0);
        self.y += 3.0;
        self.add(label, MARGIN, 100.0, 18.0);
        self.y -= 3.0;
        let field: id = msg_send![class!(NSTextField), new];
        set_text(field, value);
        let cell: id = msg_send![field, cell];
        let _: () = msg_send![cell, setUsesSingleLineMode: YES];
        let _: () = msg_send![cell, setScrollable: YES];
        let _: () = msg_send![cell, setSendsActionOnEndEditing: YES];
        self.name(field, key, title);
        self.add(field, MARGIN + 104.0, INNER - 104.0, 24.0);
        let _: () = msg_send![field, release];
        self.y += 34.0;
    }

    unsafe fn button(&mut self, title: &str, action: Sel, x: f64, width: f64) -> id {
        let button = text_button(rect(0.0, 0.0, 1.0, 1.0), title, self.controller, action);
        chrome::push_style(button);
        self.add(button, x, width, 28.0);
        button
    }

    unsafe fn wide_button(&mut self, title: &str, action: Sel) {
        self.button(title, action, MARGIN, INNER);
        self.y += 36.0;
    }
}

unsafe fn build_settings(this: &Object, page: &mut Builder) {
    let shared = Prefs::load();
    let state = &*shell(this);
    let prefs = &state.prefs;

    page.heading(tr("Profile"));
    page.y += 2.0;
    let manage = page.button(tr("Manage Profiles…"), sel!(showProfiles:), MARGIN, INNER);
    let _: () = msg_send![manage, setTarget: profiles::manager()];
    page.y += 36.0;

    build_updates(this, page);

    page.heading(tr("Language"));
    page.choice(
        "language",
        tr("Language"),
        &[
            ("system", tr("Same as macOS")),
            ("en", "English"),
            ("es", "Español"),
        ],
        prefs.language.code(),
    );
    page.note(tr(
        "Sites are asked for this language too. Texts that macOS supplies, such as the \
         save dialog, change when you reopen RustChrome.",
    ));

    page.heading(tr("Appearance"));
    let appearance = match prefs.appearance {
        Appearance::System => "system",
        Appearance::Light => "light",
        Appearance::Dark => "dark",
    };
    page.choice(
        "appearance",
        tr("Theme"),
        &[
            ("system", tr("Same as macOS")),
            ("light", tr("Light")),
            ("dark", tr("Dark")),
        ],
        appearance,
    );
    page.toggle(
        "show_bookmarks",
        tr("Show bookmarks bar"),
        state.show_favourites,
    );
    page.toggle(
        "show_resources",
        tr("Show resource usage below the page"),
        prefs.show_resources,
    );

    page.heading(tr("Start and search"));
    page.field("home", tr("Home page"), &prefs.home);
    let engines: Vec<_> = rc_core::SEARCH_ENGINES
        .iter()
        .map(|(key, name, _)| (*key, *name))
        .collect();
    page.choice("engine", tr("Search engine"), &engines, &shared.engine);

    page.heading(tr("Privacy"));
    if let Some(error) = &state.rules_error {
        page.note(&say!("Blocking is not working: {}", error));
    }
    page.toggle(
        "block_trackers",
        tr("Block trackers"),
        shared.block_trackers,
    );
    page.note(tr(
        "Companies that follow what you do from one site to the next.",
    ));
    page.toggle("block_ads", tr("Block ads"), shared.block_ads);
    page.toggle(
        "third_party_cookies",
        tr("Block third-party cookies"),
        prefs.block_third_party_cookies,
    );
    page.note(tr(
        "Cookies from companies other than the site you are visiting. Some embedded \
         sign-ins need them.",
    ));
    page.toggle(
        "https_first",
        tr("Prefer secure connections"),
        prefs.https_first,
    );
    page.note(tr(
        "Tries HTTPS first, so that others on the network cannot read the page.",
    ));
    page.toggle(
        "clear_on_quit",
        tr("Clear cookies and site data on quit"),
        prefs.clear_on_quit,
    );
    page.wide_button(tr("Clear Browsing Data…"), sel!(clearBrowsingData:));

    build_disguise(page, prefs.fingerprint, shared.strict);

    page.heading(tr("Passwords"));
    page.toggle(
        "offer_passwords",
        tr("Offer to save passwords"),
        prefs.offer_passwords,
    );
    page.note(tr(
        "Kept in your macOS Keychain. Filling or copying one needs Touch ID or your \
         Mac’s password.",
    ));
    page.wide_button(tr("Manage Passwords…"), sel!(managePasswords:));

    page.heading(tr("Pages"));
    // Another shell may have saved a value that is not in our list.
    let mut values = ZOOMS.to_vec();
    if !values.contains(&shared.zoom) {
        values.push(shared.zoom);
        values.sort_by(f64::total_cmp);
    }
    let zooms: Vec<_> = values
        .iter()
        .map(|zoom| (zoom.to_string(), format!("{:.0}%", zoom * 100.0)))
        .collect();
    let zooms: Vec<_> = zooms
        .iter()
        .map(|(a, b)| (a.as_str(), b.as_str()))
        .collect();
    page.choice("zoom", tr("Default zoom"), &zooms, &shared.zoom.to_string());
    page.toggle("find_case", tr("Match case when finding"), shared.find_case);

    build_storage(this, page);
}

/// The version, what is known about newer ones, and a button for the next step.
unsafe fn build_updates(this: &Object, page: &mut Builder) {
    page.heading(tr("Version and updates"));
    let (status, action, usable) = updates::describe(this);
    let version = say!("RustChrome {}", crate::updates::CURRENT);
    page.add(text_label(&version, 13.0), MARGIN, INNER, 18.0);
    page.y += 22.0;
    page.note(&status);
    let button = page.button(&action, sel!(nextUpdateStep:), MARGIN, INNER);
    let _: () = msg_send![button, setEnabled: if usable { YES } else { NO }];
    page.y += 38.0;
    page.toggle(
        "check_updates",
        tr("Look for new versions daily"),
        (*shell(this)).prefs.check_updates,
    );
    page.note(tr(
        "Asks GitHub without telling it who you are. Nothing is installed until you agree.",
    ));
}

/// The anti-fingerprinting script, in the user's terms: what sites can see, what
/// the choice changes, and what stops working.
unsafe fn build_disguise(page: &mut Builder, fingerprint: Fingerprint, strict: bool) {
    page.heading(tr("Recognising your Mac"));
    page.note(tr(
        "Even without cookies, a site can recognise you by details of your Mac, such as \
         its graphics card, time zone and language. RustChrome can give sites made-up, \
         common details instead.",
    ));
    let (value, effect) = match fingerprint {
        Fingerprint::Private => (
            "private",
            tr(
                "Normal tabs work as always. In private tabs, some sites show times in UTC \
             or appear in English.",
            ),
        ),
        Fingerprint::All => (
            "all",
            tr(
                "In every tab, some sites show times in UTC or appear in English. Calendars \
             and mail may show the wrong time.",
            ),
        ),
        Fingerprint::Off => (
            "off",
            tr("Every site can see the real details, also in private tabs."),
        ),
    };
    page.wide_choice(
        "fingerprint",
        tr("Give sites made-up details"),
        &[
            ("private", tr("Only in private tabs")),
            ("all", tr("In all tabs")),
            ("off", tr("Never")),
        ],
        value,
    );
    page.note(effect);
    let switch = page.toggle("strict", tr("Also block 3D and video calls"), strict);
    let usable = fingerprint != Fingerprint::Off;
    let _: () = msg_send![switch, setEnabled: if usable { YES } else { NO }];
    page.note(if usable {
        tr(
            "Both reveal details of your Mac and network (WebGL and WebRTC). In the tabs chosen \
         above, 3D maps, games and calls stop working.",
        )
    } else {
        tr("Has no effect while sites get the real details.")
    });
}

/// What each profile's cache takes, with a button to empty it.
unsafe fn build_storage(this: &Object, page: &mut Builder) {
    let state = &mut *shell(this);
    state.cache_rows.clear();
    page.heading(tr("Storage"));
    if profiles::is_guest() {
        page.note(tr("Guests keep their cache in memory only."));
        return;
    }
    page.note(tr(
        "The cache holds copies of pages and images that make sites load faster. \
         Clearing it frees space and keeps you signed in.",
    ));
    const BUTTON: f64 = 76.0;
    const SIZE: f64 = 70.0;
    let mut total = 0;
    for profile in profiles::registry().profiles {
        let size = state.caches.get(&profile.id).copied();
        total += size.unwrap_or(0);
        let in_use = cache::in_use(&profile.id);
        let name = text_label(&profile.name, 13.0);
        let cell: id = msg_send![name, cell];
        let _: () = msg_send![cell, setLineBreakMode: 4usize]; // shorten the end
        let amount = size.map_or_else(|| "…".into(), crate::disk::label);
        let amount = text_label(&amount, 13.0);
        let _: () = msg_send![amount, setAlignment: 2isize]; // right
        let colour: id = msg_send![class!(NSColor), secondaryLabelColor];
        let _: () = msg_send![amount, setTextColor: colour];
        let title = if in_use { tr("In use") } else { tr("Clear") };
        let end = MARGIN + INNER - BUTTON;
        let button = page.button(title, sel!(clearCache:), end, BUTTON);
        let usable = !in_use && size.is_some_and(|size| size > 0);
        let _: () = msg_send![button, setEnabled: if usable { YES } else { NO }];
        let _: () = msg_send![button, setTag: state.cache_rows.len() as isize];
        chrome::set_label(
            button,
            &if in_use {
                say!(
                    "{} is open: clear its cache from its own window",
                    profile.name
                )
            } else {
                say!("Clear the cache of {}", profile.name)
            },
        );
        page.y += 5.0; // centred on the button
        page.add(name, MARGIN, INNER - BUTTON - SIZE - 16.0, 18.0);
        page.add(amount, end - SIZE - 8.0, SIZE, 18.0);
        page.y += 29.0;
        state.cache_rows.push(profile.id);
    }
    if state.cache_rows.len() > 1 {
        page.y += 4.0;
        page.wide_button(
            &say!("Clear All Caches ({})", crate::disk::label(total)),
            sel!(clearAllCaches:),
        );
    }
}

unsafe fn build_passwords(this: &Object, page: &mut Builder) {
    page.y += 8.0;
    page.wide_button(tr("Back to Settings"), sel!(openSettings:));
    let logins = match keychain::list() {
        Ok(logins) => logins,
        Err(error) => {
            page.note(&say!("The Keychain could not be read: {}", error));
            return;
        }
    };
    if logins.is_empty() {
        page.note(tr(
            "No saved passwords. RustChrome offers to save one when you sign in to a site.",
        ));
    }
    for (index, login) in logins.iter().enumerate() {
        let host = text_label(&login.origin.to_string(), 13.0);
        let user = text_label(
            if login.user.is_empty() {
                tr("No user name")
            } else {
                &login.user
            },
            11.0,
        );
        let colour: id = msg_send![class!(NSColor), secondaryLabelColor];
        let _: () = msg_send![user, setTextColor: colour];
        for label in [host, user] {
            let cell: id = msg_send![label, cell];
            let _: () = msg_send![cell, setLineBreakMode: 5usize]; // middle
        }
        page.add(host, MARGIN, INNER, 18.0);
        page.y += 18.0;
        page.add(user, MARGIN, INNER, 16.0);
        page.y += 20.0;
        let half = (INNER - 8.0) / 2.0;
        let copy = page.button(tr("Copy Password"), sel!(copyLogin:), MARGIN, half);
        let delete = page.button(tr("Delete…"), sel!(deleteLogin:), MARGIN + half + 8.0, half);
        for button in [copy, delete] {
            let _: () = msg_send![button, setTag: index as isize];
        }
        page.y += 42.0;
    }
    let never = (*shell(this)).prefs.never_save.len();
    if never > 0 {
        page.note(&say!("Sites where RustChrome does not ask: {}", never));
        page.wide_button(tr("Ask Again on Those Sites"), sel!(forgetNever:));
    }
    (*shell(this)).listed = logins;
}

extern "C" fn flipped(_: &Object, _: Sel) -> BOOL {
    YES
}

/// Coordinates that grow downwards, like the text in the panel.
pub fn page_class() -> &'static Class {
    static REGISTER: Once = Once::new();
    REGISTER.call_once(|| unsafe {
        let mut decl = ClassDecl::new("RustChromeSettingsPage", class!(NSView))
            .expect("RustChrome settings class already exists");
        decl.add_method(
            sel!(isFlipped),
            flipped as extern "C" fn(&Object, Sel) -> BOOL,
        );
        decl.register();
    });
    Class::get("RustChromeSettingsPage").expect("settings class registration failed")
}

pub unsafe fn install(content: id, controller: id) {
    let panel: id = msg_send![class!(NSView), alloc];
    let panel: id = msg_send![panel, initWithFrame: rect(0.0, 0.0, SETTINGS_WIDTH, 400.0)];
    let title = text_label("", 15.0);
    let font: id = msg_send![class!(NSFont), boldSystemFontOfSize: 15.0f64];
    let _: () = msg_send![title, setFont: font];
    let _: () = msg_send![title, setFrame: rect(MARGIN, 368.0, 220.0, 20.0)];
    let close = chrome::symbol_button(
        rect(SETTINGS_WIDTH - 40.0, 364.0, 28.0, 28.0),
        "xmark",
        "",
        controller,
        sel!(closeSettings:),
    );
    chrome::hover_style(close);
    let scroll: id = msg_send![class!(NSScrollView), alloc];
    let scroll: id = msg_send![scroll, initWithFrame: rect(0.0, 0.0, SETTINGS_WIDTH, 356.0)];
    let _: () = msg_send![scroll, setHasVerticalScroller: YES];
    let _: () = msg_send![scroll, setDrawsBackground: NO];
    let _: () = msg_send![scroll, setAutoresizingMask: 16usize]; // height
    for view in [title, close] {
        let _: () = msg_send![view, setAutoresizingMask: 8usize]; // stay at the top
    }
    for view in [title, close, scroll] {
        let _: () = msg_send![panel, addSubview: view];
    }
    let _: () = msg_send![scroll, release];
    let _: () = msg_send![content, addSubview: panel];
    let _: () = msg_send![panel, release];
    let _: () = msg_send![panel, setHidden: YES];
    (*controller).set_ivar("settingsPanel", panel);
    (*controller).set_ivar("settingsTitle", title);
    (*controller).set_ivar("settingsCloseButton", close);
    (*controller).set_ivar("settingsScroll", scroll);
}

/// The panel's control that has the keyboard, and whether it is being typed in.
unsafe fn focused(this: &Object) -> Option<(id, bool)> {
    let window: id = *this.get_ivar("window");
    let panel: id = *this.get_ivar("settingsPanel");
    let mut responder: id = msg_send![window, firstResponder];
    let is_editor: BOOL = msg_send![responder, isKindOfClass: class!(NSTextView)];
    if is_editor == YES {
        responder = msg_send![responder, delegate]; // the field behind the shared editor
    }
    let is_view: BOOL = msg_send![responder, isKindOfClass: class!(NSView)];
    if responder == nil || is_view == NO {
        return None;
    }
    let inside: BOOL = msg_send![responder, isDescendantOf: panel];
    (inside == YES).then_some((responder, is_editor == YES))
}

/// Rebuild the panel soon, not now: one of its own controls may be the caller.
pub unsafe fn refresh(this: &Object) {
    if (*shell(this)).panel != Panel::Closed {
        let _: () = msg_send![this as *const Object as id, performSelector: sel!(rebuildSettings:)
            withObject: nil afterDelay: 0.0f64];
    }
}

pub extern "C" fn rebuild(this: &Object, _: Sel, _: id) {
    unsafe {
        let kind = (*shell(this)).panel;
        if kind == Panel::Closed {
            return;
        }
        let focus = focused(this);
        if focus.is_some_and(|(_, editing)| editing) {
            // Rebuilding now would throw away what the user is typing.
            let _: () = msg_send![this as *const Object as id,
                performSelector: sel!(rebuildSettings:) withObject: nil afterDelay: 0.5f64];
            return;
        }
        let focus = focus.and_then(|(control, _)| {
            let name: id = msg_send![control, identifier];
            text(name)
        });
        let scroll: id = *this.get_ivar("settingsScroll");
        let clip: id = msg_send![scroll, contentView];
        let visible: NSRect = msg_send![clip, bounds];
        let page: id = msg_send![page_class(), alloc];
        let page: id = msg_send![page, initWithFrame: rect(0.0, 0.0, SETTINGS_WIDTH, 10.0)];
        let mut builder = Builder {
            page,
            controller: this as *const Object as id,
            y: 0.0,
        };
        let title = if kind == Panel::Passwords {
            build_passwords(this, &mut builder);
            tr("Passwords")
        } else {
            build_settings(this, &mut builder);
            tr("Settings")
        };
        set_text(*this.get_ivar("settingsTitle"), title);
        let _: () = msg_send![page, setFrameSize: NSSize::new(SETTINGS_WIDTH, builder.y + 12.0)];
        let _: () = msg_send![scroll, setDocumentView: page];
        let _: () = msg_send![page, release];
        let lowest = (builder.y + 12.0 - visible.size.height).max(0.0);
        let _: () = msg_send![clip, scrollToPoint:
            NSPoint::new(0.0, visible.origin.y.min(lowest))];
        let _: () = msg_send![scroll, reflectScrolledClipView: clip];
        if let Some(name) = focus {
            let controls: id = msg_send![page, subviews];
            let count: usize = msg_send![controls, count];
            for index in 0..count {
                let control: id = msg_send![controls, objectAtIndex: index];
                let identifier: id = msg_send![control, identifier];
                if text(identifier).as_deref() == Some(name.as_str()) {
                    let window: id = *this.get_ivar("window");
                    let _: BOOL = msg_send![window, makeFirstResponder: control];
                }
            }
        }
    }
}

/// The page keeps a usable width next to the panel.
unsafe fn make_room(this: &Object) {
    let window: id = *this.get_ivar("window");
    let open = (*shell(this)).panel != Panel::Closed;
    let least = crate::layout::min_width(open);
    let _: () = msg_send![window, setContentMinSize: NSSize::new(least, 300.0)];
    let content: id = msg_send![window, contentView];
    let size: NSRect = msg_send![content, frame];
    if size.size.width < least && !(*shell(this)).full_screen {
        let _: () = msg_send![window, setContentSize: NSSize::new(least, size.size.height)];
    }
}

pub unsafe fn show(this: &Object, panel: Panel) {
    if focused(this).is_some() {
        focus_page(this); // saves a half-edited field
    }
    (*shell(this)).panel = panel;
    (*shell(this)).listed.clear();
    if panel != Panel::Closed {
        let scroll: id = *this.get_ivar("settingsScroll");
        let clip: id = msg_send![scroll, contentView];
        let _: () = msg_send![clip, scrollToPoint: NSPoint::new(0.0, 0.0)];
        refresh(this);
    }
    if panel == Panel::Settings {
        cache::measure(this);
    }
    make_room(this);
    chrome::layout(this);
}

pub extern "C" fn open_settings(this: &Object, _: Sel, _: id) {
    unsafe { show(this, Panel::Settings) }
}

pub extern "C" fn close_settings(this: &Object, _: Sel, _: id) {
    unsafe {
        show(this, Panel::Closed);
    }
}

pub extern "C" fn manage_passwords(this: &Object, _: Sel, _: id) {
    unsafe { show(this, Panel::Passwords) }
}

unsafe fn listed(this: &Object, sender: id) -> Option<keychain::Login> {
    let index: isize = msg_send![sender, tag];
    let listed = &(*shell(this)).listed;
    listed.get(index as usize).cloned()
}

pub extern "C" fn copy_login(this: &Object, _: Sel, sender: id) {
    unsafe {
        if let Some(login) = listed(this, sender) {
            passwords::copy(this, login);
        }
    }
}

pub extern "C" fn delete_login(this: &Object, _: Sel, sender: id) {
    unsafe {
        let Some(login) = listed(this, sender) else {
            return;
        };
        if privacy::confirm(
            &say!("Delete the password for {}?", login.origin.host),
            tr("It is removed from your Keychain. This cannot be undone."),
            tr("Delete"),
        ) {
            if let Err(error) = keychain::delete(&login) {
                report_error("Could not delete the password", &error);
            }
            passwords::update_key(this);
            refresh(this);
        }
    }
}

pub extern "C" fn forget_never(this: &Object, _: Sel, _: id) {
    unsafe {
        change(this, |prefs| prefs.never_save.clear());
        refresh(this);
    }
}
