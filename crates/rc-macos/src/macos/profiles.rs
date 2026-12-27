//! Profiles: the window that asks who is using the browser, the toolbar's
//! avatar menu, and opening, adding and deleting profiles.
//!
//! Every profile runs in its own process, with its own data folder, WebKit store
//! and group of passwords. The rest of the browser only ever sees one profile.

use std::path::PathBuf;
use std::sync::OnceLock;

use super::chrome::{
    filled_box, hover_style, menu_item, rect, separator, symbol_button, text_button, text_label,
};
use super::*;
use crate::profiles::{self as list, Claim, Profile, Registry, Start, COLOURS, FIRST};

/// Addresses to open, one per line, handed over by the window that asks.
const OPEN: &str = "RUSTCHROME_OPEN";
const CARD: (f64, f64) = (156.0, 168.0);
const GAP: f64 = 14.0;
const COLUMNS: usize = 4;
const WINDOW: (f64, f64) = (760.0, 560.0);

struct Current {
    root: PathBuf,
    /// Empty for guests.
    id: String,
    _claim: Option<Claim>,
}

static CURRENT: OnceLock<Current> = OnceLock::new();

pub fn root() -> PathBuf {
    let current = CURRENT.get();
    current.map_or_else(rc_core::data_dir, |current| current.root.clone())
}

/// The open profile's id, or "" for a guest.
pub fn current() -> &'static str {
    CURRENT.get().map_or(FIRST, |current| &current.id)
}

pub fn is_guest() -> bool {
    current().is_empty()
}

pub fn registry() -> Registry {
    list::load(&root()).unwrap_or_else(|error| {
        eprintln!("RustChrome: could not read the list of profiles: {error}");
        Registry::default()
    })
}

/// Separate WebKit stores need macOS 14.
unsafe fn supported() -> bool {
    let known: BOOL = msg_send![class!(WKWebsiteDataStore),
        respondsToSelector: sel!(dataStoreForIdentifier:)];
    known == YES
}

unsafe fn uuid(id: &str) -> id {
    let value = string(id);
    let uuid: id = msg_send![class!(NSUUID), alloc];
    let uuid: id = msg_send![uuid, initWithUUIDString: value];
    let _: () = msg_send![value, release];
    msg_send![uuid, autorelease]
}

unsafe fn new_id() -> Option<String> {
    let uuid: id = msg_send![class!(NSUUID), UUID];
    let value: id = msg_send![uuid, UUIDString];
    text(value)
}

/// Where this profile's normal tabs keep cookies and site data.
pub unsafe fn store() -> id {
    match current() {
        "" => {
            // One store for every guest tab, gone when the process ends.
            static STORE: OnceLock<usize> = OnceLock::new();
            *STORE.get_or_init(|| {
                let store: id = msg_send![class!(WKWebsiteDataStore), nonPersistentDataStore];
                let _: id = msg_send![store, retain];
                store as usize
            }) as id
        }
        FIRST => msg_send![class!(WKWebsiteDataStore), defaultDataStore],
        id => msg_send![class!(WKWebsiteDataStore), dataStoreForIdentifier: uuid(id)],
    }
}

// ------------------------------------------------------------------- startup

/// Choose the profile for this process. Answers `false` when there is nothing
/// more to do, because another process has the profile open.
pub unsafe fn begin() -> Result<bool, String> {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let root = rc_core::data_dir();
    let direct = ["RUSTCHROME_START_URL", OPEN]
        .iter()
        .any(|name| std::env::var_os(name).is_some());
    #[cfg(feature = "ui-test")]
    let direct = direct && std::env::var_os("RUSTCHROME_TEST_PICK").is_none();
    let id = match list::start(&arguments, &registry(), direct)? {
        Start::Ask if supported() => ask_and_exit(),
        Start::Ask => FIRST.to_owned(),
        Start::Guest => {
            let name = new_id().ok_or("could not name the guest folder")?;
            let folder = std::env::temp_dir().join(format!("rustchrome-guest-{name}"));
            std::fs::create_dir(&folder).map_err(|error| error.to_string())?;
            rc_core::set_data_dir(folder);
            // Guests start with the language of whoever used the browser last.
            let language = last_language(&root);
            if let Err(error) = crate::mac_prefs::update(|prefs| prefs.language = language) {
                eprintln!("RustChrome: could not set the guest's language: {error}");
            }
            let _ = CURRENT.set(Current {
                root,
                id: String::new(),
                _claim: None,
            });
            return Ok(true);
        }
        Start::Open(id) => id,
    };
    if id != FIRST && !supported() {
        return Err("profiles need macOS 14 or later".into());
    }
    let folder = list::folder(&root, &id);
    let mut claim = list::claim(&folder);
    for _ in 0..5 {
        // Another window may hold it for an instant, just to look.
        if !matches!(claim, Ok(Err(_))) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
        claim = list::claim(&folder);
    }
    let claim = match claim.map_err(|error| error.to_string())? {
        Ok(claim) => claim,
        Err(process) => {
            activate(process);
            return Ok(false);
        }
    };
    rc_core::set_data_dir(folder);
    if registry().last != id {
        let last = id.clone();
        if let Err(error) = list::update(&root, |registry| registry.last = last) {
            eprintln!("RustChrome: could not remember the profile: {error}");
        }
    }
    let _ = CURRENT.set(Current {
        root,
        id,
        _claim: Some(claim),
    });
    Ok(true)
}

