//! Looks for a new version on GitHub, asks, and installs it.
//!
//! A package is installed only if it carries our signature, holds this app, and
//! is the version that was offered. The new app then takes the old one's place in
//! a single step, so a failure at any point leaves the old one working.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use super::*;
use crate::updates::{self as rules, Update};

const BUNDLE_ID: &str = "org.rustchrome.browser";
const FIRST_CHECK_SECONDS: f64 = 10.0;

#[derive(Clone, Debug, Default, PartialEq)]
pub enum State {
    #[default]
    Idle,
    Checking,
    Current,
    Available(Update),
    Installing(String),
    /// On disk, and running from the next start.
    Installed(String),
    Failed(String),
}

/// How an installation went, from the thread that did it.
static FINISHED: Mutex<Option<Result<String, String>>> = Mutex::new(None);

#[link(name = "Security", kind = "framework")]
extern "C" {
    static kSecAttrKeyType: id;
    static kSecAttrKeyTypeECSECPrimeRandom: id;
    static kSecAttrKeyClass: id;
    static kSecAttrKeyClassPublic: id;
    static kSecKeyAlgorithmECDSASignatureMessageX962SHA256: id;
    fn SecKeyCreateWithData(data: id, attributes: id, error: *mut id) -> id;
    fn SecKeyVerifySignature(key: id, algorithm: id, data: id, signature: id, error: *mut id)
        -> u8;
}

/// The self-test replaces GitHub, the key and the installed app with its own.
fn test_value(_name: &str) -> Option<String> {
    #[cfg(feature = "ui-test")]
    return std::env::var(_name).ok();
    #[cfg(not(feature = "ui-test"))]
    None
}

fn list_address() -> String {
    test_value("RUSTCHROME_TEST_UPDATES").map_or_else(
        || {
            format!(
                "https://api.github.com/repos/{}/releases?per_page=20",
                rules::REPOSITORY
            )
        },
        |base| format!("{base}releases"),
    )
}

fn download_prefix() -> String {
    test_value("RUSTCHROME_TEST_UPDATES").unwrap_or_else(|| {
        format!(
            "https://github.com/{}/releases/download/",
            rules::REPOSITORY
        )
    })
}

/// The app this process runs from, or `None` for the bare binary.
unsafe fn installed_app() -> Option<PathBuf> {
    if let Some(path) = test_value("RUSTCHROME_TEST_APP") {
        return Some(path.into());
    }
    let bundle: id = msg_send![class!(NSBundle), mainBundle];
    let path: id = msg_send![bundle, bundlePath];
    let path = PathBuf::from(text(path)?);
    path.extension()
        .is_some_and(|kind| kind == "app")
        .then_some(path)
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |time| time.as_secs())
}

unsafe fn set_state(this: &Object, state: State) {
    (*shell(this)).update = state;
    settings::refresh(this);
}

// ------------------------------------------------------------------- looking

