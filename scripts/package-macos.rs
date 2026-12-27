//! Builds RustChrome.app, a ZIP and a DMG. Run it from the repository root:
//!
//!   mkdir -p target
//!   rustc --edition 2021 scripts/package-macos.rs -o target/package-macos
//!   ./target/package-macos target/macos-distribution

use std::env;
use std::ffi::OsString;
use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

const USAGE: &str = "\
Usage: package-macos <new-output-directory> [options]

Options:
  --universal                  Build for both arm64 and x86_64
  --sign IDENTITY              Sign with this Developer ID Application identity
                               (default: ad hoc signature)
  --notarize KEYCHAIN_PROFILE  Notarize and staple using a notarytool keychain
                               profile; requires --sign
  --update-key FILE            Sign the ZIP with this private key, so that installed
                               copies accept it as an update
  --help                       Show this help

Environment:
  RUSTCHROME_BUILD_NUMBER      CFBundleVersion, digits and dots (default: 1)";

const MANIFEST: &str = "crates/rc-macos/Cargo.toml";
/// Holds the public key that installed copies check updates with.
const UPDATES: &str = "crates/rc-macos/src/updates.rs";
const BINARY: &str = "rustchrome-macos";
const LOGO: &str = "assets/logo.svg";
/// Oldest supported macOS: used for both the build and LSMinimumSystemVersion.
const MINIMUM_MACOS: &str = "11.3";
/// Separate from target/release so that a binary linked earlier for another
/// deployment target is never packaged.
const TARGET_DIR: &str = "target/macos-package";

#[derive(Debug, PartialEq)]
struct Options {
    output: PathBuf,
    universal: bool,
    sign: Option<String>,
    notarize: Option<String>,
    update_key: Option<PathBuf>,
}

/// Returns `None` when help was requested.
fn parse_args(args: impl IntoIterator<Item = OsString>) -> Result<Option<Options>, String> {
    let mut output = None;
    let mut universal = false;
    let mut sign = None;
    let mut notarize = None;
    let mut update_key = None;
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--help" | "-h") => return Ok(None),
            Some("--universal") => universal = true,
            Some("--sign") => sign = Some(option_value("--sign", args.next())?),
            Some("--notarize") => notarize = Some(option_value("--notarize", args.next())?),
            Some("--update-key") => {
                update_key = Some(option_value("--update-key", args.next())?.into());
            }
            Some("") => return Err("the output directory is empty".into()),
            Some(option) if option.starts_with('-') => {
                return Err(format!("unknown option {option}"));
            }
            _ if output.is_some() => return Err(format!("unexpected argument {arg:?}")),
            _ => output = Some(PathBuf::from(arg)),
        }
    }
    if notarize.is_some() && sign.is_none() {
        return Err("--notarize requires --sign".into());
    }
    Ok(Some(Options {
        output: output.ok_or("missing output directory")?,
        universal,
        sign,
        notarize,
        update_key,
    }))
}

fn option_value(option: &str, value: Option<OsString>) -> Result<String, String> {
    value
        .and_then(|value| value.into_string().ok())
        .filter(|value| !value.is_empty() && !value.starts_with('-'))
        .ok_or_else(|| format!("{option} needs a value"))
}

/// Reads `version = "..."` from the `[package]` section of a Cargo manifest.
fn package_version(manifest: &str) -> Result<String, String> {
    let version = manifest
        .lines()
        .map(str::trim)
        .skip_while(|line| *line != "[package]")
        .skip(1)
        .take_while(|line| !line.starts_with('['))
        .filter_map(|line| line.split_once('='))
        .find(|(key, _)| key.trim() == "version")
        .and_then(|(_, value)| value.trim().strip_prefix('"')?.split('"').next())
        .ok_or("no [package] version found")?;
    if !is_dotted_number(version) {
        return Err(format!(
            "version {version:?} must contain only digits and dots"
        ));
    }
    Ok(version.into())
}

fn is_dotted_number(text: &str) -> bool {
    text.split('.')
        .all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()))
}

fn build_number() -> Result<String, String> {
    let Some(number) = env::var_os("RUSTCHROME_BUILD_NUMBER") else {
        return Ok("1".into());
    };
    number
        .into_string()
        .ok()
        .filter(|number| is_dotted_number(number))
        .ok_or_else(|| "RUSTCHROME_BUILD_NUMBER must contain only digits and dots".into())
}

fn run(command: &mut Command) -> Result<(), String> {
    let program = command.get_program().to_string_lossy().into_owned();
    let status = command
        .status()
        .map_err(|error| format!("{program}: {error}"))?;
    if !status.success() {
        return Err(format!("{program} failed: {status}"));
    }
    Ok(())
}