/// Nothing a guest did stays behind.
pub extern "C" fn will_terminate(_: &Object, _: Sel, _: id) {
    if is_guest() {
        if let Err(error) = std::fs::remove_dir_all(rc_core::data_dir()) {
            eprintln!("RustChrome: could not remove the guest's folder: {error}");
        }
    }
}

/// Addresses that were waiting for a profile to be chosen.
pub fn handed_over() -> Vec<String> {
    let value = std::env::var(OPEN).unwrap_or_default();
    value
        .lines()
        .filter(|url| crate::navigation::is_web(url))
        .map(str::to_owned)
        .collect()
}

fn last_language(root: &std::path::Path) -> crate::language::Choice {
    crate::mac_prefs::language_in(&list::folder(root, &registry().last))
}

/// A process that only shows the window.
unsafe fn ask_and_exit() -> ! {
    languages::apply(last_language(&root()));
    let app: id = msg_send![class!(NSApplication), sharedApplication];
    let _: BOOL = msg_send![app, setActivationPolicy: 0isize];
    let manager = manager();
    (*manager).set_ivar("alone", YES);
    chrome::install_small_menus(app);
    let _: () = msg_send![app, setDelegate: manager];
    show(manager);
    #[cfg(feature = "ui-test")]
    if std::env::var_os("RUSTCHROME_TEST_PICK").is_some() {
        let _: () = msg_send![manager, performSelector: sel!(pickForTest:)
            withObject: nil afterDelay: 0.5f64];
    }
    let _: () = msg_send![app, run];
    std::process::exit(0);
}

// ------------------------------------------------------------------- opening

unsafe fn activate(process: i32) {
    let other: id = msg_send![class!(NSRunningApplication),
        runningApplicationWithProcessIdentifier: process];
    if other == nil {
        return;
    }
    let app: id = msg_send![class!(NSApplication), sharedApplication];
    let yields: BOOL = msg_send![app, respondsToSelector: sel!(yieldActivationToApplication:)];
    if yields == YES {
        let _: () = msg_send![app, yieldActivationToApplication: other];
    }
    let _: BOOL = msg_send![other, activateWithOptions: 3usize]; // all windows, in front
}

/// Open a profile, or a guest window for "", in a process of its own.
unsafe fn open(manager: id, id: &str) {
    if !id.is_empty() {
        let running = if id == current() && (*manager).get_ivar::<BOOL>("alone") == &NO {
            Some(std::process::id() as i32)
        } else {
            // Claiming it here only tells whether somebody else has.
            list::claim(&list::folder(&root(), id))
                .ok()
                .and_then(Result::err)
        };
        if let Some(process) = running {
            activate(process);
            opened(&*manager, sel!(opened:), nil);
            return;
        }
    }
    let arguments = if id.is_empty() {
        vec!["--guest"]
    } else {
        vec!["--profile", id]
    };
    let urls: id = *(*manager).get_ivar("urls");
    let urls = text(urls).unwrap_or_default();
    let bundle: id = msg_send![class!(NSBundle), mainBundle];
    let url: id = msg_send![bundle, bundleURL];
    let extension: id = msg_send![url, pathExtension];
    if text(extension).as_deref() != Some("app") {
        // The bare binary, as `cargo run` starts it.
        let started = std::env::current_exe().and_then(|path| {
            std::process::Command::new(path)
                .args(arguments)
                .env(OPEN, urls)
                .spawn()
        });
        let problem = started.err().map_or(nil, |error| {
            let error = string(&error.to_string());
            msg_send![error, autorelease]
        });
        opened(&*manager, sel!(opened:), problem);
        return;
    }
    let configuration: id = msg_send![class!(NSWorkspaceOpenConfiguration), configuration];
    let _: () = msg_send![configuration, setCreatesNewApplicationInstance: YES];
    let list: id = msg_send![class!(NSMutableArray), array];
    for argument in arguments {
        let argument = string(argument);
        let _: () = msg_send![list, addObject: argument];
        let _: () = msg_send![argument, release];
    }
    let _: () = msg_send![configuration, setArguments: list];
    let environment: id = msg_send![class!(NSMutableDictionary), dictionary];
    let data = std::env::var("XDG_DATA_HOME").ok();
    for (key, value) in [(OPEN, Some(urls)), ("XDG_DATA_HOME", data)] {
        if let Some(value) = value {
            let key = string(key);
            let value = string(&value);
            let _: () = msg_send![environment, setObject: value forKey: key];
            let _: () = msg_send![key, release];
            let _: () = msg_send![value, release];
        }
    }
    let _: () = msg_send![configuration, setEnvironment: environment];
    let done = ConcreteBlock::new(move |_: id, error: id| {
        let problem: id = if error == nil {
            nil
        } else {
            msg_send![error, localizedDescription]
        };
        let _: () = msg_send![manager, performSelectorOnMainThread: sel!(opened:)
            withObject: problem waitUntilDone: NO];
    })
    .copy();
    let workspace: id = msg_send![class!(NSWorkspace), sharedWorkspace];
    let _: () = msg_send![workspace, openApplicationAtURL: url
        configuration: configuration completionHandler: &*done];
}

