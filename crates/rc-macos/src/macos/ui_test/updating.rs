//! Updating, against a local copy of what GitHub would answer and an "installed"
//! app made by `scripts/macos_ui_test.py`.

use super::*;
use crate::macos::updates::{self, State};

/// Look, install, and answer how it ended. `case` names what the server offers.
unsafe fn try_update(controller: id, case: &str) -> Result<State, String> {
    let this = &*controller;
    let start = std::env::var("RUSTCHROME_START_URL").map_err(|error| error.to_string())?;
    std::env::set_var("RUSTCHROME_TEST_UPDATES", format!("{start}updates/{case}/"));
    updates::check(this, true);
    wait_until("the list of versions", || {
        (*shell(this)).update != State::Checking
    })?;
    if let State::Available(_) = (*shell(this)).update {
        updates::install(this);
        wait_until("the installation", || {
            !matches!((*shell(this)).update, State::Installing(_))
        })?;
    }
    Ok((*shell(this)).update.clone())
}

/// The sheet that asks something, or nil.
unsafe fn sheet(window: id) -> id {
    msg_send![window, attachedSheet]
}

/// Press the button at `position`, counted from the default one.
unsafe fn answer(window: id, position: isize) {
    let _: () = msg_send![window, endSheet: sheet(window) returnCode: 1000 + position];
    spin(0.5);
}

pub unsafe fn run(controller: id, window: id) -> Result<(), String> {
    let this = &*controller;
    let app = std::env::var("RUSTCHROME_TEST_APP").map_err(|error| error.to_string())?;
    let app = std::path::Path::new(&app);
    let marker = || std::fs::read_to_string(app.join("Contents/Resources/marker")).ok();

    if try_update(controller, "none")? != State::Current {
        return Err("an old release was offered".into());
    }
    // A changed package, one signed by somebody else, and an old one of ours.
    for case in ["changed", "stranger", "replayed", "missing"] {
        let state = try_update(controller, case)?;
        if !matches!(state, State::Failed(_)) || marker().as_deref() != Some("old") {
            return Err(format!("{case}: ended as {state:?} with {:?}", marker()));
        }
        println!("Refused the {case} package: {state:?}");
    }

    // Nobody asked: the browser does, and forgets a version that is skipped.
    let start = std::env::var("RUSTCHROME_START_URL").map_err(|error| error.to_string())?;
    std::env::set_var("RUSTCHROME_TEST_UPDATES", format!("{start}updates/good/"));
    updates::check(this, false);
    wait_until("the question", || sheet(window) != nil)?;
    answer(window, 2);
    updates::check(this, false);
    spin(1.0);
    if sheet(window) != nil {
        return Err("a skipped version was offered again".into());
    }

    let state = try_update(controller, "good")?;
    if state != State::Installed("9.9.9".into()) || marker().as_deref() != Some("new") {
        return Err(format!("good: ended as {state:?} with {:?}", marker()));
    }
    wait_until("the offer to restart", || sheet(window) != nil)?;
    answer(window, 1);
    let left: Vec<_> = std::fs::read_dir(app.parent().ok_or("no folder")?)
        .map_err(|error| error.to_string())?
        .filter_map(Result::ok)
        .map(|entry| entry.file_name())
        .collect();
    if left.len() != 1 {
        return Err(format!("the update left files behind: {left:?}"));
    }
    settings::show(this, settings::Panel::Settings);
    spin(0.5);
    println!("Updates passed");
    Ok(())
}
