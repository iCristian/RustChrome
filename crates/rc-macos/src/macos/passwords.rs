//! Saving and filling passwords. The secrets stay in the Keychain; this file
//! decides when one may cross into a page.
//!
//! - A login belongs to one exact origin, and only HTTPS pages have one.
//! - Nothing is filled until the user picks a login and confirms with Touch ID
//!   or the Mac's password.
//! - The scripts run in a world that the page's own scripts cannot reach, and
//!   check the origin again in the page itself.

use super::chrome::{rect, text_button, text_label};
use super::keychain::Login;
use super::*;
use crate::logins::{plausible, Origin};

#[link(name = "LocalAuthentication", kind = "framework")]
extern "C" {}

const HANDLER: &str = "rustchromeLogin";

/// Reports a login when the user submits it. Runs in main frames only, so an
/// embedded frame cannot offer to save anything.
const WATCH: &str = r#"
(() => {
  const report = (root) => {
    const filled = [...root.querySelectorAll('input[type="password"]')].filter(i => i.value);
    if (!filled.length) return;
    // New-password forms repeat the new password last.
    const password = filled[filled.length - 1];
    const names = [...root.querySelectorAll('input')].filter(i =>
      /^(text|email|tel|)$/.test(i.getAttribute('type')?.toLowerCase() ?? '') && i.value &&
      (i.compareDocumentPosition(filled[0]) & Node.DOCUMENT_POSITION_FOLLOWING));
    const marked = names.find(i => /username|email/.test(i.autocomplete));
    const user = marked ?? names[names.length - 1];
    webkit.messageHandlers.rustchromeLogin.postMessage(
      { user: user ? user.value : '', password: password.value });
  };
  const formless = (e) => e.target instanceof Element && !e.target.closest('form');
  addEventListener('submit', (e) => {
    if (e.isTrusted && e.target instanceof HTMLFormElement) report(e.target);
  }, true);
  addEventListener('keydown', (e) => {
    if (e.isTrusted && e.key === 'Enter' && formless(e) && e.target.matches('input')) report(document);
  }, true);
  addEventListener('click', (e) => {
    if (e.isTrusted && formless(e) && e.target.closest('button, [type="submit"], [role="button"]')
        && !e.target.closest('[type="button"]')) report(document);
  }, true);
})();
"#;

/// Returns "ok", or why nothing was filled.
const FILL: &str = r#"
if (location.origin !== origin) return 'moved';
const usable = (i) => i.getClientRects().length && !i.disabled && !i.readOnly;
const all = [...document.querySelectorAll('input')].filter(usable);
const secret = all.find(i => i.type === 'password' && i.autocomplete !== 'new-password');
const names = all.filter(i => ['text', 'email', 'tel'].includes(i.type));
const before = secret && names.filter(i =>
  i.compareDocumentPosition(secret) & Node.DOCUMENT_POSITION_FOLLOWING);
const name = secret
  ? before.find(i => /username|email/.test(i.autocomplete)) ?? before[before.length - 1]
  : names.find(i => /username|email/.test(i.autocomplete) || i.type === 'email');
if (!secret && !name) return 'none';
const form = secret?.closest('form');
const target = form && new URL(form.getAttribute('action') || '', location.href);
if (target && target.protocol === 'http:' && location.protocol === 'https:') return 'insecure';
const put = (input, value) => {
  input.focus();
  input.value = value;
  input.dispatchEvent(new Event('input', { bubbles: true }));
  input.dispatchEvent(new Event('change', { bubbles: true }));
};
if (name && user) put(name, user);
if (secret) put(secret, password);
return secret ? 'ok' : 'name';
"#;

/// A login the user has just typed, waiting for an answer to "Save password?".
pub struct Offer {
    origin: Origin,
    password: String,
    sheet: id,
    field: id,
}

pub unsafe fn watch(this: &Object, content: id) {
    let world = favicons::world();
    let _: () = msg_send![content, removeAllScriptMessageHandlersFromContentWorld: world];
    if !(*shell(this)).prefs.offer_passwords {
        return;
    }
    let name = string(HANDLER);
    let _: () = msg_send![content, addScriptMessageHandler: this as *const Object as id
        contentWorld: world name: name];
    let _: () = msg_send![name, release];
    privacy::add_script(content, WATCH, 0, true, world);
}

unsafe fn entry(body: id, key: &str) -> Option<String> {
    let name = string(key);
    let value: id = msg_send![body, objectForKey: name];
    let _: () = msg_send![name, release];
    if value == nil {
        return None;
    }
    let is_text: BOOL = msg_send![value, isKindOfClass: class!(NSString)];
    if is_text == YES {
        text(value)
    } else {
        None
    }
}

