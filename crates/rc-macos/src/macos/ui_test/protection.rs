//! Self-test for blocking, cookies, passwords and the privacy script. The page
//! is served from `localhost` and the "tracker" from `127.0.0.1`, which WebKit
//! treats as two different sites.

use super::*;
use crate::logins::Origin;

pub unsafe fn run(controller: id) -> Result<(), String> {
    let this = &*controller;
    forget_logins()?;
    let result = check_address(this)
        .and_then(|()| check_blocking(this))
        .and_then(|()| check_cookies(this))
        .and_then(|()| check_passwords(this))
        .and_then(|()| check_script(this));
    forget_logins()?;
    result
}

/// Only touches items the self-test saved.
unsafe fn forget_logins() -> Result<(), String> {
    for login in keychain::list()? {
        keychain::delete(&login)?;
    }
    Ok(())
}

/// The test server under the names `localhost` and `127.0.0.1`.
fn addresses() -> Result<(String, String), String> {
    let start = std::env::var("RUSTCHROME_START_URL").map_err(|error| error.to_string())?;
    let page = start.replace("127.0.0.1", "localhost");
    Ok((page, start))
}

unsafe fn rebuilt(this: &Object, action: impl FnOnce()) -> Result<(), String> {
    (*shell(this)).rules_ready = false;
    action();
    wait_until("new blocking rules", || (*shell(this)).rules_ready)
}

/// A page must not appear under another site's address.
unsafe fn check_address(this: &Object) -> Result<(), String> {
    let (site, other) = addresses()?;
    let view = active_view(this);
    let page = format!("{site}?tab=address");
    load(this, view, &page);
    wait_for_url(view, &page)?;
    wait_until("the page", || {
        page_url(this, view).as_deref() == Some(page.as_str())
    })?;
    script(view, &format!("location = '{other}stall'; 0"));
    wait_until("the slow navigation", || {
        webkit_url(view).is_some_and(|url| url.ends_with("/stall"))
    })?;
    let field: id = *this.get_ivar("address");
    let shown: id = msg_send![field, stringValue];
    if page_url(this, view).as_deref() != Some(page.as_str())
        || text(shown) != Some(crate::navigation::omnibox(&page))
    {
        return Err("a page is shown under the address of a site that has not loaded".into());
    }
    stop(this, sel!(stopLoading:), nil);
    script(view, "history.pushState(0, '', '/moved'); 0");
    wait_until("the address to follow pushState", || {
        page_url(this, view).is_some_and(|url| url.ends_with("/moved"))
    })?;

    // Nor may it rewrite the error page of a tab it opened. The address is that of
    // the "tracker", so this also checks that links to one still open.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").map_err(|e| e.to_string())?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    drop(listener);
    script(
        view,
        &format!("window.opened = window.open('http://127.0.0.1:{port}/'); 0"),
    );
    wait_until("the new tab", || active_view(this) != view)?;
    let failed = active_view(this);
    wait_for_title(failed, "Page not available")?;
    script(
        view,
        "try { opened.document.body.textContent = 'x'; document.title = 'rewritten'; }
         catch (e) { document.title = 'kept out'; } 0",
    );
    wait_for_title(view, "kept out")?;
    close_tab(this, sel!(closeTab:), nil);
    println!("Pages cannot pose as another address");
    Ok(())
}

unsafe fn check_blocking(this: &Object) -> Result<(), String> {
    let (site, _) = addresses()?;
    let view = active_view(this);
    let page = format!("{site}tracker-page");
    let expect = |title: &str| {
        load(this, view, &page);
        wait_for_url(view, &page)?;
        wait_for_title(view, title)
    };
    expect("IMAGE BLOCKED, SCRIPT BLOCKED")?;
    rebuilt(this, || privacy::toggle_shield(this, sel!(x), nil))?;
    expect("IMAGE LOADED, SCRIPT LOADED")
        .map_err(|error| format!("turning the shield off: {error}"))?;
    rebuilt(this, || privacy::toggle_shield(this, sel!(x), nil))?;
    expect("IMAGE BLOCKED, SCRIPT BLOCKED")?;
    if !rc_core::filter::load_shields().is_empty() {
        return Err("turning the shield back on left an exception behind".into());
    }
    println!("Tracker blocking and the per-site switch passed");
    Ok(())
}

unsafe fn check_cookies(this: &Object) -> Result<(), String> {
    let (site, tracker) = addresses()?;
    let view = active_view(this);
    // Without the blocking rule, the cookie rule has to do the work.
    rebuilt(this, || settings::set(this, "block_trackers", "false"))?;
    load(this, view, &format!("{tracker}rc-set-normal"));
    wait_for_url(view, &format!("{tracker}rc-set-normal"))?;
    load(this, view, &format!("{tracker}cookie-page"));
    wait_for_title(view, "SENT NORMAL")?;
    load(this, view, &format!("{site}cookie-page"));
    wait_for_title(view, "SENT NONE")?;

    // Clearing one site leaves the others alone.
    load(this, view, &format!("{site}rc-set-normal"));
    wait_for_url(view, &format!("{site}rc-set-normal"))?;
    let cleared = std::rc::Rc::new(std::cell::Cell::new(false));
    let done = cleared.clone();
    privacy::remove_site_data(normal_store(), "localhost".into(), move || done.set(true));
    wait_until("one site's data to go", || cleared.get())?;
    load(this, view, &format!("{site}rc-check-cookie"));
    wait_for_title(view, "COOKIE_NONE")?;
    load(this, view, &format!("{tracker}rc-check-cookie"));
    wait_for_title(view, "COOKIE_NORMAL")?;
    rebuilt(this, || settings::set(this, "block_trackers", "true"))?;
    println!("Third-party cookies and clearing one site passed");
    Ok(())
}