/// The other process has started, or `problem` says why not.
extern "C" fn opened(this: &Object, _: Sel, problem: id) {
    unsafe {
        if let Some(problem) = text(problem) {
            report_error("Could not open the profile", &problem);
            return;
        }
        let window: id = *this.get_ivar("window");
        let _: () = msg_send![window, orderOut: nil];
        if *this.get_ivar::<BOOL>("alone") == YES {
            let app: id = msg_send![class!(NSApplication), sharedApplication];
            let _: () = msg_send![app, terminate: nil];
        }
    }
}

// ------------------------------------------------------------------- avatars

/// A coloured circle with the profile's initial.
pub unsafe fn avatar(profile: &Profile, side: f64) -> id {
    let initial = profile.initial();
    let [red, green, blue] = profile.rgb();
    let draw = ConcreteBlock::new(move |bounds: NSRect| -> BOOL {
        let colour: id = msg_send![class!(NSColor), colorWithSRGBRed: red green: green
            blue: blue alpha: 1.0f64];
        let _: () = msg_send![colour, setFill];
        let circle: id = msg_send![class!(NSBezierPath), bezierPathWithOvalInRect: bounds];
        let _: () = msg_send![circle, fill];
        let attributes: id = msg_send![class!(NSMutableDictionary), dictionary];
        let font: id = msg_send![class!(NSFont), systemFontOfSize: side * 0.5 weight: 0.23f64];
        let white: id = msg_send![class!(NSColor), whiteColor];
        for (name, value) in [("NSFont", font), ("NSColor", white)] {
            let name = string(name);
            let _: () = msg_send![attributes, setObject: value forKey: name];
            let _: () = msg_send![name, release];
        }
        let letter = string(&initial);
        let size: NSSize = msg_send![letter, sizeWithAttributes: attributes];
        let at = NSPoint::new((side - size.width) / 2.0, (side - size.height) / 2.0);
        let _: () = msg_send![letter, drawAtPoint: at withAttributes: attributes];
        let _: () = msg_send![letter, release];
        YES
    })
    .copy();
    msg_send![class!(NSImage), imageWithSize: NSSize::new(side, side) flipped: NO
        drawingHandler: &*draw]
}

/// Show the open profile on the toolbar's button.
pub unsafe fn refresh_button(controller: &Object) {
    let button: id = *controller.get_ivar("profileButton");
    if is_guest() {
        chrome::set_symbol(button, "person.crop.circle", tr("Guest"));
        return;
    }
    if let Some(profile) = registry().get(current()) {
        let _: () = msg_send![button, setImage: avatar(profile, 22.0)];
        let _: () = msg_send![button, setImagePosition: 1usize]; // image only
        chrome::set_label(button, &say!("Profile: {}", profile.name));
    }
}

// --------------------------------------------------------------------- menus

unsafe fn profile_item(menu: id, title: &str, id: &str, action: Sel, target: id) -> id {
    let item = menu_item(menu, title, "", 0, action, target);
    let value = string(id);
    let _: () = msg_send![item, setRepresentedObject: value];
    let _: () = msg_send![value, release];
    item
}