/// Fetch `address` without cookies, cache or anything else that identifies the
/// user. `done` runs on the main thread.
unsafe fn fetch(address: &str, done: impl Fn(Result<Vec<u8>, String>) + 'static) {
    let configuration: id = msg_send![
        class!(NSURLSessionConfiguration),
        ephemeralSessionConfiguration
    ];
    let _: () = msg_send![configuration, setTimeoutIntervalForRequest: 30.0f64];
    let _: () = msg_send![configuration, setTimeoutIntervalForResource: 600.0f64];
    let headers: id = msg_send![class!(NSMutableDictionary), dictionary];
    // The system's own would name the version of macOS and the user's languages.
    for (name, value) in [("User-Agent", "RustChrome"), ("Accept-Language", "en")] {
        let name = string(name);
        let value = string(value);
        let _: () = msg_send![headers, setObject: value forKey: name];
        let _: () = msg_send![name, release];
        let _: () = msg_send![value, release];
    }
    let _: () = msg_send![configuration, setHTTPAdditionalHeaders: headers];
    let queue: id = msg_send![class!(NSOperationQueue), mainQueue];
    let session: id = msg_send![class!(NSURLSession), sessionWithConfiguration: configuration
        delegate: nil delegateQueue: queue];
    let address = string(address);
    let url: id = msg_send![class!(NSURL), URLWithString: address];
    let _: () = msg_send![address, release];
    if url == nil {
        done(Err(tr("The address is not valid.").into()));
        return;
    }
    let finished = ConcreteBlock::new(move |data: id, response: id, error: id| {
        if error != nil {
            let reason: id = msg_send![error, localizedDescription];
            done(Err(text(reason).unwrap_or_default()));
            return;
        }
        let is_http: BOOL = if response == nil {
            NO
        } else {
            msg_send![response, isKindOfClass: class!(NSHTTPURLResponse)]
        };
        let status: isize = if is_http == YES {
            msg_send![response, statusCode]
        } else {
            0
        };
        let length: usize = if data == nil {
            0
        } else {
            msg_send![data, length]
        };
        if status != 200 {
            done(Err(say!("GitHub answered with error {}.", status)));
        } else if length == 0 || length as u64 > rules::LARGEST {
            done(Err(tr("The download is damaged.").into()));
        } else {
            let start: *const u8 = msg_send![data, bytes];
            done(Ok(std::slice::from_raw_parts(start, length).to_vec()));
        }
    })
    .copy();
    let task: id = msg_send![session, dataTaskWithURL: url completionHandler: &*finished];
    let _: () = msg_send![task, resume];
    let _: () = msg_send![session, finishTasksAndInvalidate];
}

/// Look for a new version. When nobody asked for it, stay quiet unless there is one.
pub unsafe fn check(this: &Object, by_hand: bool) {
    if matches!(
        (*shell(this)).update,
        State::Checking | State::Installing(_) | State::Installed(_)
    ) {
        return;
    }
    let root = profiles::root();
    let mut memory = rules::load(&root);
    memory.checked = now();
    if let Err(error) = rules::save(&root, &memory) {
        eprintln!("RustChrome: could not remember the check for updates: {error}");
    }
    set_state(this, State::Checking);
    let controller = this as *const Object as id;
    fetch(&list_address(), move |answer| {
        let this = &*controller;
        let architecture = if cfg!(target_arch = "aarch64") {
            "arm64"
        } else {
            "x86_64"
        };
        let found = answer.and_then(|list| {
            rules::newest(&list, rules::CURRENT, architecture, &download_prefix())
                .map_err(|error| error.to_string())
        });
        match found {
            Ok(None) => set_state(this, State::Current),
            Ok(Some(update)) => {
                // Another window may have installed it already.
                let on_disk = installed_app().and_then(|app| property(&app, VERSION));
                if on_disk.as_deref() == Some(&update.version) {
                    set_state(this, State::Installed(update.version));
                    return;
                }
                set_state(this, State::Available(update.clone()));
                if !by_hand && memory.skipped != update.version {
                    offer(this, &update.version);
                }
            }
            Err(error) if by_hand => set_state(this, State::Failed(error)),
            Err(error) => {
                eprintln!("RustChrome: could not look for updates: {error}");
                set_state(this, State::Idle);
            }
        }
    });
}

/// Once after the start and then every hour, to notice when a day has passed.
pub extern "C" fn check_if_due(this: &Object, _: Sel, _: id) {
    unsafe {
        let wanted = (*shell(this)).prefs.check_updates && !profiles::is_guest();
        let idle = matches!((*shell(this)).update, State::Idle | State::Current);
        if wanted && idle && rules::load(&profiles::root()).due(now()) {
            check(this, false);
        }
    }
}