unsafe fn sign_in(view: id, user: &str, password: &str) {
    script(
        view,
        &format!(
            "document.title = 'form'; user.value = '{user}'; pass.value = '{password}';
             form.requestSubmit(); 0"
        ),
    );
    spin(0.4);
}

unsafe fn check_passwords(this: &Object) -> Result<(), String> {
    let (site, other) = addresses()?;
    let view = active_view(this);
    let page = format!("{site}login");
    let open = |url: &str| {
        load(this, view, url);
        wait_for_url(view, url)
    };
    open(&page)?;
    script(
        view,
        "document.title = 'handler ' + !!window.webkit?.messageHandlers?.rustchromeLogin; 0",
    );
    wait_for_title(view, "handler false")?;
    script(
        view,
        "pass.value = 'x'; form.dispatchEvent(new Event('submit', {bubbles: true})); 0",
    );
    spin(0.4);
    if (*shell(this)).offer.is_some() {
        return Err("a script faked a sign-in".into());
    }

    sign_in(view, "ana", "first secret");
    if (*shell(this)).offer.is_none() {
        return Err("signing in did not offer to save the password".into());
    }
    if !keychain::list()?.is_empty() {
        return Err("a password was saved before the user agreed".into());
    }
    passwords::save_password(this, sel!(x), nil);
    let origin = Origin::of(&page).ok_or("the test page has no origin")?;
    let login = keychain::Login {
        origin,
        user: "ana".into(),
    };
    if keychain::list()? != [login.clone()] || keychain::password(&login)? != "first secret" {
        return Err("the Keychain does not hold the saved password".into());
    }
    sign_in(view, "ana", "second secret");
    passwords::save_password(this, sel!(x), nil);
    if keychain::list()?.len() != 1 || keychain::password(&login)? != "second secret" {
        return Err("saving again did not replace the password".into());
    }

    // Filling, on the saved origin only.
    let key = || {
        let hidden: BOOL = msg_send![*this.get_ivar::<id>("keyButton"), isHidden];
        hidden == NO
    };
    open(&page)?;
    let choice: id = msg_send![class!(NSMenuItem), new];
    let _: () = msg_send![choice, setTag: 0isize];
    if !key() {
        return Err("the saved password is not offered on its site".into());
    }
    passwords::fill_login(this, sel!(x), choice);
    wait_for_title(view, "ana / second secret")?;
    script(view, "form.requestSubmit(); 0");
    spin(0.4);
    if (*shell(this)).offer.is_some() {
        return Err("a password that came from the Keychain was offered again".into());
    }
    sign_in(view, "ana", "corrected secret");
    if passwords::dismiss_offer(this).is_none() {
        return Err("a corrected password was not offered as an update".into());
    }
    open(&format!("{other}login"))?;
    if key() {
        return Err("a password is offered to another site".into());
    }
    passwords::fill_login(this, sel!(x), choice);
    spin(0.3);
    let title: id = msg_send![view, title];
    if text(title).as_deref() != Some("Sign in") {
        return Err("a password was filled on another site".into());
    }

    // "Never" is remembered; private tabs do not offer at all.
    sign_in(view, "eva", "third secret");
    passwords::never_save_password(this, sel!(x), nil);
    sign_in(view, "eva", "third secret");
    if (*shell(this)).offer.is_some() || keychain::list()?.len() != 1 {
        return Err("\"Never\" was not respected".into());
    }
    add_tab(this, &page, true).map_err(str::to_string)?;
    let private = active_view(this);
    wait_for_url(private, &page)?;
    sign_in(private, "eva", "third secret");
    if (*shell(this)).offer.is_some() {
        return Err("a private tab offered to save a password".into());
    }
    close_tab(this, sel!(closeTab:), nil);

    let settings_file = std::fs::read_to_string(crate::mac_prefs::path()).unwrap_or_default();
    if settings_file.contains("secret") {
        return Err("a password reached the settings file".into());
    }
    let _: () = msg_send![choice, release];
    println!("Saving, replacing, filling and refusing passwords passed");
    Ok(())
}

/// By default the script changes private tabs only. Its report goes to a file,
/// which `privacy_check.py` compares with another run's.
unsafe fn check_script(this: &Object) -> Result<(), String> {
    let (site, _) = addresses()?;
    let page = format!("{site}?tab=script");
    let native = "document.title = 'native ' + \
        HTMLCanvasElement.prototype.toDataURL.toString().includes('[native code]'); 0";
    let view = active_view(this);
    load(this, view, &page);
    wait_for_url(view, &page)?;
    script(view, native);
    wait_for_title(view, "native true")?;

    add_tab(this, &page, true).map_err(str::to_string)?;
    let private = active_view(this);
    wait_for_url(private, &page)?;
    script(private, native);
    wait_for_title(private, "native false")?;
    if let Some(report) = std::env::var_os("RUSTCHROME_PROBE_REPORT") {
        let html = string(&rc_core::privacy::probe_html());
        let _: id = msg_send![private, loadHTMLString: html baseURL: nil];
        let _: () = msg_send![html, release];
        let read = || {
            let title: id = msg_send![private, title];
            text(title).filter(|title| title.starts_with('{'))
        };
        wait_until("the privacy probe", || read().is_some())?;
        std::fs::write(report, read().unwrap_or_default()).map_err(|error| error.to_string())?;
    }
    println!("The privacy script runs in private tabs only");
    Ok(())
}