fn capture(command: &mut Command) -> Result<String, String> {
    let program = command.get_program().to_string_lossy().into_owned();
    let output = command
        .output()
        .map_err(|error| format!("{program}: {error}"))?;
    if !output.status.success() {
        let details = String::from_utf8_lossy(&output.stderr);
        return Err(format!(
            "{program} failed: {}: {}",
            output.status,
            details.trim()
        ));
    }
    String::from_utf8(output.stdout).map_err(|error| format!("{program}: {error}"))
}

/// Adds the path to an I/O error, which does not carry it.
fn at<T>(path: &Path, result: std::io::Result<T>) -> Result<T, String> {
    result.map_err(|error| format!("{}: {error}", path.display()))
}

fn rust_target(arch: &str) -> &'static str {
    match arch {
        "arm64" => "aarch64-apple-darwin",
        _ => "x86_64-apple-darwin",
    }
}

fn check_target_installed(target: &str) -> Result<(), String> {
    let libdir =
        capture(Command::new("rustc").args(["--print", "target-libdir", "--target", target]))?;
    if !Path::new(libdir.trim()).is_dir() {
        return Err(format!(
            "Rust target {target} is not installed (try: rustup target add {target})"
        ));
    }
    Ok(())
}

/// Panic messages hold the paths of source files. Keep the name of whoever built
/// the app out of them.
fn hide_home(target: &str, home: &str) -> String {
    format!(
        "target.{target}.rustflags=[{:?}]",
        format!("--remap-path-prefix={home}=~")
    )
}

/// Builds every architecture and joins them into one executable.
fn build_binary(archs: &[&str], destination: &Path) -> Result<(), String> {
    let mut binaries = Vec::new();
    for arch in archs {
        let target = rust_target(arch);
        let mut build = Command::new("cargo");
        build
            .env("MACOSX_DEPLOYMENT_TARGET", MINIMUM_MACOS)
            .args(["build", "--release", "-p", BINARY, "--bin", BINARY])
            .args(["--target", target, "--target-dir", TARGET_DIR]);
        if let Some(home) = env::var_os("HOME") {
            build.args(["--config", &hide_home(target, &home.to_string_lossy())]);
        }
        run(&mut build)?;
        binaries.push(
            Path::new(TARGET_DIR)
                .join(target)
                .join("release")
                .join(BINARY),
        );
    }
    run(Command::new("lipo")
        .arg("-create")
        .args(&binaries)
        .arg("-output")
        .arg(destination))
}

fn info_plist(version: &str, build: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
<key>CFBundleDevelopmentRegion</key><string>en</string>
<key>CFBundleLocalizations</key><array><string>en</string><string>es</string></array>
<key>CFBundleExecutable</key><string>{BINARY}</string>
<key>CFBundleIdentifier</key><string>org.rustchrome.browser</string>
<key>CFBundleName</key><string>RustChrome</string>
<key>CFBundleDisplayName</key><string>RustChrome</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>{version}</string>
<key>CFBundleVersion</key><string>{build}</string>
<key>CFBundleIconFile</key><string>RustChrome</string>
<key>CFBundleURLTypes</key><array><dict>
<key>CFBundleURLName</key><string>Web site URL</string>
<key>CFBundleTypeRole</key><string>Viewer</string>
<key>CFBundleURLSchemes</key><array><string>http</string><string>https</string></array>
</dict></array>
<key>LSApplicationCategoryType</key><string>public.app-category.productivity</string>
<key>LSMinimumSystemVersion</key><string>{MINIMUM_MACOS}</string>
<key>NSAppTransportSecurity</key><dict>
<key>NSAllowsArbitraryLoadsInWebContent</key><true/>
<key>NSAllowsLocalNetworking</key><true/>
</dict>
<key>NSHighResolutionCapable</key><true/>
<key>NSHumanReadableCopyright</key><string>Copyright (c) 2026 RustChrome contributors</string>
<key>NSPrincipalClass</key><string>NSApplication</string>
<key>NSRequiresAquaSystemAppearance</key><false/>
</dict></plist>
"#
    )
}

