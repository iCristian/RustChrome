use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

fn run(program: &str, args: &[&str]) -> Result<(), String> {
    let status = Command::new(program)
        .args(args)
        .status()
        .map_err(|error| format!("{program}: {error}"))?;
    if !status.success() {
        return Err(format!("{program} failed: {status}"));
    }
    Ok(())
}

fn path(path: &Path) -> Result<&str, String> {
    path.to_str()
        .ok_or_else(|| format!("non-UTF-8 path: {path:?}"))
}

fn package(output: PathBuf) -> Result<(), String> {
    if !cfg!(target_os = "macos") {
        return Err("this packager must run on macOS".into());
    }
    fs::create_dir(&output).map_err(|error| {
        format!(
            "cannot create new output directory {}: {error}",
            output.display()
        )
    })?;
    let output = output.canonicalize().map_err(|error| error.to_string())?;
    run(
        "cargo",
        &[
            "build",
            "--release",
            "-p",
            "rustchrome-macos",
            "--bin",
            "rustchrome-macos",
        ],
    )?;
    let bundle = output.join("RustChrome.app/Contents");
    let macos = bundle.join("MacOS");
    let resources = bundle.join("Resources");
    let iconset = output.join("RustChrome.iconset");
    fs::create_dir_all(&macos).map_err(|error| error.to_string())?;
    fs::create_dir_all(&resources).map_err(|error| error.to_string())?;
    fs::create_dir(&iconset).map_err(|error| error.to_string())?;
    fs::copy(
        "target/release/rustchrome-macos",
        macos.join("rustchrome-macos"),
    )
    .map_err(|error| format!("copying binary: {error}"))?;
    fs::write(bundle.join("Info.plist"), r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleDevelopmentRegion</key><string>en</string>
<key>CFBundleExecutable</key><string>rustchrome-macos</string>
<key>CFBundleIdentifier</key><string>org.rustchrome.browser</string>
<key>CFBundleName</key><string>RustChrome</string>
<key>CFBundleDisplayName</key><string>RustChrome</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>0.3.0</string>
<key>CFBundleVersion</key><string>1</string>
<key>CFBundleIconFile</key><string>RustChrome</string>
<key>LSMinimumSystemVersion</key><string>11.3</string>
<key>NSHighResolutionCapable</key><true/>
<key>NSRequiresAquaSystemAppearance</key><false/>
</dict></plist>
"#).map_err(|error| format!("writing Info.plist: {error}"))?;
    let master = output.join("icon-master.png");
    run(
        "sips",
        &[
            "-s",
            "format",
            "png",
            "assets/macos-icon.svg",
            "--out",
            path(&master)?,
        ],
    )?;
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
        let destination = iconset.join(name);
        run(
            "sips",
            &[
                "-z",
                size,
                size,
                path(&master)?,
                "--out",
                path(&destination)?,
            ],
        )?;
    }
    run(
        "iconutil",
        &[
            "-c",
            "icns",
            path(&iconset)?,
            "-o",
            path(&resources.join("RustChrome.icns"))?,
        ],
    )?;
    let app = output.join("RustChrome.app");
    let archive = output.join("RustChrome-macOS.zip");
    run(
        "ditto",
        &[
            "-c",
            "-k",
            "--sequesterRsrc",
            "--keepParent",
            path(&app)?,
            path(&archive)?,
        ],
    )?;
    println!("App: {}\nArchive: {}", app.display(), archive.display());
    Ok(())
}

fn main() -> ExitCode {
    let Some(output) = env::args_os().nth(1) else {
        eprintln!("Usage: package-macos <new-output-directory>");
        return ExitCode::FAILURE;
    };
    match package(output.into()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("Packaging failed: {error}");
            ExitCode::FAILURE
        }
    }
}
