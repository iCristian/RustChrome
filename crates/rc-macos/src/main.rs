mod bookmarks;
#[cfg(any(target_os = "macos", test))]
mod downloads;
mod history;
mod navigation;
mod tabs;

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