pub extern "C" fn show_menu(_: &Object, _: Sel, sender: id) {
    unsafe {
        let target = manager();
        let menu: id = msg_send![class!(NSMenu), new];
        let _: () = msg_send![menu, setAutoenablesItems: NO];
        let registry = registry();
        match registry.get(current()) {
            Some(profile) => {
                empty_menu_item(menu, &profile.name);
                profile_item(
                    menu,
                    tr("Edit Profile…"),
                    current(),
                    sel!(editProfile:),
                    target,
                );
            }
            None => empty_menu_item(menu, tr("Guest: nothing is kept after you quit")),
        }
        separator(menu);
        let others = registry.profiles.iter().filter(|p| p.id != current());
        let mut any = false;
        for profile in others.filter(|_| supported()) {
            let item = profile_item(menu, &profile.name, &profile.id, sel!(openProfile:), target);
            let _: () = msg_send![item, setImage: avatar(profile, 18.0)];
            any = true;
        }
        if any {
            separator(menu);
        }
        fill_menu(menu, 0);
        let _: BOOL = msg_send![menu, popUpMenuPositioningItem: nil
            atLocation: NSPoint::new(0.0, -4.0) inView: sender];
        let _: () = msg_send![menu, release];
    }
}

/// The commands shared by the avatar's menu and the menu bar.
pub unsafe fn fill_menu(menu: id, shortcut: usize) {
    let target = manager();
    let guest = profile_item(
        menu,
        tr("Open Guest Window"),
        "",
        sel!(openProfile:),
        target,
    );
    let _: () = msg_send![guest, setEnabled: if is_guest() { NO } else { YES }];
    if supported() {
        menu_item(menu, tr("Add Profile…"), "", 0, sel!(addProfile:), target);
        let key = if shortcut == 0 { "" } else { "M" };
        menu_item(
            menu,
            tr("Manage Profiles…"),
            key,
            shortcut,
            sel!(showProfiles:),
            target,
        );
    } else {
        empty_menu_item(menu, tr("More profiles need macOS 14 or later"));
    }
}

// ------------------------------------------------------------------- changing

unsafe fn chosen(sender: id) -> Option<String> {
    let is_item: BOOL = msg_send![sender, isKindOfClass: class!(NSMenuItem)];
    let value: id = if is_item == YES {
        msg_send![sender, representedObject]
    } else {
        msg_send![sender, identifier]
    };
    text(value)
}

extern "C" fn open_profile(this: &Object, _: Sel, sender: id) {
    unsafe {
        if let Some(id) = chosen(sender) {
            open(this as *const Object as id, &id);
        }
    }
}

/// Ask for a name and a colour.
unsafe fn ask_details(
    title: &str,
    action: &str,
    name: &str,
    colour: usize,
) -> Option<(String, usize)> {
    let form: id = msg_send![class!(NSView), alloc];
    let form: id = msg_send![form, initWithFrame: rect(0.0, 0.0, 260.0, 62.0)];
    let field: id = msg_send![class!(NSTextField), alloc];
    let field: id = msg_send![field, initWithFrame: rect(0.0, 36.0, 260.0, 24.0)];
    set_text(field, name);
    let label = string(tr("Name"));
    let _: () = msg_send![field, setPlaceholderString: label];
    let _: () = msg_send![field, setAccessibilityLabel: label];
    let _: () = msg_send![label, release];
    let menu: id = msg_send![class!(NSPopUpButton), alloc];
    let menu: id = msg_send![menu, initWithFrame: rect(0.0, 2.0, 260.0, 26.0) pullsDown: NO];
    for (index, (title, _)) in COLOURS.iter().enumerate() {
        let sample = Profile {
            id: String::new(),
            name: if name.is_empty() { "A" } else { name }.into(),
            colour: index,
        };
        let title = string(tr(title));
        let _: () = msg_send![menu, addItemWithTitle: title];
        let _: () = msg_send![title, release];
        let item: id = msg_send![menu, lastItem];
        let _: () = msg_send![item, setImage: avatar(&sample, 16.0)];
    }
    let _: () = msg_send![menu, selectItemAtIndex: (colour % COLOURS.len()) as isize];
    let label = string(tr("Colour"));
    let _: () = msg_send![menu, setAccessibilityLabel: label];
    let _: () = msg_send![label, release];
    for view in [field, menu] {
        let _: () = msg_send![form, addSubview: view];
        let _: () = msg_send![view, release];
    }
    let details = tr(
        "Cookies, history, bookmarks, passwords and settings are separate for each \
                   profile. No account is needed.",
    );
    let agreed = privacy::ask(title, details, action, form);
    let name: id = msg_send![field, stringValue];
    let name = text(name).and_then(|name| list::clean_name(&name));
    let colour: isize = msg_send![menu, indexOfSelectedItem];
    let _: () = msg_send![form, release];
    if !agreed {
        return None;
    }
    if name.is_none() {
        let _: () = msg_send![class!(NSSound), beep];
    }
    Some((name?, colour.max(0) as usize))
}