pub unsafe fn start(controller: id) {
    #[cfg(feature = "ui-test")]
    if std::env::var_os("RUSTCHROME_UI_SELFTEST").is_some() {
        return; // the self-test must not depend on GitHub
    }
    // Not at once: the first page comes first.
    let _: () = msg_send![controller, performSelector: sel!(checkUpdatesIfDue:)
        withObject: nil afterDelay: FIRST_CHECK_SECONDS];
    let _: id = msg_send![class!(NSTimer), scheduledTimerWithTimeInterval: 3600.0f64
        target: controller selector: sel!(checkUpdatesIfDue:) userInfo: nil repeats: YES];
}

// -------------------------------------------------------------------- asking

/// A question attached to the window, so that it does not interrupt other apps.
/// `answer` gets the position of the button.
unsafe fn question(
    this: &Object,
    title: &str,
    details: &str,
    buttons: &[&str],
    answer: impl Fn(isize) + 'static,
) {
    let alert: id = msg_send![class!(NSAlert), new];
    let title = string(title);
    let details = string(details);
    let _: () = msg_send![alert, setMessageText: title];
    let _: () = msg_send![alert, setInformativeText: details];
    let _: () = msg_send![title, release];
    let _: () = msg_send![details, release];
    for label in buttons {
        let label = string(label);
        let _: id = msg_send![alert, addButtonWithTitle: label];
        let _: () = msg_send![label, release];
    }
    let done = ConcreteBlock::new(move |response: isize| {
        answer(response - 1000);
        let _: id = msg_send![alert, autorelease];
    })
    .copy();
    let window: id = *this.get_ivar("window");
    let _: () = msg_send![alert, beginSheetModalForWindow: window completionHandler: &*done];
}

unsafe fn offer(this: &Object, version: &str) {
    let controller = this as *const Object as id;
    let offered = version.to_owned();
    question(
        this,
        &say!("RustChrome {} is available", version),
        &say!(
            "You have version {}. Do you want to update now? You can keep browsing meanwhile.",
            rules::CURRENT
        ),
        &[tr("Update"), tr("Later"), tr("Skip This Version")],
        move |button| match button {
            0 => install(&*controller),
            2 => {
                let root = profiles::root();
                let mut memory = rules::load(&root);
                memory.skipped = offered.clone();
                if let Err(error) = rules::save(&root, &memory) {
                    eprintln!("RustChrome: could not remember the skipped version: {error}");
                }
            }
            _ => {}
        },
    );
}

/// The button in Settings does whatever comes next.
pub extern "C" fn next_step(this: &Object, _: Sel, _: id) {
    unsafe {
        match (*shell(this)).update {
            State::Available(_) => install(this),
            State::Installed(_) => restart(this),
            _ => check(this, true),
        }
    }
}

pub extern "C" fn show_and_check(this: &Object, _: Sel, _: id) {
    unsafe {
        settings::show(this, settings::Panel::Settings);
        check(this, true);
    }
}

/// What Settings says, the button's title, and whether it can be pressed.
pub unsafe fn describe(this: &Object) -> (String, String, bool) {
    let look = tr("Check for Updates").to_owned();
    match &(*shell(this)).update {
        State::Idle => {
            let checked = rules::load(&profiles::root()).checked;
            let status = if checked == 0 {
                tr("Not checked for new versions yet.").to_owned()
            } else {
                let date: id = msg_send![class!(NSDate),
                    dateWithTimeIntervalSince1970: checked as f64];
                let date: id = msg_send![class!(NSDateFormatter), localizedStringFromDate: date
                    dateStyle: 2usize timeStyle: 1usize];
                say!("Last checked: {}", text(date).unwrap_or_default())
            };
            (status, look, true)
        }
        State::Checking => (tr("Checking…").to_owned(), look, false),
        State::Current => (tr("You have the latest version.").to_owned(), look, true),
        State::Available(update) => (
            say!("Version {} is available.", update.version),
            say!("Update to {}", update.version),
            true,
        ),
        State::Installing(version) => (
            say!("Downloading and checking version {}…", version),
            say!("Update to {}", version),
            false,
        ),
        State::Installed(version) => (
            say!("Version {} is installed. Restart to use it.", version),
            tr("Restart RustChrome").to_owned(),
            true,
        ),
        State::Failed(reason) => (say!("Could not update: {}", reason), look, true),
    }
}

