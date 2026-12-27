mod bookmarks;
mod content_rules;
#[cfg(any(target_os = "macos", all(test, unix)))]
mod disk;
#[cfg(any(target_os = "macos", test))]
mod downloads;
mod error_page;
mod history;
mod language;
mod layout;
mod logins;
mod mac_prefs;
mod navigation;
#[cfg(any(target_os = "macos", test))]
mod profiles;
mod spanish;
mod tabs;
mod updates;
mod zoom;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
mod resources;

#[cfg(target_os = "macos")]
fn main() {
    if let Err(error) = macos::run() {
        eprintln!("RustChrome: {error}");
        std::process::exit(1);
    }
}

#[cfg(not(target_os = "macos"))]
fn main() {
    eprintln!("rustchrome-macos requires macOS");
    std::process::exit(1);
}