/// Bring every place that shows the list up to date.
unsafe fn refresh(this: &Object) {
    fill_window(this);
    let app: id = msg_send![class!(NSApplication), sharedApplication];
    let browser: id = msg_send![app, delegate];
    if browser != nil && !std::ptr::eq(browser, this) {
        refresh_button(&*browser);
    }
}

unsafe fn save(this: &Object, change: impl FnOnce(&mut Registry)) -> bool {
    let saved = list::update(&root(), change);
    if let Err(error) = &saved {
        report_error("Could not save the list of profiles", error);
    }
    refresh(this);
    saved.is_ok()
}

extern "C" fn add_profile(this: &Object, _: Sel, _: id) {
    unsafe {
        let colour = registry().profiles.len();
        let details = ask_details(tr("Add a profile"), tr("Add"), "", colour);
        let (Some((name, colour)), Some(id)) = (details, new_id()) else {
            return;
        };
        let profile = Profile {
            id: id.clone(),
            name,
            colour,
        };
        if save(this, |registry| registry.profiles.push(profile)) {
            open(this as *const Object as id, &id);
        }
    }
}

extern "C" fn edit_profile(this: &Object, _: Sel, sender: id) {
    unsafe {
        let registry = registry();
        let Some(profile) = chosen(sender).and_then(|id| registry.get(&id).cloned()) else {
            return;
        };
        let details = ask_details(
            tr("Edit profile"),
            tr("Save"),
            &profile.name,
            profile.colour,
        );
        if let Some((name, colour)) = details {
            save(this, |registry| {
                for found in &mut registry.profiles {
                    if found.id == profile.id {
                        found.name = name.clone();
                        found.colour = colour;
                    }
                }
            });
        }
    }
}

extern "C" fn delete_profile(this: &Object, _: Sel, sender: id) {
    unsafe {
        let registry = registry();
        let Some(profile) = chosen(sender).and_then(|id| registry.get(&id).cloned()) else {
            return;
        };
        if !privacy::confirm(
            &say!("Delete the profile “{}”?", profile.name),
            tr(
                "Its cookies, history, bookmarks, settings and saved passwords are deleted from \
             this Mac. Downloaded files stay. You cannot undo this.",
            ),
            tr("Delete Profile"),
        ) {
            return;
        }
        let manager = this as *const Object as id;
        delete(&profile.id, move |result| {
            if let Err(error) = result {
                report_error("Could not delete the profile", &error);
            }
            refresh(&*manager);
        });
    }
}

/// Delete a profile and everything in it. It leaves the list last, so that a
/// failure half way can be tried again.
pub unsafe fn delete(id: &str, done: impl Fn(Result<(), String>) + 'static) {
    if id == FIRST || !list::valid_id(id) {
        done(Err(tr("The first profile cannot be deleted.").into()));
        return;
    }
    let root = root();
    let folder = list::folder(&root, id);
    let claim = match list::claim(&folder) {
        Ok(Ok(claim)) => claim,
        Ok(Err(_)) => {
            done(Err(tr("It is open. Quit its window first.").into()));
            return;
        }
        Err(error) => {
            done(Err(error.to_string()));
            return;
        }
    };
    if let Err(error) = keychain::delete_all(id) {
        done(Err(error));
        return;
    }
    let id = id.to_owned();
    let identifier = uuid(&id);
    let finished = ConcreteBlock::new(move |error: id| {
        let _open = &claim;
        let result = if error == nil {
            std::fs::remove_dir_all(&folder)
                .and_then(|()| {
                    list::update(&root, |registry| {
                        registry.profiles.retain(|profile| profile.id != id);
                    })
                })
                .map(|_| ())
                .map_err(|error| error.to_string())
        } else {
            let reason: id = msg_send![error, localizedDescription];
            Err(text(reason).unwrap_or_else(|| tr("WebKit could not delete its data").into()))
        };
        done(result);
    })
    .copy();
    let _: () = msg_send![class!(WKWebsiteDataStore), removeDataStoreForIdentifier: identifier
        completionHandler: &*finished];
}