// ---------------------------------------------------------------- installing

pub unsafe fn install(this: &Object) {
    let State::Available(update) = (*shell(this)).update.clone() else {
        return;
    };
    let Some(app) = installed_app() else {
        // The bare binary, as developers run it, has no app to replace.
        let page = format!("https://github.com/{}/releases", rules::REPOSITORY);
        if let Err(error) = add_tab(this, &page, false) {
            report_error("Could not open a new tab", &error);
        }
        return;
    };
    set_state(this, State::Installing(update.version.clone()));
    let controller = this as *const Object as id;
    fetch(&update.signature.clone(), move |signature| {
        let signature = match signature {
            Ok(signature) => signature,
            Err(error) => return set_state(&*controller, State::Failed(error)),
        };
        let version = update.version.clone();
        let app = app.clone();
        fetch(&update.package, move |package| {
            let package = match package {
                Ok(package) => package,
                Err(error) => return set_state(&*controller, State::Failed(error)),
            };
            let (signature, version, app) = (signature.clone(), version.clone(), app.clone());
            let language = crate::language::current();
            let controller = controller as usize;
            std::thread::spawn(move || {
                crate::language::set_current(language); // it is kept per thread
                let result = replace(&package, &signature, &version, &app).map(|()| version);
                *FINISHED.lock().expect("installing never panics") = Some(result);
                let _: () = msg_send![controller as id, performSelectorOnMainThread:
                    sel!(updateInstalled:) withObject: nil waitUntilDone: NO];
            });
        });
    });
}

pub extern "C" fn installed(this: &Object, _: Sel, _: id) {
    let result = FINISHED.lock().expect("installing never panics").take();
    unsafe {
        match result {
            Some(Ok(version)) => {
                set_state(this, State::Installed(version.clone()));
                let controller = this as *const Object as id;
                question(
                    this,
                    &say!("RustChrome {} is installed", version),
                    tr("Restart to use it. The open tabs will close. If you wait, it starts the next time you open RustChrome."),
                    &[tr("Restart Now"), tr("Later")],
                    move |button| {
                        if button == 0 {
                            restart(&*controller);
                        }
                    },
                );
            }
            Some(Err(error)) => {
                eprintln!("RustChrome: could not update: {error}");
                set_state(this, State::Failed(error));
            }
            None => {}
        }
    }
}

unsafe fn data(bytes: &[u8]) -> id {
    msg_send![class!(NSData), dataWithBytes: bytes.as_ptr().cast::<c_void>() length: bytes.len()]
}

unsafe fn is_signed(package: &[u8], signature: &[u8]) -> bool {
    let key = test_value("RUSTCHROME_TEST_UPDATE_KEY");
    let Some(key) = rules::bytes(key.as_deref().unwrap_or(rules::PUBLIC_KEY)) else {
        return false;
    };
    let pool: id = msg_send![class!(NSAutoreleasePool), new];
    let attributes: id = msg_send![class!(NSMutableDictionary), dictionary];
    let _: () = msg_send![attributes, setObject: kSecAttrKeyTypeECSECPrimeRandom
        forKey: kSecAttrKeyType];
    let _: () = msg_send![attributes, setObject: kSecAttrKeyClassPublic forKey: kSecAttrKeyClass];
    let key = SecKeyCreateWithData(data(&key), attributes, std::ptr::null_mut());
    let valid = key != nil
        && SecKeyVerifySignature(
            key,
            kSecKeyAlgorithmECDSASignatureMessageX962SHA256,
            data(package),
            data(signature),
            std::ptr::null_mut(),
        ) == 1;
    if key != nil {
        let _: () = msg_send![key, release];
    }
    let _: () = msg_send![pool, drain];
    valid
}