/// A page's web process may be compromised, so nothing in the message is trusted:
/// the origin comes from WebKit and must be that of the tab in front.
pub extern "C" fn login_submitted(this: &Object, _: Sel, _: id, message: id) {
    unsafe {
        let view: id = msg_send![message, webView];
        let frame: id = msg_send![message, frameInfo];
        let main: BOOL = msg_send![frame, isMainFrame];
        if view == nil || view != active_view(this) || main == NO || is_private(view) {
            return;
        }
        let Some(origin) = page_url(this, view).as_deref().and_then(Origin::of) else {
            return;
        };
        let sender: id = msg_send![frame, securityOrigin];
        let scheme: id = msg_send![sender, protocol];
        let host: id = msg_send![sender, host];
        let port: isize = msg_send![sender, port];
        if !origin.matches(
            &text(scheme).unwrap_or_default(),
            &text(host).unwrap_or_default(),
            port,
        ) {
            return;
        }
        let body: id = msg_send![message, body];
        let is_dictionary: BOOL = msg_send![body, isKindOfClass: class!(NSDictionary)];
        if is_dictionary == NO {
            return;
        }
        let (Some(user), Some(password)) = (entry(body, "user"), entry(body, "password")) else {
            return;
        };
        if !plausible(&user, &password)
            || (*shell(this))
                .prefs
                .never_save
                .contains(&origin.to_string())
        {
            return;
        }
        let login = Login { origin, user };
        // Filled from the Keychain a moment ago, and not corrected since.
        if (*tab_state(this, view)).filled.as_ref() == Some(&login)
            && keychain::password(&login).is_ok_and(|saved| saved == password)
        {
            return;
        }
        let known = keychain::list().unwrap_or_default().contains(&login);
        show_offer(this, login, password, known);
    }
}