extern "C" fn profile_options(this: &Object, _: Sel, sender: id) {
    unsafe {
        let Some(id) = chosen(sender) else {
            return;
        };
        let target = this as *const Object as id;
        let menu: id = msg_send![class!(NSMenu), new];
        let _: () = msg_send![menu, setAutoenablesItems: NO];
        profile_item(menu, tr("Edit…"), &id, sel!(editProfile:), target);
        let delete = profile_item(menu, tr("Delete…"), &id, sel!(deleteProfile:), target);
        // The first profile's folder holds all the others.
        let _: () = msg_send![delete, setEnabled: if id == FIRST { NO } else { YES }];
        let _: BOOL = msg_send![menu, popUpMenuPositioningItem: nil
            atLocation: NSPoint::new(0.0, -4.0) inView: sender];
        let _: () = msg_send![menu, release];
    }
}

extern "C" fn toggle_ask(this: &Object, _: Sel, sender: id) {
    unsafe {
        let state: isize = msg_send![sender, state];
        save(this, |registry| registry.ask_at_startup = state == 1);
    }
}

// -------------------------------------------------------------------- window

unsafe fn centred(value: &str, size: f64, frame: NSRect) -> id {
    let label = text_label(value, size);
    let _: () = msg_send![label, setAlignment: 1usize];
    let _: () = msg_send![label, setFrame: frame];
    let cell: id = msg_send![label, cell];
    let _: () = msg_send![cell, setLineBreakMode: 4usize]; // shorten the end
    label
}

/// A picture above a name, with a button over both. Returns the button.
unsafe fn card(this: id, page: id, frame: NSRect, name: &str, picture: id, action: Sel) -> id {
    let NSPoint { x, y } = frame.origin;
    let colour: id = msg_send![class!(NSColor), quaternaryLabelColor];
    let back = filled_box(frame, colour, 12.0);
    let image: id = msg_send![class!(NSImageView), imageViewWithImage: picture];
    let _: () = msg_send![image, setFrame: rect(x + (CARD.0 - 76.0) / 2.0, y + 34.0, 76.0, 76.0)];
    let label = centred(name, 13.0, rect(x + 10.0, y + 126.0, CARD.0 - 20.0, 18.0));
    for view in [image, label] {
        let _: () = msg_send![view, setAccessibilityElement: NO]; // the button says it
    }
    let button = text_button(frame, name, this, action);
    hover_style(button);
    let _: () = msg_send![button, setBezelStyle: 6usize]; // any height
    let empty = string("");
    let _: () = msg_send![button, setTitle: empty];
    let _: () = msg_send![empty, release];
    for view in [back, image, label, button] {
        let _: () = msg_send![page, addSubview: view];
    }
    button
}

unsafe fn set_id(control: id, id: &str) {
    let id = string(id);
    let _: () = msg_send![control, setIdentifier: id];
    let _: () = msg_send![id, release];
}

/// Draw the cards again.
unsafe fn fill_window(this: &Object) {
    let scroll: id = *this.get_ivar("scroll");
    if scroll == nil {
        return;
    }
    let manager = this as *const Object as id;
    let registry = registry();
    let count = registry.profiles.len() + 1;
    let columns = count.min(COLUMNS);
    let bounds: NSRect = msg_send![scroll, bounds];
    let width = columns as f64 * (CARD.0 + GAP) - GAP;
    let left = (bounds.size.width - width) / 2.0;
    let height = count.div_ceil(COLUMNS) as f64 * (CARD.1 + GAP);
    let page: id = msg_send![settings::page_class(), alloc];
    let page: id = msg_send![page, initWithFrame: rect(0.0, 0.0, bounds.size.width, height)];
    let place = |index: usize| {
        rect(
            left + (index % COLUMNS) as f64 * (CARD.0 + GAP),
            (index / COLUMNS) as f64 * (CARD.1 + GAP),
            CARD.0,
            CARD.1,
        )
    };
    for (index, profile) in registry.profiles.iter().enumerate() {
        let frame = place(index);
        let picture = avatar(profile, 72.0);
        let button = card(
            manager,
            page,
            frame,
            &profile.name,
            picture,
            sel!(openProfile:),
        );
        set_id(button, &profile.id);
        let corner = rect(
            frame.origin.x + CARD.0 - 32.0,
            frame.origin.y + 6.0,
            26.0,
            26.0,
        );
        let label = say!("Options for {}", profile.name);
        let options = symbol_button(corner, "ellipsis", &label, manager, sel!(profileOptions:));
        hover_style(options);
        set_id(options, &profile.id);
        let _: () = msg_send![page, addSubview: options];
    }
    let name = string("plus.circle");
    let plus: id = msg_send![class!(NSImage), imageWithSystemSymbolName: name
        accessibilityDescription: nil];
    let _: () = msg_send![name, release];
    let size: id = msg_send![class!(NSImageSymbolConfiguration),
        configurationWithPointSize: 44.0f64 weight: -0.4f64];
    let plus: id = msg_send![plus, imageWithSymbolConfiguration: size];
    card(
        manager,
        page,
        place(count - 1),
        tr("Add"),
        plus,
        sel!(addProfile:),
    );
    let _: () = msg_send![scroll, setDocumentView: page];
    let _: () = msg_send![page, release];
    let check: id = *this.get_ivar("check");
    let _: () = msg_send![check, setState: isize::from(registry.ask_at_startup)];
}