const VERSION: &str = "CFBundleShortVersionString";

fn property(app: &Path, name: &str) -> Option<String> {
    let output = Command::new("/usr/libexec/PlistBuddy")
        .args(["-c", &format!("Print :{name}")])
        .arg(app.join("Contents/Info.plist"))
        .output()
        .ok()?;
    let value = String::from_utf8(output.stdout).ok()?;
    output.status.success().then(|| value.trim().to_owned())
}

fn succeeds(command: &mut Command) -> bool {
    command.output().is_ok_and(|output| output.status.success())
}

/// Removes the working folder, whatever happens.
struct Workplace(PathBuf);

impl Drop for Workplace {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Check the package and put its app in the place of `app`.
fn replace(package: &[u8], signature: &[u8], version: &str, app: &Path) -> Result<(), String> {
    if !unsafe { is_signed(package, signature) } {
        return Err(tr("The package is not signed by RustChrome, so it was not installed.").into());
    }
    let in_place = tr(
        "RustChrome cannot replace itself here. Move it to the Applications folder and try again.",
    );
    // Beside the app, because only then can the two change places in one step.
    let parent = app.parent().ok_or(in_place)?;
    let work = Workplace(parent.join(format!(".RustChrome-update-{}", std::process::id())));
    std::fs::create_dir(&work.0).map_err(|_| in_place)?;
    let damaged = || tr("The download is damaged.").to_owned();
    let zip = work.0.join("package.zip");
    std::fs::write(&zip, package).map_err(|error| error.to_string())?;
    let unpacked = Command::new("/usr/bin/ditto")
        .args(["-x", "-k"])
        .args([&zip, &work.0])
        .output();
    if !unpacked.is_ok_and(|output| output.status.success()) {
        return Err(damaged());
    }
    let new = work.0.join("RustChrome.app");
    let is_folder = std::fs::symlink_metadata(&new).is_ok_and(|found| found.is_dir());
    if !is_folder
        || property(&new, "CFBundleIdentifier").as_deref() != Some(BUNDLE_ID)
        // An old package, signed by us long ago, must not pass for a new one.
        || property(&new, VERSION).as_deref() != Some(version)
        || !succeeds(
            Command::new("/usr/bin/codesign")
                .args(["--verify", "--deep", "--strict"])
                .arg(&new),
        )
    {
        return Err(damaged());
    }
    let path = |path: &Path| {
        use std::os::unix::ffi::OsStrExt;
        std::ffi::CString::new(path.as_os_str().as_bytes()).map_err(|error| error.to_string())
    };
    let (new, old) = (path(&new)?, path(app)?);
    // In one step: there is a complete app in this place at every moment.
    if unsafe { libc::renamex_np(new.as_ptr(), old.as_ptr(), libc::RENAME_SWAP) } != 0 {
        return Err(in_place.into());
    }
    Ok(())
}

/// Quit, and open the app again with the same profile.
unsafe fn restart(_this: &Object) {
    let Some(app) = installed_app() else { return };
    let profile = profiles::current();
    let arguments = if profile.is_empty() {
        vec!["--guest"]
    } else {
        vec!["--profile", profile]
    };
    // Quitting may take a moment: it can wait for WebKit to clear its data.
    let script = "app=$2; for i in $(/usr/bin/seq 150); do /bin/kill -0 \"$1\" 2>/dev/null || \
                  { shift 2; exec /usr/bin/open -n \"$app\" --args \"$@\"; }; /bin/sleep 0.2; done";
    let started = Command::new("/bin/sh")
        .args(["-c", script, "sh", &std::process::id().to_string()])
        .arg(app)
        .args(arguments)
        .spawn();
    if let Err(error) = started {
        report_error("Could not restart RustChrome", &error);
        return;
    }
    let application: id = msg_send![class!(NSApplication), sharedApplication];
    let _: () = msg_send![application, terminate: nil];
}
