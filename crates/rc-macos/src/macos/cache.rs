//! The space each profile's cache takes, and emptying it. A cache holds copies
//! of pages and images. Cookies live elsewhere, so sites stay signed in.

use std::path::PathBuf;
use std::sync::Mutex;

use super::*;
use crate::disk;
use crate::profiles::{self as list, FIRST};

/// Sizes by profile id, from the thread that measures them.
static MEASURED: Mutex<Option<HashMap<String, u64>>> = Mutex::new(None);

/// WebKit names its folders after the app, or after the program outside one.
pub unsafe fn app_name() -> String {
    let bundle: id = msg_send![class!(NSBundle), mainBundle];
    let name: id = msg_send![bundle, bundleIdentifier];
    text(name).unwrap_or_else(|| "rustchrome-macos".into())
}

/// Where WebKit keeps a profile's cache.
pub unsafe fn folder(profile: &str) -> Option<PathBuf> {
    #[cfg(feature = "ui-test")]
    let test_store = std::env::var("RUSTCHROME_TEST_STORE").ok();
    #[cfg(not(feature = "ui-test"))]
    let test_store = None;
    let store = if profile == FIRST {
        test_store
    } else {
        Some(profile.to_owned()).filter(|id| list::valid_id(id))
    };
    if store.is_none() && profile != FIRST {
        return None;
    }
    let library = PathBuf::from(std::env::var_os("HOME")?).join("Library");
    let folder = match store {
        Some(id) => library
            .join("WebKit")
            .join(app_name())
            .join("WebsiteDataStore")
            .join(id.to_ascii_lowercase()),
        None => library.join("Caches").join(app_name()).join("WebKit"),
    };
    Some(folder.join("NetworkCache"))
}

/// Measure every profile in the background, then show the result.
pub unsafe fn measure(this: &Object) {
    let folders: Vec<_> = profiles::registry()
        .profiles
        .into_iter()
        .filter_map(|profile| Some((folder(&profile.id)?, profile.id)))
        .collect();
    let controller = this as *const Object as usize;
    std::thread::spawn(move || {
        let sizes = folders
            .into_iter()
            .map(|(folder, id)| (id, disk::used(&folder)))
            .collect();
        *MEASURED.lock().expect("measuring never panics") = Some(sizes);
        let _: () = msg_send![controller as id, performSelectorOnMainThread: sel!(cacheMeasured:)
            withObject: nil waitUntilDone: NO];
    });
}

pub extern "C" fn measured(this: &Object, _: Sel, _: id) {
    let sizes = MEASURED.lock().expect("measuring never panics").take();
    if let Some(sizes) = sizes {
        unsafe {
            (*shell(this)).caches = sizes;
            settings::refresh(this);
        }
    }
}

/// Another window has the profile open, so its files are in use.
pub fn in_use(profile: &str) -> bool {
    profile != profiles::current()
        && matches!(
            list::claim(&list::folder(&profiles::root(), profile)),
            Ok(Err(_))
        )
}

/// Empty one profile's cache. `done` gets the outcome.
pub unsafe fn clear(profile: &str, done: impl Fn(Result<(), String>) + 'static) {
    if profile == profiles::current() {
        privacy::remove_all_data(true, move || done(Ok(())));
        return;
    }
    // Hold the profile, so that nobody opens it while its files go.
    let _claim = match list::claim(&list::folder(&profiles::root(), profile)) {
        Ok(Ok(claim)) => claim,
        Ok(Err(_)) => return done(Err(tr("It is open in another window.").into())),
        Err(error) => return done(Err(error.to_string())),
    };
    let Some(folder) = folder(profile) else {
        return done(Err(tr("The cache was not found.").into()));
    };
    done(match std::fs::remove_dir_all(folder) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error.to_string()),
        _ => Ok(()),
    });
}

unsafe fn clear_and_measure(this: &Object, profile: &str) {
    let controller = this as *const Object as id;
    clear(profile, move |result| {
        if let Err(error) = result {
            report_error("Could not empty the cache", &error);
        }
        measure(&*controller);
    });
}

/// The button's tag is the profile's place in the list shown.
pub extern "C" fn clear_one(this: &Object, _: Sel, sender: id) {
    unsafe {
        let index: isize = msg_send![sender, tag];
        let rows = (*shell(this)).cache_rows.clone();
        if let Some(profile) = rows.get(index as usize) {
            clear_and_measure(this, profile);
        }
    }
}

pub extern "C" fn clear_all(this: &Object, _: Sel, _: id) {
    unsafe {
        for profile in (*shell(this)).cache_rows.clone() {
            if !in_use(&profile) {
                clear_and_measure(this, &profile);
            }
        }
    }
}