unsafe fn build_window(manager: id) -> id {
    let (width, height) = WINDOW;
    let window: id = msg_send![class!(NSWindow), alloc];
    // Titled, closable, minimisable, with content under the title bar.
    let window: id = msg_send![window, initWithContentRect: rect(0.0, 0.0, width, height)
        styleMask: 0x8007usize backing: 2usize defer: NO];
    let title = string(tr("RustChrome Profiles"));
    let _: () = msg_send![window, setTitle: title];
    let _: () = msg_send![title, release];
    let _: () = msg_send![window, setTitleVisibility: 1isize]; // hidden
    let _: () = msg_send![window, setTitlebarAppearsTransparent: YES];
    let _: () = msg_send![window, setReleasedWhenClosed: NO];
    let _: () = msg_send![window, setDelegate: manager];
    let _: () = msg_send![window, center];
    let content: id = msg_send![window, contentView];
    let bounds: NSRect = msg_send![content, bounds];
    let _: () = msg_send![content, addSubview: glass::backdrop(bounds)];

    let app: id = msg_send![class!(NSApplication), sharedApplication];
    let icon: id = msg_send![app, applicationIconImage];
    let logo: id = msg_send![class!(NSImageView), imageViewWithImage: icon];
    let _: () = msg_send![logo, setFrame: rect((width - 64.0) / 2.0, height - 104.0, 64.0, 64.0)];
    let _: () = msg_send![content, addSubview: logo];
    let title = centred(
        tr("Who’s using RustChrome?"),
        24.0,
        rect(40.0, height - 148.0, width - 80.0, 32.0),
    );
    let note = centred("", 13.0, rect(130.0, height - 194.0, width - 260.0, 36.0));
    let cell: id = msg_send![note, cell];
    let _: () = msg_send![cell, setWraps: YES];
    let _: () = msg_send![cell, setLineBreakMode: 0usize]; // wrap words
    set_text(
        note,
        tr(
            "Profiles keep cookies, history, bookmarks and passwords apart. They stay on this \
         Mac and need no account.",
        ),
    );
    let secondary: id = msg_send![class!(NSColor), secondaryLabelColor];
    let _: () = msg_send![note, setTextColor: secondary];
    for label in [title, note] {
        let _: () = msg_send![content, addSubview: label];
    }

    let scroll: id = msg_send![class!(NSScrollView), alloc];
    let scroll: id =
        msg_send![scroll, initWithFrame: rect(20.0, 68.0, width - 40.0, height - 280.0)];
    let _: () = msg_send![scroll, setHasVerticalScroller: YES];
    let _: () = msg_send![scroll, setDrawsBackground: NO];
    let _: () = msg_send![content, addSubview: scroll];
    let _: () = msg_send![scroll, release];
    (*manager).set_ivar("scroll", scroll);

    let guest = text_button(
        rect(28.0, 20.0, 130.0, 30.0),
        tr("Guest Mode"),
        manager,
        sel!(openProfile:),
    );
    let _: () = msg_send![guest, setBordered: YES];
    let _: () = msg_send![guest, setBezelStyle: 1usize];
    set_id(guest, "");
    let _: () = msg_send![content, addSubview: guest];
    let label = string(tr("Show on startup"));
    let check: id = msg_send![class!(NSButton), checkboxWithTitle: label
        target: manager action: sel!(toggleAsk:)];
    let _: () = msg_send![label, release];
    let _: () = msg_send![check, setFrame: rect(width - 160.0, 24.0, 136.0, 22.0)];
    let _: () = msg_send![content, addSubview: check];
    (*manager).set_ivar("check", check);
    (*manager).set_ivar("window", window);
    window
}