unsafe fn show_offer(this: &Object, login: Login, password: String, known: bool) {
    dismiss_offer(this);
    let controller = this as *const Object as id;
    let content: id = msg_send![class!(NSView), alloc];
    let content: id = msg_send![content, initWithFrame: rect(0.0, 0.0, 340.0, 138.0)];
    let title = text_label(
        if known {
            tr("Update saved password?")
        } else {
            tr("Save password?")
        },
        14.0,
    );
    let _: () = msg_send![title, setFrame: rect(16.0, 106.0, 308.0, 20.0)];
    let site = text_label(&login.origin.to_string(), 11.0);
    let secondary: id = msg_send![class!(NSColor), secondaryLabelColor];
    let _: () = msg_send![site, setTextColor: secondary];
    let cell: id = msg_send![site, cell];
    let _: () = msg_send![cell, setLineBreakMode: 3usize]; // keep the end of a long host
    let _: () = msg_send![site, setFrame: rect(16.0, 88.0, 308.0, 16.0)];
    let field: id = msg_send![class!(NSTextField), alloc];
    let field: id = msg_send![field, initWithFrame: rect(16.0, 54.0, 308.0, 24.0)];
    set_text(field, &login.user);
    let placeholder = string(tr("User name"));
    let _: () = msg_send![field, setPlaceholderString: placeholder];
    let _: () = msg_send![field, setAccessibilityLabel: placeholder];
    let _: () = msg_send![placeholder, release];
    for view in [title, site, field] {
        let _: () = msg_send![content, addSubview: view];
    }
    let _: () = msg_send![field, release];
    for (index, (label, action)) in [
        (tr("Never"), sel!(neverSavePassword:)),
        (tr("Not Now"), sel!(dismissPassword:)),
        (
            if known { tr("Update") } else { tr("Save") },
            sel!(savePassword:),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let frame = rect(16.0 + 104.0 * index as f64, 14.0, 100.0, 28.0);
        let button = text_button(frame, label, controller, action);
        let _: () = msg_send![button, setBordered: YES];
        let _: () = msg_send![button, setBezelStyle: 1usize];
        let _: () = msg_send![content, addSubview: button];
    }
    let sheet = glass::sheet(content, 16.0, true);
    let _: () = msg_send![content, release];
    let window: id = *this.get_ivar("window");
    let root: id = msg_send![window, contentView];
    let _: () = msg_send![root, addSubview: sheet];
    (*shell(this)).offer = Some(Offer {
        origin: login.origin,
        password,
        sheet,
        field,
    });
    chrome::layout(this);
}

pub unsafe fn place_offer(this: &Object, right: f64, top: f64) {
    if let Some(offer) = &(*shell(this)).offer {
        let frame: NSRect = msg_send![offer.sheet, frame];
        let origin = NSPoint::new(
            (right - frame.size.width - 12.0).max(0.0),
            top - frame.size.height - 8.0,
        );
        let _: () = msg_send![offer.sheet, setFrameOrigin: origin];
    }
}

pub unsafe fn dismiss_offer(this: &Object) -> Option<Offer> {
    let offer = (*shell(this)).offer.take()?;
    // Its buttons may be handling the click that brought us here.
    let _: id = msg_send![offer.sheet, retain];
    let _: id = msg_send![offer.sheet, autorelease];
    let _: () = msg_send![offer.sheet, removeFromSuperview];
    Some(offer)
}

pub extern "C" fn save_password(this: &Object, _: Sel, _: id) {
    unsafe {
        let Some(offer) = dismiss_offer(this) else {
            return;
        };
        let user: id = msg_send![offer.field, stringValue];
        let login = Login {
            origin: offer.origin,
            user: text(user).unwrap_or_default().trim().to_owned(),
        };
        if let Err(error) = keychain::save(&login, &offer.password) {
            report_error("Could not save the password", &error);
        }
        focus_page(this);
        update_key(this);
        settings::refresh(this);
    }
}

pub extern "C" fn dismiss_password(this: &Object, _: Sel, _: id) {
    unsafe {
        dismiss_offer(this);
        focus_page(this);
    }
}

pub extern "C" fn never_save_password(this: &Object, _: Sel, _: id) {
    unsafe {
        if let Some(offer) = dismiss_offer(this) {
            let origin = offer.origin.to_string();
            settings::change(this, |prefs| prefs.never_save.push(origin));
            focus_page(this);
            settings::refresh(this);
        }
    }
}

// -------------------------------------------------------------------- filling

/// Run `then` on the main thread once the Mac's owner has confirmed.
unsafe fn authenticate(reason: &str, then: impl FnOnce() + 'static) {
    #[cfg(feature = "ui-test")]
    if std::env::var_os("RUSTCHROME_UI_SELFTEST").is_some() {
        then(); // nobody is there to touch the sensor
        return;
    }
    extern "C" {
        static _dispatch_main_q: c_void;
        fn dispatch_async_f(
            queue: *const c_void,
            context: *mut c_void,
            work: extern "C" fn(*mut c_void),
        );
    }
    type Work = Box<dyn FnOnce()>;
    extern "C" fn run(context: *mut c_void) {
        let work: Box<Work> = unsafe { Box::from_raw(context.cast()) };
        work();
    }
    let context: id = msg_send![class!(LAContext), new];
    // The answer arrives once, on a private queue; the closure waits here.
    let work: Work = Box::new(then);
    let work = std::cell::Cell::new(Box::into_raw(Box::new(work)));
    let answer = ConcreteBlock::new(move |allowed: BOOL, _: id| {
        let pointer = work.replace(std::ptr::null_mut());
        if pointer.is_null() {
            return;
        }
        if allowed == YES {
            dispatch_async_f(&raw const _dispatch_main_q, pointer.cast(), run);
        } else {
            drop(Box::from_raw(pointer));
        }
        let _: () = msg_send![context, release];
    })
    .copy();
    let reason = string(reason);
    let _: () = msg_send![context, evaluatePolicy: 2isize localizedReason: reason reply: &*answer];
    let _: () = msg_send![reason, release];
}

unsafe fn page_logins(this: &Object, view: id) -> Vec<Login> {
    let Some(origin) = page_url(this, view).as_deref().and_then(Origin::of) else {
        return Vec::new();
    };
    let mut logins = keychain::list().unwrap_or_else(|error| {
        eprintln!("RustChrome: could not list passwords: {error}");
        Vec::new()
    });
    logins.retain(|login| login.origin == origin);
    logins
}

/// Show the key only where it can do something.
pub unsafe fn update_key(this: &Object) {
    let view = active_view(this);
    let known = view != nil && !page_logins(this, view).is_empty();
    let button: id = *this.get_ivar("keyButton");
    let _: () = msg_send![button, setHidden: if known { NO } else { YES }];
}

pub extern "C" fn show_logins(this: &Object, _: Sel, sender: id) {
    unsafe {
        let controller = this as *const Object as id;
        let menu: id = msg_send![class!(NSMenu), new];
        for (index, login) in page_logins(this, active_view(this)).iter().enumerate() {
            let name = if login.user.is_empty() {
                tr("Password without a user name")
            } else {
                &login.user
            };
            let item = chrome::menu_item(menu, name, "", 0, sel!(fillLogin:), controller);
            let _: () = msg_send![item, setTag: index as isize];
        }
        chrome::separator(menu);
        chrome::menu_item(
            menu,
            tr("Manage Passwords…"),
            "",
            0,
            sel!(managePasswords:),
            controller,
        );
        let _: BOOL = msg_send![menu, popUpMenuPositioningItem: nil
            atLocation: NSPoint::new(0.0, -6.0) inView: sender];
        let _: () = msg_send![menu, release];
    }
}

pub extern "C" fn fill_login(this: &Object, _: Sel, sender: id) {
    unsafe {
        let index: isize = msg_send![sender, tag];
        let view = active_view(this);
        let Some(login) = page_logins(this, view).into_iter().nth(index as usize) else {
            return;
        };
        let controller = this as *const Object as id;
        let reason = say!("fill your password for {}", login.origin.host);
        authenticate(&reason, move || {
            let this = &*controller;
            // Time has passed. The tab may be gone, so compare it before using it.
            if view != active_view(this) {
                return;
            }
            let here = page_url(this, view).as_deref().and_then(Origin::of);
            if here.as_ref() != Some(&login.origin) {
                return;
            }
            match keychain::password(&login) {
                Ok(password) => fill(this, view, login, &password),
                Err(error) => report_error("Could not read the password", &error),
            }
        });
    }
}

unsafe fn fill(this: &Object, view: id, login: Login, password: &str) {
    let arguments: id = msg_send![class!(NSMutableDictionary), dictionary];
    for (key, value) in [
        ("origin", login.origin.to_string().as_str()),
        ("user", &login.user),
        ("password", password),
    ] {
        let key = string(key);
        let value = string(value);
        let _: () = msg_send![arguments, setObject: value forKey: key];
        let _: () = msg_send![key, release];
        let _: () = msg_send![value, release];
    }
    (*tab_state(this, view)).filled = Some(login);
    let done = ConcreteBlock::new(move |result: id, _: id| {
        let is_text: BOOL = if result == nil {
            NO
        } else {
            msg_send![result, isKindOfClass: class!(NSString)]
        };
        let answer = if is_text == YES { text(result) } else { None };
        let problem = match answer.as_deref() {
            Some("ok" | "name") => return,
            Some("none") => tr("There is no sign-in form on this page."),
            Some("insecure") => tr("This form would send your password without encryption."),
            _ => tr("The page changed before the password could be filled."),
        };
        report_error("Password not filled", &problem);
    })
    .copy();
    let source = string(FILL);
    let _: () = msg_send![view, callAsyncJavaScript: source arguments: arguments
        inFrame: nil inContentWorld: favicons::world() completionHandler: &*done];
    let _: () = msg_send![source, release];
}

// ------------------------------------------------------------------- managing

const CLIPBOARD_SECONDS: f64 = 60.0;

/// Copy a password after the user confirms. Clipboard managers are asked not to
/// keep it, other devices do not receive it, and it is cleared after a minute.
pub unsafe fn copy(this: &Object, login: Login) {
    let controller = this as *const Object as id;
    let reason = say!("copy your password for {}", login.origin.host);
    authenticate(&reason, move || {
        let password = match keychain::password(&login) {
            Ok(password) => password,
            Err(error) => {
                report_error("Could not read the password", &error);
                return;
            }
        };
        let board: id = msg_send![class!(NSPasteboard), generalPasteboard];
        let _: isize = msg_send![board, prepareForNewContentsWithOptions: 1usize]; // this Mac only
        for (kind, value) in [
            ("public.utf8-plain-text", password.as_str()),
            ("org.nspasteboard.ConcealedType", ""),
        ] {
            let kind = string(kind);
            let value = string(value);
            let _: BOOL = msg_send![board, setString: value forType: kind];
            let _: () = msg_send![kind, release];
            let _: () = msg_send![value, release];
        }
        let change: isize = msg_send![board, changeCount];
        let change: id = msg_send![class!(NSNumber), numberWithInteger: change];
        let _: () = msg_send![controller, performSelector: sel!(clearClipboard:)
            withObject: change afterDelay: CLIPBOARD_SECONDS];
    });
}

/// Only if nothing else was copied since.
pub extern "C" fn clear_clipboard(_: &Object, _: Sel, change: id) {
    unsafe {
        let board: id = msg_send![class!(NSPasteboard), generalPasteboard];
        let now: isize = msg_send![board, changeCount];
        let ours: isize = msg_send![change, integerValue];
        if now == ours {
            let _: isize = msg_send![board, clearContents];
        }
    }
}
