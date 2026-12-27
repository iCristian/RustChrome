//! Self-test for profiles. The runner starts one process per step; the steps
//! share one data folder, so whatever leaks from one profile shows in the next.

use super::super::profiles;
use super::*;
use crate::logins::Origin;

fn login() -> keychain::Login {
    keychain::Login {
        origin: Origin::of("https://profile.example/").expect("a valid address"),
        user: profiles::current().to_owned(),
    }
}

fn error(error: impl std::fmt::Display) -> String {
    error.to_string()
}

/// The test page's size is above this.
const CACHED: u64 = 250_000;

unsafe fn cached(profile: &str) -> Result<u64, String> {
    let folder = cache::folder(profile).ok_or("the cache has no folder")?;
    Ok(crate::disk::used(&folder))
}

unsafe fn empty(profile: &str) -> Result<(), String> {
    let result = std::rc::Rc::new(std::cell::RefCell::new(None));
    let answer = result.clone();
    cache::clear(profile, move |done| *answer.borrow_mut() = Some(done));
    wait_until("the cache to empty", || result.borrow().is_some())?;
    result.take().expect("an answer")
}

/// Fill the open profile's cache, empty it from the settings, and fill it again.
unsafe fn check_cache(this: &Object, view: id, page: &str) -> Result<(), String> {
    let id = profiles::current();
    let full = || cached(id).is_ok_and(|size| size > CACHED);
    load(this, view, page);
    wait_until("the page to reach the cache", full)?;
    settings::show(this, settings::Panel::Settings);
    wait_until("the panel to show the size", || {
        (*shell(this))
            .caches
            .get(id)
            .is_some_and(|size| *size > CACHED)
    })?;
    let row = (*shell(this)).cache_rows.iter().position(|row| row == id);
    let button: id = msg_send![class!(NSButton), new];
    let _: () = msg_send![button, setTag: row.ok_or("the profile is not listed")? as isize];
    cache::clear_one(this, sel!(clearCache:), button);
    let _: () = msg_send![button, release];
    wait_until("the panel to show less", || {
        (*shell(this))
            .caches
            .get(id)
            .is_some_and(|size| *size < CACHED)
    })?;
    settings::show(this, settings::Panel::Closed);
    load(this, view, &format!("{page}?again"));
    wait_until("the cache to fill again", full)
}

pub unsafe fn run(controller: id, step: &str) -> Result<(), String> {
    let this = &*controller;
    let view = active_view(this);
    let start = std::env::var("RUSTCHROME_START_URL").map_err(error)?;
    let cookie = |view: id, expected: &str| {
        load(this, view, &format!("{start}rc-check-cookie"));
        wait_for_title(view, expected).map_err(|error| {
            let title: id = msg_send![view, title];
            format!("{error}, but {:?}", text(title))
        })
    };
    let set = |view: id| {
        load(this, view, &format!("{start}rc-set-normal"));
        wait_for_url(view, &format!("{start}rc-set-normal"))?;
        cookie(view, "COOKIE_NORMAL")
    };
    let bookmarks = || crate::bookmarks::load(&rc_core::store::bookmarks_path()).map_err(error);
    let id = std::env::var("RUSTCHROME_TEST_PROFILE").map_err(error)?;
    let folder = crate::profiles::folder(&profiles::root(), &id);
    match step {
        // Leave a cookie, a bookmark and a password in the first profile.
        "first" => {
            set(view)?;
            crate::bookmarks::save(&rc_core::store::bookmarks_path(), "Kept", &start)
                .map_err(error)?;
            keychain::save(&login(), "first secret")?;
        }
        // A second profile, and then a guest, must see none of them.
        "second" | "guest" => {
            let guest = step == "guest";
            if profiles::is_guest() != guest || is_private(view) != guest {
                return Err("the wrong kind of profile is open".into());
            }
            if !guest && rc_core::data_dir() != folder {
                return Err("the profile uses another folder".into());
            }
            cookie(view, "COOKIE_NONE")?;
            if !bookmarks()?.is_empty() || !keychain::list()?.is_empty() {
                return Err("bookmarks or passwords leaked from another profile".into());
            }
            set(view)?;
            if guest {
                // Guest tabs share a session, unlike private ones.
                new_tab(this, sel!(newTab:), nil);
                cookie(active_view(this), "COOKIE_NORMAL")?;
                if crate::history::path().exists() {
                    return Err("a guest's visits were written to history".into());
                }
                let folder = rc_core::data_dir();
                profiles::will_terminate(this, sel!(x), nil);
                if folder.exists() {
                    return Err("the guest's folder was left behind".into());
                }
            } else {
                keychain::save(&login(), "second secret")?;
                check_cache(this, view, &format!("{start}cached"))?;
                cookie(view, "COOKIE_NORMAL").map_err(|_| "emptying the cache removed a cookie")?;
                wait_until("history", || crate::history::path().exists())?;
            }
        }
        // Back in the first one: nothing changed, and the other can be deleted.
        "delete" => {
            cookie(view, "COOKIE_NORMAL")?;
            if bookmarks()?.len() != 1 || keychain::list()? != [login()] {
                return Err("the first profile changed".into());
            }
            if !folder.exists() {
                return Err("the second profile left no data to delete".into());
            }
            // Its cache can be emptied from here, because it is closed.
            if cached(&id)? < CACHED {
                return Err("the second profile left no cache".into());
            }
            empty(&id)?;
            if cached(&id)? != 0 || !folder.exists() {
                return Err("emptying another profile's cache did not work".into());
            }
            let result = std::rc::Rc::new(std::cell::RefCell::new(None));
            let answer = result.clone();
            profiles::delete(&id, move |done| *answer.borrow_mut() = Some(done));
            wait_until("the profile to be deleted", || result.borrow().is_some())?;
            result.take().expect("an answer")?;
            let list = crate::profiles::load(&profiles::root()).map_err(error)?;
            if folder.exists() || list.get(&id).is_some() {
                return Err("the deleted profile left something behind".into());
            }
            if keychain::list()? != [login()] {
                return Err("deleting a profile touched another one's passwords".into());
            }
            keychain::delete(&login())?;
        }
        _ => return Err(format!("unknown step: {step}")),
    }
    println!("Profiles: {step} passed");
    Ok(())
}