/// After a change of language, start from an empty window.
pub unsafe fn rebuild_window() {
    let manager = manager();
    let window: id = *(*manager).get_ivar("window");
    if window == nil {
        return;
    }
    let shown: BOOL = msg_send![window, isVisible];
    let _: () = msg_send![window, orderOut: nil];
    let _: id = msg_send![window, autorelease];
    for name in ["window", "scroll", "check"] {
        (*manager).set_ivar(name, nil);
    }
    if shown == YES {
        show(manager);
    }
}

/// Show the window. Returns it.
pub unsafe fn show(manager: id) -> id {
    let mut window: id = *(*manager).get_ivar("window");
    if window == nil {
        window = build_window(manager);
    }
    fill_window(&*manager);
    let _: () = msg_send![window, makeKeyAndOrderFront: nil];
    let app: id = msg_send![class!(NSApplication), sharedApplication];
    let _: () = msg_send![app, activateIgnoringOtherApps: YES];
    window
}

extern "C" fn show_profiles(this: &Object, _: Sel, _: id) {
    unsafe {
        show(this as *const Object as id);
    }
}

/// Links that started the app wait here until a profile is chosen.
extern "C" fn keep_urls(this: &mut Object, _: Sel, _: id, urls: id) {
    unsafe {
        let old: id = *this.get_ivar("urls");
        let mut all = text(old).unwrap_or_default();
        let count: usize = msg_send![urls, count];
        for index in 0..count {
            let url: id = msg_send![urls, objectAtIndex: index];
            let absolute: id = msg_send![url, absoluteString];
            if let Some(url) = text(absolute).filter(|url| crate::navigation::is_web(url)) {
                all.push_str(&url);
                all.push('\n');
            }
        }
        if old != nil {
            let _: () = msg_send![old, release];
        }
        this.set_ivar("urls", string(&all));
    }
}

extern "C" fn quit_after_close(this: &Object, _: Sel, _: id) -> BOOL {
    unsafe { *this.get_ivar("alone") }
}

/// Press the card that the self-test names.
#[cfg(feature = "ui-test")]
extern "C" fn pick_for_test(this: &Object, _: Sel, _: id) {
    unsafe {
        let wanted = std::env::var("RUSTCHROME_TEST_PICK").ok();
        let scroll: id = *this.get_ivar("scroll");
        let page: id = msg_send![scroll, documentView];
        let views: id = msg_send![page, subviews];
        let count: usize = msg_send![views, count];
        for index in 0..count {
            let view: id = msg_send![views, objectAtIndex: index];
            let is_button: BOOL = msg_send![view, isKindOfClass: class!(NSButton)];
            if is_button == YES && chosen(view) == wanted {
                let _: () = msg_send![view, performClick: nil];
                return;
            }
        }
        eprintln!("RustChrome UI self-test: no card for {wanted:?}");
        std::process::exit(1);
    }
}

/// The one object behind the window and the menus. It lives as long as the app.
pub unsafe fn manager() -> id {
    static REGISTER: Once = Once::new();
    static MANAGER: OnceLock<usize> = OnceLock::new();
    REGISTER.call_once(|| {
        let mut decl = ClassDecl::new("RustChromeProfiles", class!(NSObject))
            .expect("RustChrome profiles class already exists");
        for name in ["window", "scroll", "check", "urls"] {
            decl.add_ivar::<id>(name);
        }
        decl.add_ivar::<BOOL>("alone");
        let actions: [(Sel, extern "C" fn(&Object, Sel, id)); 8] = [
            (sel!(openProfile:), open_profile),
            (sel!(addProfile:), add_profile),
            (sel!(editProfile:), edit_profile),
            (sel!(deleteProfile:), delete_profile),
            (sel!(profileOptions:), profile_options),
            (sel!(showProfiles:), show_profiles),
            (sel!(toggleAsk:), toggle_ask),
            (sel!(opened:), opened),
        ];
        for (selector, function) in actions {
            decl.add_method(selector, function);
        }
        #[cfg(feature = "ui-test")]
        decl.add_method(
            sel!(pickForTest:),
            pick_for_test as extern "C" fn(&Object, Sel, id),
        );
        decl.add_method(
            sel!(application:openURLs:),
            keep_urls as extern "C" fn(&mut Object, Sel, id, id),
        );
        decl.add_method(
            sel!(applicationShouldTerminateAfterLastWindowClosed:),
            quit_after_close as extern "C" fn(&Object, Sel, id) -> BOOL,
        );
        decl.register();
    });
    *MANAGER.get_or_init(|| {
        let class = Class::get("RustChromeProfiles").expect("profiles class registration failed");
        let manager: id = msg_send![class, new];
        manager as usize
    }) as id
}