/// Only the size the logo is drawn at changes; its `viewBox` keeps the artwork.
fn enlarge(logo: &str) -> Result<String, String> {
    let small = r#"width="512" height="512">"#;
    if !logo.contains(small) {
        return Err(format!("{LOGO} is not the expected 512-pixel drawing"));
    }
    Ok(logo.replacen(small, r#"width="1024" height="1024">"#, 1))
}

fn create_icon(work: &Path, icon: &Path) -> Result<(), String> {
    let master = work.join("icon-master.png");
    let iconset = work.join("RustChrome.iconset");
    at(&iconset, fs::create_dir(&iconset))?;
    // The project's logo, drawn at the largest size an icon needs.
    let logo = at(Path::new(LOGO), fs::read_to_string(LOGO))?;
    let large = work.join("icon-master.svg");
    at(&large, fs::write(&large, enlarge(&logo)?))?;
    run(Command::new("sips")
        .args(["-s", "format", "png"])
        .arg(&large)
        .arg("--out")
        .arg(&master))?;
    for (name, size) in [
        ("icon_16x16.png", "16"),
        ("icon_16x16@2x.png", "32"),
        ("icon_32x32.png", "32"),
        ("icon_32x32@2x.png", "64"),
        ("icon_128x128.png", "128"),
        ("icon_128x128@2x.png", "256"),
        ("icon_256x256.png", "256"),
        ("icon_256x256@2x.png", "512"),
        ("icon_512x512.png", "512"),
        ("icon_512x512@2x.png", "1024"),
    ] {
        run(Command::new("sips")
            .args(["-z", size, size])
            .arg(&master)
            .arg("--out")
            .arg(iconset.join(name)))?;
    }
    run(Command::new("iconutil")
        .args(["-c", "icns"])
        .arg(&iconset)
        .arg("-o")
        .arg(icon))
}

fn sign_app(app: &Path, identity: Option<&str>) -> Result<(), String> {
    let mut codesign = Command::new("codesign");
    codesign.args(["--force", "--sign", identity.unwrap_or("-")]);
    // The hardened runtime keeps other programs from injecting code or attaching a
    // debugger, which matters for a browser that handles passwords.
    codesign.args(["--options", "runtime"]);
    if identity.is_some() {
        codesign.arg("--timestamp");
    }
    run(codesign.arg(app))?;
    verify_signature(app)
}

fn verify_signature(path: &Path) -> Result<(), String> {
    run(Command::new("codesign")
        .args(["--verify", "--strict", "--verbose=2"])
        .arg(path))
}

fn create_zip(app: &Path, zip: &Path) -> Result<(), String> {
    run(Command::new("ditto")
        .args(["-c", "-k", "--sequesterRsrc", "--keepParent"])
        .arg(app)
        .arg(zip))
}

/// Submits a ZIP or DMG to Apple, then attaches the ticket to `staple`.
/// Stapling fails when Apple rejected the submission.
fn notarize(submission: &Path, staple: &Path, profile: &str) -> Result<(), String> {
    run(Command::new("xcrun")
        .args(["notarytool", "submit"])
        .arg(submission)
        .args(["--keychain-profile", profile, "--wait"]))?;
    run(Command::new("xcrun")
        .args(["stapler", "staple"])
        .arg(staple))
}

fn create_dmg(app: &Path, work: &Path, dmg: &Path) -> Result<(), String> {
    let staging = work.join("dmg");
    at(&staging, fs::create_dir(&staging))?;
    run(Command::new("ditto")
        .arg(app)
        .arg(staging.join("RustChrome.app")))?;
    let link = staging.join("Applications");
    at(&link, symlink("/Applications", &link))?;
    run(Command::new("hdiutil")
        .args(["create", "-volname", "RustChrome", "-fs", "HFS+"])
        .args(["-format", "UDZO", "-srcfolder"])
        .arg(&staging)
        .arg(dmg))
}

fn verify_app(app: &Path, archs: &[&str]) -> Result<(), String> {
    run(Command::new("plutil")
        .arg("-lint")
        .arg(app.join("Contents/Info.plist")))?;
    let found = capture(
        Command::new("lipo")
            .arg("-archs")
            .arg(app.join("Contents/MacOS").join(BINARY)),
    )?;
    let mut found: Vec<_> = found.split_whitespace().collect();
    let mut expected = archs.to_vec();
    found.sort_unstable();
    expected.sort_unstable();
    if found != expected {
        return Err(format!(
            "executable contains {found:?}, expected {expected:?}"
        ));
    }
    verify_signature(app)
}

/// Writes `<name>.sha256` next to the file, in `sha256sum -c` format.
fn write_checksum(directory: &Path, name: &str) -> Result<(), String> {
    let line = capture(
        Command::new("shasum")
            .current_dir(directory)
            .args(["-a", "256", name]),
    )?;
    let checksum = directory.join(format!("{name}.sha256"));
    at(&checksum, fs::write(&checksum, line))
}

/// The public half of a P-256 key, as `updates.rs` holds it.
fn public_key(key: &Path) -> Result<String, String> {
    let output = Command::new("/usr/bin/openssl")
        .args(["ec", "-pubout", "-outform", "DER", "-in"])
        .arg(key)
        .output()
        .map_err(|error| format!("openssl: {error}"))?;
    // The point is the end of the file: 04, X and Y.
    let start = output.stdout.len().checked_sub(65);
    let point = start.map(|start| &output.stdout[start..]);
    match point {
        Some(point) if output.status.success() && point[0] == 4 => {
            Ok(point.iter().map(|byte| format!("{byte:02x}")).collect())
        }
        _ => Err(format!("{} is not a P-256 private key", key.display())),
    }
}

/// A signature with another key would only be noticed by users, as failed updates.
fn check_update_key(key: &Path) -> Result<(), String> {
    let source = at(Path::new(UPDATES), fs::read_to_string(UPDATES))?;
    if source.contains(&format!("\"{}\"", public_key(key)?)) {
        Ok(())
    } else {
        Err(format!(
            "{} does not belong to the PUBLIC_KEY in {UPDATES}",
            key.display()
        ))
    }
}

/// Writes `<zip>.sig`, which must be published next to the ZIP.
fn sign_update(zip: &Path, key: &Path) -> Result<PathBuf, String> {
    let mut signature = zip.as_os_str().to_owned();
    signature.push(".sig");
    let signature = PathBuf::from(signature);
    run(Command::new("/usr/bin/openssl")
        .args(["dgst", "-sha256", "-sign"])
        .arg(key)
        .arg("-out")
        .arg(&signature)
        .arg(zip))?;
    Ok(signature)
}

fn package(options: &Options) -> Result<(), String> {
    if !cfg!(target_os = "macos") {
        return Err("this packager must run on macOS".into());
    }
    let manifest = fs::read_to_string(MANIFEST)
        .map_err(|error| format!("{MANIFEST}: {error} (run from the repository root)"))?;
    let version = package_version(&manifest).map_err(|error| format!("{MANIFEST}: {error}"))?;
    let build = build_number()?;
    let host_arch = match env::consts::ARCH {
        "aarch64" => "arm64",
        other => other,
    };
    let (archs, arch_name) = if options.universal {
        (vec!["arm64", "x86_64"], "universal")
    } else {
        (vec![host_arch], host_arch)
    };
    if let Some(key) = &options.update_key {
        check_update_key(key)?;
    }
    for arch in &archs {
        check_target_installed(rust_target(arch))?;
    }

    fs::create_dir(&options.output).map_err(|error| {
        format!(
            "cannot create new output directory {}: {error}",
            options.output.display()
        )
    })?;
    let result = package_into(options, &version, &build, &archs, arch_name);
    // remove_dir only removes an empty directory, so a failed build can be
    // retried with the same path and partial output is never deleted.
    if result.is_err() && fs::remove_dir(&options.output).is_err() {
        eprintln!("Incomplete output left in {}", options.output.display());
    }
    result
}

fn package_into(
    options: &Options,
    version: &str,
    build: &str,
    archs: &[&str],
    arch_name: &str,
) -> Result<(), String> {
    let output = at(&options.output, options.output.canonicalize())?;
    let built = Path::new(TARGET_DIR).join(format!("{BINARY}-{arch_name}"));
    build_binary(archs, &built)?;

    let work = output.join("intermediate");
    let app = output.join("RustChrome.app");
    let contents = app.join("Contents");
    let macos = contents.join("MacOS");
    let resources = contents.join("Resources");
    for directory in [&work, &macos, &resources] {
        at(directory, fs::create_dir_all(directory))?;
    }
    at(&built, fs::copy(&built, macos.join(BINARY)))?;
    let plist = contents.join("Info.plist");
    at(&plist, fs::write(&plist, info_plist(version, build)))?;
    create_icon(&work, &resources.join("RustChrome.icns"))?;

    let identity = options.sign.as_deref();
    sign_app(&app, identity)?;
    if let Some(profile) = &options.notarize {
        let submission = work.join("notarize.zip");
        create_zip(&app, &submission)?;
        notarize(&submission, &app, profile)?;
    }
    verify_app(&app, archs)?;

    // The archives come last so that they contain the stapled app.
    let name = format!("RustChrome-{version}-macos-{arch_name}");
    let zip_name = format!("{name}.zip");
    let dmg_name = format!("{name}.dmg");
    let zip = output.join(&zip_name);
    let dmg = output.join(&dmg_name);
    create_zip(&app, &zip)?;
    create_dmg(&app, &work, &dmg)?;
    if let Some(identity) = identity {
        run(Command::new("codesign")
            .args(["--sign", identity, "--timestamp"])
            .arg(&dmg))?;
        verify_signature(&dmg)?;
    }
    if let Some(profile) = &options.notarize {
        notarize(&dmg, &dmg, profile)?;
    }
    write_checksum(&output, &zip_name)?;
    write_checksum(&output, &dmg_name)?;
    let update = match &options.update_key {
        Some(key) => Some(sign_update(&zip, key)?),
        None => None,
    };
    at(&work, fs::remove_dir_all(&work))?;

    println!("\nApp: {}", app.display());
    println!("ZIP: {}", zip.display());
    println!("DMG: {}", dmg.display());
    match update {
        Some(signature) => println!("Update signature: {}", signature.display()),
        None => {
            println!("No --update-key: installed copies will not accept this ZIP as an update.")
        }
    }
    if identity.is_none() {
        println!("Signature: ad hoc. This build is NOT notarized: Gatekeeper will block it on other Macs.");
    } else if options.notarize.is_none() {
        println!("Signature: Developer ID. This build is NOT notarized: Gatekeeper will block it on other Macs.");
    } else {
        println!("Signature: Developer ID, notarized and stapled.");
    }
    Ok(())
}

fn main() -> ExitCode {
    let options = match parse_args(env::args_os().skip(1)) {
        Ok(Some(options)) => options,
        Ok(None) => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        Err(error) => {
            eprintln!("package-macos: {error}\n\n{USAGE}");
            return ExitCode::FAILURE;
        }
    };
    match package(&options) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("Packaging failed: {error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<Option<Options>, String> {
        parse_args(args.iter().map(OsString::from))
    }

    #[test]
    fn the_builders_home_folder_is_hidden() {
        assert_eq!(
            hide_home("aarch64-apple-darwin", "/Users/someone"),
            r#"target.aarch64-apple-darwin.rustflags=["--remap-path-prefix=/Users/someone=~"]"#
        );
    }

    #[test]
    fn accepts_output_alone_and_every_option() {
        let options = parse(&["out"]).unwrap().unwrap();
        assert_eq!(options.output, PathBuf::from("out"));
        assert!(!options.universal && options.sign.is_none() && options.notarize.is_none());

        let options = parse(&["out", "--update-key", "k.pem"]).unwrap().unwrap();
        assert_eq!(options.update_key, Some(PathBuf::from("k.pem")));

        let args = ["--universal", "--notarize", "P", "out", "--sign", "ID (X)"];
        let options = parse(&args).unwrap().unwrap();
        assert!(options.universal);
        assert_eq!(options.sign.as_deref(), Some("ID (X)"));
        assert_eq!(options.notarize.as_deref(), Some("P"));
    }

    #[test]
    fn help_needs_no_output() {
        assert_eq!(parse(&["--help"]), Ok(None));
    }

    #[test]
    fn rejects_bad_arguments() {
        for args in [
            &[][..],
            &[""],
            &["--universal"],
            &["out", "extra"],
            &["out", "--unknown"],
            &["out", "--sign"],
            &["out", "--update-key"],
            &["out", "--sign", ""],
            &["out", "--sign", "--universal"],
            &["out", "--notarize", "P"],
        ] {
            assert!(parse(args).is_err(), "accepted {args:?}");
        }
    }

    #[test]
    fn reads_only_the_package_version() {
        let manifest = "[workspace]\nversion = \"9.9.9\"\n[package]\nname = \"x\"\n\
                        rust-version = \"1.80\"\nversion = \"1.2.3\" # note\n\
                        [dependencies]\nversion = \"8.8.8\"\n";
        assert_eq!(package_version(manifest).as_deref(), Ok("1.2.3"));
        assert!(package_version("[package]\nname = \"x\"\n[a]\nversion = \"1.0\"").is_err());
        assert!(package_version("[package]\nversion = \"1.0.0-beta\"").is_err());
    }

    #[test]
    fn enlarges_the_logo_without_touching_the_artwork() {
        let logo = include_str!("../assets/logo.svg");
        let large = enlarge(logo).unwrap();
        assert!(large.contains(r#"viewBox="0 0 512 512" width="1024" height="1024""#));
        assert_eq!(large.lines().skip(1).count(), logo.lines().skip(1).count());
        assert!(enlarge("<svg>").is_err());
    }

    #[test]
    fn dotted_numbers() {
        assert!(is_dotted_number("42") && is_dotted_number("1.2.3"));
        for text in ["", ".", "1.", "1a", "-1", "</string>"] {
            assert!(!is_dotted_number(text), "accepted {text:?}");
        }
    }
}
