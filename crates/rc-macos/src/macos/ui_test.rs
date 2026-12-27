//! Opt-in native self-test, compiled only with the `ui-test` feature.
//! See docs/MACOS.md for how to run it.

use super::*;

mod profiles;
mod protection;
mod updating;

pub extern "C" fn run_ui_self_test(this: &Object, _: Sel, _: id) {
    unsafe {
        let app: id = msg_send![class!(NSApplication), sharedApplication];
        let window: id = *this.get_ivar("window");
        let result = ui_self_test(app, this as *const Object as id, window);
        match result {
            Ok(()) => std::process::exit(0),
            Err(error) => {
                eprintln!("RustChrome UI self-test: {error}");
                std::process::exit(1);
            }
        }
    }
}

unsafe fn ui_self_test(app: id, controller: id, window: id) -> Result<(), String> {
    let tabs: id = *(*controller).get_ivar("tabs");
    let first = active_view(&*controller);
    if first == nil || is_private(first) != super::profiles::is_guest() {
        return Err("initial tab must have persistent normal storage".into());
    }
    wait_until("the blocking rules", || (*shell(&*controller)).rules_ready)?;
    if let Some(error) = &(*shell(&*controller)).rules_error {
        return Err(format!("the blocking rules did not compile: {error}"));
    }
    if std::env::var_os("RUSTCHROME_PROTECTION_TEST").is_some() {
        return protection::run(controller);
    }
    if let Ok(step) = std::env::var("RUSTCHROME_PROFILE_TEST") {
        return profiles::run(controller, &step);
    }
    if std::env::var_os("RUSTCHROME_EXPECT_NO_COOKIE").is_some() {
        return check_cleared(first);
    }
    if std::env::var_os("RUSTCHROME_UPDATE_TEST").is_some() {
        return updating::run(controller, window);
    }
    if std::env::var_os("RUSTCHROME_BARS_TEST").is_some() {
        check_web_language(first)?;
        check_web_buttons(controller, first)?;
        return check_page_under_bars(controller, window, first);
    }
    if let Ok(path) = std::env::var("RUSTCHROME_UI_TEST_SNAPSHOT") {
        let page = std::env::var("RUSTCHROME_START_URL").map_err(|error| error.to_string())?;
        return snapshot(controller, window, &page, &path);
    }
    check_toolbar(controller, window)?;
    check_tabs(app, controller, window)?;
    check_settings(app, controller, window)?;
    check_language(app, controller, window)?;
    let first = active_view(&*controller);

    let start = std::env::var("RUSTCHROME_START_URL")
        .map_err(|_| "RUSTCHROME_START_URL must point to a local test server".to_string())?;
    let mut url = url::Url::parse(&start).map_err(|error| error.to_string())?;
    url.set_query(Some("tab=first"));
    let first_url = url.to_string();
    url.set_query(Some("tab=first-again"));
    let first_again = url.to_string();
    url.set_query(Some("tab=second"));
    let second_url = url.to_string();
    if std::env::var_os("RUSTCHROME_VERIFY_EXISTING").is_some() {
        let bookmarks = crate::bookmarks::load(&rc_core::store::bookmarks_path())
            .map_err(|error| error.to_string())?;
        let history =
            crate::history::load(&crate::history::path()).map_err(|error| error.to_string())?;
        if !bookmarks.iter().any(|entry| entry.url == first_again)
            || !history.iter().any(|entry| entry.url == first_url)
        {
            return Err("saved bookmarks or history did not survive restart".into());
        }
    }
    navigate(first, &first_url);
    wait_for_url(first, &first_url)?;
    navigate(first, &first_again);
    wait_for_url(first, &first_again)?;
    let bookmarks_path = rc_core::store::bookmarks_path();
    if crate::bookmarks::contains(&bookmarks_path, &first_again).map_err(|e| e.to_string())? {
        // Left by an earlier run with the same profile; the command is a toggle.
        press(app, window, "d", COMMAND)?;
    }
    press(app, window, "d", COMMAND)?;
    let bookmarks = crate::bookmarks::load(&rc_core::store::bookmarks_path())
        .map_err(|error| error.to_string())?;
    if !bookmarks.iter().any(|entry| entry.url == first_again) {
        return Err("bookmark shortcut did not save the current page".into());
    }
    let bookmarks_menu: id = *(*controller).get_ivar("bookmarksMenu");
    let bookmarks_delegate: id = msg_send![bookmarks_menu, delegate];
    let _: () = msg_send![bookmarks_delegate, menuNeedsUpdate: bookmarks_menu];
    let count: isize = msg_send![bookmarks_menu, numberOfItems];
    if count < 4 {
        return Err("bookmarks menu did not refresh its saved entries".into());
    }
    let bookmark_item: id = msg_send![bookmarks_menu, itemAtIndex: 3isize];
    let bookmark_url: id = msg_send![bookmark_item, representedObject];
    if text(bookmark_url).as_deref() != Some(first_again.as_str()) {
        return Err("saved bookmark is absent from the bookmarks menu".into());
    }
    navigate(first, &first_url);
    wait_for_url(first, &first_url)?;
    let _: () = msg_send![bookmarks_menu, performActionForItemAtIndex: 3isize];
    wait_for_url(first, &first_again)?;
    press(app, window, "t", COMMAND)?;
    let count: isize = msg_send![tabs, numberOfTabViewItems];
    let second = active_view(&*controller);
    if count != 2 || second == nil || first == second {
        return Err("new tab did not create an independent WKWebView".into());
    }
    navigate(second, &second_url);
    wait_for_url(second, &second_url)?;
    press(app, window, "{", COMMAND | SHIFT)?;
    if active_view(&*controller) != first {
        return Err("previous-tab shortcut selected the wrong tab".into());
    }
    let address: id = *(*controller).get_ivar("address");
    let value: id = msg_send![address, stringValue];
    if text(value) != Some(crate::navigation::omnibox(&first_again)) {
        return Err("switching tabs did not restore its address".into());
    }
    press(app, window, "[", COMMAND)?;
    wait_for_url(first, &first_url)?;
    press(app, window, "]", COMMAND)?;
    wait_for_url(first, &first_again)?;
    press(app, window, "r", COMMAND)?;
    wait_for_url(first, &first_again)?;
    press(app, window, "}", COMMAND | SHIFT)?;
    if active_view(&*controller) != second {
        return Err("next-tab shortcut selected the wrong tab".into());
    }
    let history =
        crate::history::load(&crate::history::path()).map_err(|error| error.to_string())?;
    if !history.iter().any(|entry| entry.url == first_url) {
        return Err("completed navigation was not recorded in history".into());
    }
    let history_menu: id = *(*controller).get_ivar("historyMenu");
    let history_delegate: id = msg_send![history_menu, delegate];
    let _: () = msg_send![history_delegate, menuNeedsUpdate: history_menu];
    let count: isize = msg_send![history_menu, numberOfItems];
    let clear_item: id = msg_send![history_menu, itemAtIndex: 3isize];
    let clear_action: Sel = msg_send![clear_item, action];
    if clear_action != sel!(clearHistory:) {
        return Err("history menu does not offer the clear action".into());
    }
    let mut history_index = None;
    for index in 0..count {
        let item: id = msg_send![history_menu, itemAtIndex: index];
        let value: id = msg_send![item, representedObject];
        if text(value).as_deref() == Some(first_url.as_str()) {
            history_index = Some(index);
            break;
        }
    }
    let history_index = history_index.ok_or("visited page is absent from history menu")?;
    let _: () = msg_send![history_menu, performActionForItemAtIndex: history_index];
    wait_for_url(second, &first_url)?;
    press(app, window, "l", COMMAND)?;
    let editor: id = msg_send![address, currentEditor];
    if editor == nil {
        return Err("address shortcut did not focus the address field".into());
    }
    let value: id = msg_send![address, stringValue];
    if text(value).as_deref() != Some(first_url.as_str()) {
        return Err("focusing the address did not show the full URL".into());
    }
    press(app, window, "w", COMMAND)?;
    let count: isize = msg_send![tabs, numberOfTabViewItems];
    if count != 1 || active_view(&*controller) != first {
        return Err("close-tab shortcut did not restore the remaining tab".into());
    }
    check_browsing(app, controller, window, first, &url)?;
    if std::env::var_os("RUSTCHROME_COOKIE_TEST").is_some() {
        let endpoint = |path: &str| {
            url.join(path)
                .map(|url| url.to_string())
                .map_err(|error| error.to_string())
        };
        let check = endpoint("/rc-check-cookie")?;
        if std::env::var_os("RUSTCHROME_VERIFY_EXISTING").is_some() {
            navigate(first, &check);
            wait_for_url(first, &check)?;
            wait_for_title(first, "COOKIE_NORMAL")?;
        }
        let set_normal = endpoint("/rc-set-normal")?;
        navigate(first, &set_normal);
        wait_for_url(first, &set_normal)?;
        navigate(first, &check);
        wait_for_url(first, &check)?;
        wait_for_title(first, "COOKIE_NORMAL")?;

        let before =
            crate::history::load(&crate::history::path()).map_err(|error| error.to_string())?;
        press(app, window, "N", COMMAND | SHIFT)?;
        let private = active_view(&*controller);
        if private == nil || !is_private(private) {
            return Err("private shortcut did not create an ephemeral tab".into());
        }
        if !shown(controller, "privateBadge") {
            return Err("private browsing mode is not visible in the toolbar".into());
        }
        let _: () = msg_send![bookmarks_delegate, menuNeedsUpdate: bookmarks_menu];
        let _: () = msg_send![history_delegate, menuNeedsUpdate: history_menu];
        let bookmark_count: isize = msg_send![bookmarks_menu, numberOfItems];
        let history_count: isize = msg_send![history_menu, numberOfItems];
        if bookmark_count != 4 || history_count != 7 {
            return Err("saved data is visible in private mode".into());
        }
        navigate(private, &check);
        wait_for_url(private, &check)?;
        wait_for_title(private, "COOKIE_NONE")?;
        let set_private = endpoint("/rc-set-private")?;
        navigate(private, &set_private);
        wait_for_url(private, &set_private)?;
        navigate(private, &check);
        wait_for_url(private, &check)?;
        wait_for_title(private, "COOKIE_PRIVATE")?;

        press(app, window, "t", COMMAND)?;
        let another_private = active_view(&*controller);
        if another_private == nil || another_private == private || !is_private(another_private) {
            return Err("new tab did not inherit private mode".into());
        }
        navigate(another_private, &check);
        wait_for_url(another_private, &check)?;
        wait_for_title(another_private, "COOKIE_NONE")?;
        let after =
            crate::history::load(&crate::history::path()).map_err(|error| error.to_string())?;
        if before != after {
            return Err("private browsing changed saved history".into());
        }

        press(app, window, "{", COMMAND | SHIFT)?;
        if active_view(&*controller) != private {
            return Err("could not select the original private tab".into());
        }
        press(app, window, "{", COMMAND | SHIFT)?;
        if active_view(&*controller) != first {
            return Err("could not return to the normal tab".into());
        }
        if shown(controller, "privateBadge") {
            return Err("the private badge is still shown in a normal tab".into());
        }
        navigate(first, &check);
        wait_for_url(first, &check)?;
        wait_for_title(first, "COOKIE_NORMAL")?;
    }
    if std::env::var_os("RUSTCHROME_APPEARANCE_TEST").is_some() {
        let appearance = |name: &str| {
            let name = string(name);
            let appearance: id = msg_send![class!(NSAppearance), appearanceNamed: name];
            let _: () = msg_send![name, release];
            appearance
        };
        let light = appearance("NSAppearanceNameAqua");
        let dark = appearance("NSAppearanceNameDarkAqua");
        let target = url
            .join("/appearance")
            .map_err(|error| error.to_string())?
            .to_string();
        let appearance_names = [
            string("NSAppearanceNameAqua"),
            string("NSAppearanceNameDarkAqua"),
        ];
        let names: id = msg_send![class!(NSArray), arrayWithObjects: appearance_names.as_ptr()
            count: appearance_names.len()];
        for name in appearance_names {
            let _: () = msg_send![name, release];
        }
        let effective: id = msg_send![app, effectiveAppearance];
        let matched: id = msg_send![effective, bestMatchFromAppearancesWithNames: names];
        let expected = if text(matched).as_deref() == Some("NSAppearanceNameDarkAqua") {
            "DARK"
        } else {
            "LIGHT"
        };
        println!("Application inherited appearance: {expected}");
        let _: () = msg_send![app, setAppearance: nil];
        navigate(first, &target);
        wait_for_url(first, &target)?;
        wait_for_title(first, expected)?;
        let _: () = msg_send![app, setAppearance: light];
        wait_for_title(first, "LIGHT")?;
        let _: () = msg_send![app, setAppearance: dark];
        wait_for_title(first, "DARK")?;
        let _: () = msg_send![app, setAppearance: light];
        wait_for_title(first, "LIGHT")?;
        let _: () = msg_send![app, setAppearance: nil];
        println!("WebKit light and dark appearance changes passed");
    }
    if let Some(directory) = std::env::var_os("RUSTCHROME_DOWNLOAD_TEST_DIR") {
        let directory = std::path::PathBuf::from(directory);
        let downloads: id = *(*controller).get_ivar("downloads");
        let endpoint = |path: &str| {
            url.join(path)
                .map(|url| url.to_string())
                .map_err(|error| error.to_string())
        };
        let wait_for_download = |responses: usize, failures: usize| -> Result<(), String> {
            let run_loop: id = msg_send![class!(NSRunLoop), currentRunLoop];
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
            while std::time::Instant::now() < deadline {
                let until: id = msg_send![class!(NSDate), dateWithTimeIntervalSinceNow: 0.05f64];
                let _: () = msg_send![run_loop, runUntilDate: until];
                let pending: usize = msg_send![downloads, count];
                let actual_responses: usize = *(*controller).get_ivar("testSaveResponses");
                let actual_failures: usize = *(*controller).get_ivar("testDownloadFailures");
                if pending == 0 && actual_responses >= responses && actual_failures >= failures {
                    return Ok(());
                }
            }
            Err(format!(
                "download did not finish: responses={responses}, failures={failures}"
            ))
        };

        navigate(first, &endpoint("/download-normal")?);
        wait_for_download(1, 0)?;
        if std::fs::read(directory.join("normal.txt")).map_err(|e| e.to_string())?
            != b"download test data\n"
        {
            return Err("downloaded file contents differ".into());
        }

        std::env::set_var("RUSTCHROME_TEST_REAL_PANEL_CANCEL", "1");
        navigate(first, &endpoint("/download-cancel")?);
        wait_for_download(2, 0)?;
        std::env::remove_var("RUSTCHROME_TEST_REAL_PANEL_CANCEL");
        if directory.join("cancel.txt").exists() {
            return Err("cancelled download created a file".into());
        }

        add_tab(&*controller, &first_url, true).map_err(str::to_string)?;
        let private = active_view(&*controller);
        if !shown(controller, "privateBadge") {
            return Err("private browsing mode is not visible in the toolbar".into());
        }
        navigate(private, &endpoint("/download-private")?);
        wait_for_download(3, 0)?;
        if std::fs::read(directory.join("private.txt")).map_err(|e| e.to_string())?
            != b"download test data\n"
        {
            return Err("private download contents differ".into());
        }

        navigate(first, &endpoint("/download-error")?);
        wait_for_download(4, 1)?;

        // Cmd+click on a download must not leave an empty tab behind.
        let before = tab_count(controller);
        let address = string(&endpoint("/download-background")?);
        let target: id = msg_send![class!(NSURL), URLWithString: address];
        let _: () = msg_send![address, release];
        let request: id = msg_send![class!(NSURLRequest), requestWithURL: target];
        open_in_background(&*controller, first, request);
        wait_for_download(5, 1)?;
        spin(0.2);
        if tab_count(controller) != before || !directory.join("background.txt").exists() {
            return Err("a background download left a tab or no file".into());
        }
        let tracker = download_tracker(&*controller);
        if !(*tracker).entries().iter().any(|entry| {
            entry.name == "normal.txt" && entry.status == crate::downloads::Status::Completed
        }) || !(*tracker)
            .entries()
            .iter()
            .any(|entry| entry.private && entry.status == crate::downloads::Status::Completed)
            || !(*tracker).entries().iter().any(|entry| {
                entry.name == "cancel.txt" && entry.status == crate::downloads::Status::Cancelled
            })
            || !(*tracker).entries().iter().any(|entry| {
                entry.name == "error.txt" && entry.status == crate::downloads::Status::Failed
            })
        {
            return Err("download tracker did not preserve terminal states".into());
        }
        if std::env::var_os("RUSTCHROME_PROGRESS_TEST").is_some() {
            navigate(first, &endpoint("/download-slow")?);
            let run_loop: id = msg_send![class!(NSRunLoop), currentRunLoop];
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
            let (token, initial) = loop {
                let until: id = msg_send![class!(NSDate), dateWithTimeIntervalSinceNow: 0.05f64];
                let _: () = msg_send![run_loop, runUntilDate: until];
                let entry = (*tracker)
                    .entries()
                    .iter()
                    .find(|entry| {
                        entry.name == "slow.bin" && entry.status == crate::downloads::Status::Active
                    })
                    .cloned();
                if let Some(entry) = entry {
                    let progress: id = msg_send![entry.handle.unwrap() as id, progress];
                    let completed: i64 = msg_send![progress, completedUnitCount];
                    let total: i64 = msg_send![progress, totalUnitCount];
                    if completed > 0 && total > completed {
                        break (entry.token, completed);
                    }
                }
                if std::time::Instant::now() >= deadline {
                    return Err("active download did not report intermediate progress".into());
                }
            };
            let menu: id = *(*controller).get_ivar("downloadsMenu");
            let _: () = msg_send![controller, menuNeedsUpdate: menu];
            let count: isize = msg_send![menu, numberOfItems];
            let mut selected = None;
            for index in 0..count {
                let item: id = msg_send![menu, itemAtIndex: index];
                let value: id = msg_send![item, representedObject];
                if value != nil {
                    let item_token: u64 = msg_send![value, unsignedLongLongValue];
                    if item_token == token {
                        selected = Some((index, item));
                        break;
                    }
                }
            }
            let (index, item) = selected.ok_or("active download missing from menu")?;
            let title: id = msg_send![item, title];
            let original = text(title).ok_or("download menu has no title")?;
            loop {
                let until: id = msg_send![class!(NSDate), dateWithTimeIntervalSinceNow: 0.1f64];
                let _: () = msg_send![run_loop, runUntilDate: until];
                let entry = (*tracker)
                    .entries()
                    .iter()
                    .find(|e| e.token == token)
                    .ok_or("download disappeared")?;
                let progress: id = msg_send![
                    entry.handle.ok_or("download finished too early")? as id,
                    progress
                ];
                let completed: i64 = msg_send![progress, completedUnitCount];
                let title: id = msg_send![item, title];
                if completed > initial && text(title).as_deref() != Some(original.as_str()) {
                    break;
                }
                if std::time::Instant::now() >= deadline {
                    return Err("visible download progress did not update".into());
                }
            }
            let _: () = msg_send![menu, performActionForItemAtIndex: index];
            loop {
                let until: id = msg_send![class!(NSDate), dateWithTimeIntervalSinceNow: 0.05f64];
                let _: () = msg_send![run_loop, runUntilDate: until];
                let entry = (*tracker)
                    .entries()
                    .iter()
                    .find(|e| e.token == token)
                    .ok_or("cancelled download disappeared")?;
                if entry.status == crate::downloads::Status::Cancelled {
                    break;
                }
                let title: id = msg_send![item, title];
                let enabled: BOOL = msg_send![item, isEnabled];
                if !text(title).is_some_and(|title| title.contains("Cancelled")) || enabled != NO {
                    return Err("download menu did not reflect cancellation".into());
                }
                if std::time::Instant::now() >= deadline {
                    return Err("download cancellation did not complete".into());
                }
            }
            println!("Native download progress updates and cancellation passed");
        }
        println!("Native download success, cancellation, private mode and failure tests passed");
    }
    println!("Native tabs, persistence and isolation smoke test passed");
    if std::env::var_os("RUSTCHROME_TEST_CLOSE_LAST").is_some() {
        while tab_count(controller) > 1 {
            close_tab(&*controller, sel!(closeTab:), nil);
        }
        if std::env::var_os("RUSTCHROME_TEST_CLEAR_ON_QUIT").is_some() {
            settings::set(&*controller, "clear_on_quit", "true");
        }
        println!("Closing last tab should terminate the application");
        close_tab(&*controller, sel!(closeTab:), nil);
        spin(8.0); // clearing data on quit takes a moment
        return Err("closing the final tab did not terminate the application".into());
    }
    Ok(())
}
/// Run a menu command that has a shortcut.
unsafe fn perform_command(menu: id, wanted: Sel) -> bool {
    let count: isize = msg_send![menu, numberOfItems];
    for index in 0..count {
        let item: id = msg_send![menu, itemAtIndex: index];
        let submenu: id = msg_send![item, submenu];
        if submenu != nil && perform_command(submenu, wanted) {
            return true;
        }
        let action: Sel = msg_send![item, action];
        let key: id = msg_send![item, keyEquivalent];
        if action == wanted && text(key).is_some_and(|key| !key.is_empty()) {
            let _: () = msg_send![menu, performActionForItemAtIndex: index];
            return true;
        }
    }
    false
}

unsafe fn press(app: id, window: id, key: &str, modifiers: usize) -> Result<(), String> {
    // macOS moves punctuation shortcuts to suit the keyboard layout, so a made-up
    // key press for them would only work on some keyboards.
    let command = match key {
        "[" => Some(sel!(back:)),
        "]" => Some(sel!(forward:)),
        "{" => Some(sel!(previousTab:)),
        "}" => Some(sel!(nextTab:)),
        "=" => Some(sel!(zoomIn:)),
        "-" => Some(sel!(zoomOut:)),
        _ => None,
    };
    if let Some(command) = command {
        let menu: id = msg_send![app, mainMenu];
        return if perform_command(menu, command) {
            Ok(())
        } else {
            Err(format!("no menu command with a shortcut for {key}"))
        };
    }
    let value = string(key);
    let window_number: isize = msg_send![window, windowNumber];
    let event: id = msg_send![class!(NSEvent), keyEventWithType: 10usize
            location: NSPoint::new(0.0, 0.0) modifierFlags: modifiers timestamp: 0.0f64
            windowNumber: window_number context: nil characters: value
            charactersIgnoringModifiers: value isARepeat: NO keyCode: 0u16];
    let menu: id = msg_send![app, mainMenu];
    let handled: BOOL = msg_send![menu, performKeyEquivalent: event];
    let _: () = msg_send![value, release];
    if handled == NO {
        return Err(format!("keyboard shortcut was not handled: {key}"));
    }
    Ok(())
}

unsafe fn wait_for_url(view: id, expected: &str) -> Result<(), String> {
    let run_loop: id = msg_send![class!(NSRunLoop), currentRunLoop];
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while std::time::Instant::now() < deadline {
        let until: id = msg_send![class!(NSDate), dateWithTimeIntervalSinceNow: 0.05f64];
        let _: () = msg_send![run_loop, runUntilDate: until];
        let url: id = msg_send![view, URL];
        if url != nil {
            let absolute: id = msg_send![url, absoluteString];
            let loading: BOOL = msg_send![view, isLoading];
            if loading == NO && text(absolute).as_deref() == Some(expected) {
                return Ok(());
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let url: id = msg_send![view, URL];
    let actual = if url == nil {
        None
    } else {
        let absolute: id = msg_send![url, absoluteString];
        text(absolute)
    };
    let loading: BOOL = msg_send![view, isLoading];
    Err(format!(
        "navigation did not finish: {expected}; URL={actual:?}, loading={loading}"
    ))
}

unsafe fn wait_for_title(view: id, expected: &str) -> Result<(), String> {
    let run_loop: id = msg_send![class!(NSRunLoop), currentRunLoop];
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while std::time::Instant::now() < deadline {
        let title: id = msg_send![view, title];
        if text(title).as_deref() == Some(expected) {
            return Ok(());
        }
        let until: id = msg_send![class!(NSDate), dateWithTimeIntervalSinceNow: 0.05f64];
        let _: () = msg_send![run_loop, runUntilDate: until];
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let title: id = msg_send![view, title];
    let title = text(title).unwrap_or_default();
    Err(format!("page title is {title:?}, not {expected:?}"))
}

/// Let WebKit and delayed selectors run.
unsafe fn spin(seconds: f64) {
    let run_loop: id = msg_send![class!(NSRunLoop), currentRunLoop];
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs_f64(seconds);
    while std::time::Instant::now() < deadline {
        let until: id = msg_send![class!(NSDate), dateWithTimeIntervalSinceNow: 0.02f64];
        let _: () = msg_send![run_loop, runUntilDate: until];
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

unsafe fn wait_until(what: &str, mut done: impl FnMut() -> bool) -> Result<(), String> {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(8);
    while !done() {
        if std::time::Instant::now() >= deadline {
            return Err(format!("timed out waiting for {what}"));
        }
        spin(0.05);
    }
    Ok(())
}

unsafe fn script(view: id, source: &str) {
    let source = string(source);
    let _: () = msg_send![view, evaluateJavaScript: source completionHandler: nil];
    let _: () = msg_send![source, release];
}

unsafe fn tab_count(controller: id) -> isize {
    let tabs: id = *(*controller).get_ivar("tabs");
    msg_send![tabs, numberOfTabViewItems]
}

unsafe fn shown(controller: id, ivar: &str) -> bool {
    let view: id = *(*controller).get_ivar(ivar);
    let hidden: BOOL = msg_send![view, isHiddenOrHasHiddenAncestor];
    hidden == NO
}

/// The views of the open tabs, left to right.
unsafe fn tab_views(controller: id) -> Vec<id> {
    let tabs: id = *(*controller).get_ivar("tabs");
    (0..tab_count(controller))
        .map(|index| {
            let item: id = msg_send![tabs, tabViewItemAtIndex: index];
            let page: id = msg_send![item, view];
            (*tab_state(&*controller, page)).tab
        })
        .collect()
}

unsafe fn frame_in_window(view: id) -> NSRect {
    let bounds: NSRect = msg_send![view, bounds];
    msg_send![view, convertRect: bounds toView: nil]
}

unsafe fn centre(view: id) -> NSPoint {
    let frame = frame_in_window(view);
    NSPoint::new(
        frame.origin.x + frame.size.width / 2.0,
        frame.origin.y + frame.size.height / 2.0,
    )
}

/// `kind` is an `NSEventType`: 1 down, 2 up, 6 dragged, 26 middle button up.
unsafe fn mouse(window: id, kind: usize, at: NSPoint) -> id {
    let number: isize = msg_send![window, windowNumber];
    msg_send![class!(NSEvent), mouseEventWithType: kind location: at modifierFlags: 0usize
        timestamp: 0.0f64 windowNumber: number context: nil eventNumber: 0isize
        clickCount: 1isize pressure: 1.0f32]
}

/// Click through the application's event queue, as a real mouse does, so that
/// anything lying on top gets the click.
unsafe fn click(app: id, window: id, at: NSPoint) {
    for kind in [1, 2] {
        let _: () = msg_send![app, postEvent: mouse(window, kind, at) atStart: NO];
    }
    let mode = string("kCFRunLoopDefaultMode");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    let mut released = false;
    loop {
        let until: id = msg_send![class!(NSDate), dateWithTimeIntervalSinceNow: 0.1f64];
        let event: id = msg_send![app, nextEventMatchingMask: usize::MAX untilDate: until
            inMode: mode dequeue: YES];
        if event != nil {
            let kind: usize = msg_send![event, type];
            released |= kind == 2;
            let _: () = msg_send![app, sendEvent: event];
        } else if released || std::time::Instant::now() > deadline {
            break; // a busy Mac can deliver the click late
        }
    }
    let _: () = msg_send![mode, release];
}

const BUTTONS: [&str; 10] = [
    "backButton",
    "forwardButton",
    "reloadButton",
    "homeButton",
    "siteButton",
    "address",
    "bookmarkButton",
    "downloadsButton",
    "profileButton",
    "menuButton",
];

unsafe fn check_toolbar(controller: id, window: id) -> Result<(), String> {
    for width in [1100.0, 640.0] {
        let _: () = msg_send![window, setContentSize: NSSize::new(width, 500.0)];
        let mut end = 0.0;
        for name in BUTTONS {
            let view: id = *(*controller).get_ivar(name);
            let frame = frame_in_window(view);
            if !shown(controller, name)
                || frame.origin.x < end
                || frame.origin.x + frame.size.width > width
                || frame.size.width < 20.0
            {
                return Err(format!(
                    "{name} is hidden, overlapped or cut off at {width} points"
                ));
            }
            end = frame.origin.x + frame.size.width;
            let label: id = msg_send![view, accessibilityLabel];
            if text(label).is_none_or(|label| label.is_empty()) {
                return Err(format!("{name} has no accessibility label"));
            }
        }
        let address: id = *(*controller).get_ivar("address");
        let frame: NSRect = msg_send![address, frame];
        if frame.size.width < 180.0 {
            return Err("the address field is too narrow".into());
        }
    }
    Ok(())
}

/// `extra` is the height of the optional rows.
unsafe fn check_layout(controller: id, window: id, extra: f64) -> Result<(), String> {
    let content: id = msg_send![window, contentView];
    let bounds: NSRect = msg_send![content, bounds];
    let page = (*shell(&*controller)).page_area;
    let fixed = crate::layout::TABS_HEIGHT + crate::layout::TOOLBAR_HEIGHT;
    if (page.size.width - bounds.size.width).abs() > 1.0
        || (page.size.height - (bounds.size.height - fixed - extra)).abs() > 1.0
    {
        return Err(format!(
            "page is {}x{} in a {}x{} window with {extra} points of optional rows",
            page.size.width, page.size.height, bounds.size.width, bounds.size.height
        ));
    }
    Ok(())
}

unsafe fn check_tabs(app: id, controller: id, window: id) -> Result<(), String> {
    let this = &*controller;
    let _: () = msg_send![window, setContentSize: NSSize::new(1100.0, 690.0)];
    // Bookmarks from an earlier run would add a row.
    (*shell(this)).show_favourites = false;
    chrome::layout(this);
    check_layout(controller, window, 0.0)?;
    toggle_status_check(controller, window)?;
    let first = active_view(this);

    // The tabs share the window's top row with its buttons.
    let zoom_button: id = msg_send![window, standardWindowButton: 2usize];
    let button = frame_in_window(zoom_button);
    let tab = frame_in_window(tab_views(controller)[0]);
    let difference = centre(zoom_button).y - (tab.origin.y + tab.size.height / 2.0);
    if tab.origin.x <= button.origin.x + button.size.width || difference.abs() > 6.0 {
        return Err(format!(
            "the tabs do not line up with the window's buttons ({difference})"
        ));
    }

    let plus: id = *this.get_ivar("newTabButton");
    click(app, window, centre(plus));
    let second = active_view(this);
    if tab_count(controller) != 2 || second == first {
        let content: id = msg_send![window, contentView];
        let root: id = msg_send![content, superview];
        let hit: id = msg_send![root, hitTest: centre(plus)];
        let class: id = msg_send![hit, className];
        let key: BOOL = msg_send![window, isKeyWindow];
        return Err(format!(
            "clicking + did not open a tab: {:?} got the click, key window: {}",
            text(class),
            key == YES
        ));
    }
    add_tab(this, "about:blank", false).map_err(str::to_string)?;
    let third = active_view(this);
    check_layout(controller, window, 0.0)?;

    let views = tab_views(controller);
    let selected: Vec<bool> = views
        .iter()
        .map(|view| *(**view).get_ivar::<BOOL>("selected") == YES)
        .collect();
    let close: id = *(*views[0]).get_ivar("close");
    let label: id = msg_send![close, accessibilityLabel];
    let role: id = msg_send![views[2], accessibilityRole];
    let value: id = msg_send![views[2], accessibilityValue];
    let value: BOOL = msg_send![value, boolValue];
    if selected != [false, false, true]
        || !text(label).is_some_and(|label| label.starts_with("Close tab:"))
        || text(role).as_deref() != Some("AXRadioButton")
        || value != YES
    {
        return Err(format!("the tabs report the wrong state: {selected:?}"));
    }

    click(app, window, centre(views[0]));
    if active_view(this) != first {
        return Err("clicking a tab did not select it".into());
    }

    // Drag the first tab past the second. Its page must stay where it is.
    let start = centre(views[0]);
    let width = centre(views[1]).x - start.x;
    let to = |x: f64| NSPoint::new(start.x + x, start.y);
    let _: () = msg_send![window, sendEvent: mouse(window, 1, start)];
    for step in 1..=6 {
        let _: () = msg_send![window, sendEvent: mouse(window, 6, to(width * 0.2 * step as f64))];
    }
    let _: () = msg_send![window, sendEvent: mouse(window, 2, to(width * 1.2))];
    let moved = tab_views(controller);
    let expected = [views[1], views[0], views[2]];
    let page_window: id = msg_send![first, window];
    if moved != expected || active_view(this) != first || page_window != window {
        return Err("dragging a tab did not reorder it in place".into());
    }
    if (centre(moved[1]).x - (start.x + width)).abs() > 1.0 {
        return Err("a dropped tab did not settle into its place".into());
    }

    // Closing an inactive tab keeps the selection, whichever way it is closed.
    let _: () = msg_send![moved[2], otherMouseUp: mouse(window, 26, centre(moved[2]))];
    spin(0.05);
    if tab_count(controller) != 3 {
        return Err("a click that is not the middle button closed a tab".into());
    }
    let close: id = *(*moved[0]).get_ivar("close");
    let _: id = msg_send![moved[0], retain];
    click(app, window, centre(close));
    if tab_count(controller) != 2 || active_view(this) != first {
        return Err("closing an inactive tab failed or changed the selection".into());
    }
    let _: () = msg_send![moved[0], closeClicked: nil];
    let _: BOOL = msg_send![moved[0], accessibilityPerformPress];
    let _: () = msg_send![moved[0], release];
    if tab_count(controller) != 2 || active_view(this) != first {
        return Err("a closed tab's view still acts on other tabs".into());
    }
    let close: id = *(*moved[1]).get_ivar("close");
    click(app, window, centre(close));
    if tab_count(controller) != 1 || active_view(this) != third {
        return Err("closing the active tab did not select its neighbour".into());
    }

    // Crowded: tabs shrink, then the bar scrolls to the selected one.
    for _ in 0..19 {
        add_tab(this, "about:blank", false).map_err(str::to_string)?;
    }
    let _: () = msg_send![window, setContentSize: NSSize::new(700.0, 400.0)];
    let _: () = msg_send![window, displayIfNeeded];
    let scroll: id = *this.get_ivar("tabScroll");
    let bar = frame_in_window(scroll);
    let views = tab_views(controller);
    let last = frame_in_window(*views.last().ok_or("no tabs")?);
    if last.origin.x + last.size.width > bar.origin.x + bar.size.width + 1.0
        || last.origin.x < bar.origin.x
        || frame_in_window(plus).origin.x + 26.0 > 700.0
    {
        return Err("the selected tab or the + button is out of view".into());
    }
    while tab_count(controller) > 1 {
        close_tab(this, sel!(closeTab:), nil);
    }
    if active_view(this) != third {
        return Err("closing extra tabs lost the original tab".into());
    }
    let _: () = msg_send![window, setContentSize: NSSize::new(1100.0, 690.0)];
    println!("Tab clicks, dragging, closing and crowding passed");
    Ok(())
}

/// Find a control in the settings panel by the setting it changes.
unsafe fn setting_control(parent: id, key: &str) -> id {
    let children: id = msg_send![parent, subviews];
    let count: usize = msg_send![children, count];
    for index in 0..count {
        let child: id = msg_send![children, objectAtIndex: index];
        let identifier: id = msg_send![child, identifier];
        if text(identifier).as_deref() == Some(key) {
            return child;
        }
    }
    nil
}

unsafe fn settings_page(controller: id) -> id {
    let scroll: id = *(*controller).get_ivar("settingsScroll");
    msg_send![scroll, documentView]
}

unsafe fn check_settings(app: id, controller: id, window: id) -> Result<(), String> {
    let this = &*controller;
    press(app, window, ",", COMMAND)?;
    spin(0.1);
    let page = (*shell(this)).page_area;
    if !shown(controller, "settingsPanel")
        || page.size.width != 1100.0 - crate::layout::SETTINGS_WIDTH
    {
        return Err("the settings panel did not open beside the page".into());
    }
    for key in [
        "appearance",
        "show_bookmarks",
        "show_resources",
        "home",
        "engine",
        "block_trackers",
        "block_ads",
        "third_party_cookies",
        "https_first",
        "fingerprint",
        "strict",
        "clear_on_quit",
        "offer_passwords",
        "check_updates",
        "zoom",
        "find_case",
    ] {
        let control = setting_control(settings_page(controller), key);
        if control == nil {
            return Err(format!("the settings panel has no control for {key}"));
        }
        let label: id = msg_send![control, accessibilityLabel];
        if text(label).is_none_or(|label| label.is_empty()) {
            return Err(format!("the control for {key} has no label"));
        }
    }
    let switch = setting_control(settings_page(controller), "show_resources");
    let _: () = msg_send![switch, performClick: nil];
    spin(0.1);
    if !crate::mac_prefs::load().show_resources || !shown(controller, "resourceLabel") {
        return Err("the resource usage setting did not take effect".into());
    }
    let menu = chrome::main_menu(this);
    let title = string("Show Resource Usage");
    let item: id = msg_send![menu, itemWithTitle: title];
    let _: () = msg_send![title, release];
    let state: isize = msg_send![item, state];
    if state != 1 {
        return Err("the ⋮ menu does not show that resource usage is on".into());
    }
    let index: isize = msg_send![menu, indexOfItem: item];
    let _: () = msg_send![menu, performActionForItemAtIndex: index];
    spin(0.1);
    if crate::mac_prefs::load().show_resources {
        return Err("the ⋮ menu did not turn resource usage off".into());
    }

    let home = setting_control(settings_page(controller), "home");
    set_text(home, "example.com/start");
    let _: BOOL = msg_send![home, sendAction: sel!(settingChanged:) to: controller];
    if (*shell(this)).prefs.home != "https://example.com/start" {
        return Err("the home page was not saved".into());
    }
    settings::set(this, "home", "javascript:alert(1)");
    if (*shell(this)).prefs.home.starts_with("javascript") {
        return Err("a script was accepted as the home page".into());
    }
    settings::set(this, "home", "about:blank");
    settings::close_settings(this, sel!(closeSettings:), nil);
    check_layout(controller, window, 0.0)?;
    println!("Settings panel passed");
    Ok(())
}

unsafe fn attribute(object: id, getter: Sel) -> Option<String> {
    let answers: BOOL = msg_send![object, respondsToSelector: getter];
    if answers == NO {
        return None;
    }
    let value: id = msg_send![object, performSelector: getter];
    if value == nil {
        return None;
    }
    let is_text: BOOL = msg_send![value, isKindOfClass: class!(NSString)];
    if is_text == NO {
        return None;
    }
    text(value).filter(|value| !value.is_empty())
}

/// Every text that a view, or a menu, and what lies in it can show.
unsafe fn all_texts(root: id, found: &mut Vec<String>) {
    for getter in [
        sel!(title),
        sel!(stringValue),
        sel!(placeholderString),
        sel!(toolTip),
        sel!(accessibilityLabel),
        sel!(accessibilityHelp),
    ] {
        found.extend(attribute(root, getter));
    }
    for getter in [sel!(subviews), sel!(itemArray), sel!(submenu)] {
        let answers: BOOL = msg_send![root, respondsToSelector: getter];
        if answers == NO {
            continue;
        }
        let children: id = msg_send![root, performSelector: getter];
        if children == nil {
            continue;
        }
        let is_list: BOOL = msg_send![children, isKindOfClass: class!(NSArray)];
        if is_list == YES {
            let count: usize = msg_send![children, count];
            for index in 0..count {
                let child: id = msg_send![children, objectAtIndex: index];
                all_texts(child, found);
            }
        } else {
            all_texts(children, found);
        }
    }
}

/// Labels in the settings panel that do not fit their place.
unsafe fn cut_off(page: id) -> Vec<String> {
    let views: id = msg_send![page, subviews];
    let count: usize = msg_send![views, count];
    let mut found = Vec::new();
    for index in 0..count {
        let view: id = msg_send![views, objectAtIndex: index];
        let is_menu: BOOL = msg_send![view, isKindOfClass: class!(NSPopUpButton)];
        let is_button: BOOL = msg_send![view, isKindOfClass: class!(NSButton)];
        let is_label: BOOL = msg_send![view, isKindOfClass: class!(NSTextField)];
        let editable: BOOL = if is_label == YES {
            msg_send![view, isEditable]
        } else {
            NO
        };
        if (is_button == NO && is_label == NO) || editable == YES {
            continue;
        }
        let frame: NSRect = msg_send![view, frame];
        let needed: NSSize = if is_label == YES {
            let cell: id = msg_send![view, cell];
            let wraps: BOOL = msg_send![cell, wraps];
            if wraps == YES {
                continue;
            }
            msg_send![cell, cellSize]
        } else {
            msg_send![view, fittingSize]
        };
        // A menu measures its longest option.
        let slack = if is_menu == YES { 0.0 } else { 1.0 };
        if needed.width > frame.size.width + slack {
            let name = attribute(view, sel!(title)).or(attribute(view, sel!(stringValue)));
            found.push(format!(
                "{name:?} needs {} of {}",
                needed.width, frame.size.width
            ));
        }
    }
    found
}

/// Changing the language reaches everything on screen, at once and both ways.
unsafe fn check_language(app: id, controller: id, window: id) -> Result<(), String> {
    use crate::language::{current, Language};
    let this = &*controller;
    let content: id = msg_send![window, contentView];
    settings::show(this, settings::Panel::Settings);
    let profiles_window = super::profiles::show(super::profiles::manager());
    settings::set(this, "language", "es");
    spin(0.3);
    if current() != Language::Spanish {
        return Err("the language did not change".into());
    }
    let mut shown = Vec::new();
    all_texts(content, &mut shown);
    let main_menu: id = msg_send![app, mainMenu];
    all_texts(main_menu, &mut shown);
    // macOS adds this one, under Edit > AutoFill, in the language the app started in.
    shown.retain(|text| text != "Passwords…");
    all_texts(chrome::main_menu(this), &mut shown);
    let manager = super::profiles::manager();
    let other: id = *(*manager).get_ivar("window");
    if other == profiles_window {
        return Err("the profiles window was not rebuilt".into());
    }
    let other: id = msg_send![other, contentView];
    all_texts(other, &mut shown);
    let english: Vec<_> = crate::spanish::TEXTS
        .iter()
        .filter(|(key, value)| key != value && shown.iter().any(|text| text == key))
        // The language's own name, offered as an option.
        .map(|(key, _)| *key)
        .collect();
    if !english.is_empty() {
        return Err(format!("still in English: {english:?}"));
    }
    for expected in ["Archivo", "Atrás", "Idioma", "¿Quién usa RustChrome?"] {
        if !shown.iter().any(|text| text == expected) {
            return Err(format!("{expected:?} is nowhere to be seen"));
        }
    }
    for panel in [settings::Panel::Settings, settings::Panel::Passwords] {
        settings::show(this, panel);
        spin(0.3);
        let cut = cut_off(settings_page(controller));
        if !cut.is_empty() {
            return Err(format!("does not fit in Spanish: {cut:?}"));
        }
    }
    settings::set(this, "language", "system"); // English in this test
    let other: id = *(*manager).get_ivar("window");
    let _: () = msg_send![other, orderOut: nil];
    settings::close_settings(this, sel!(closeSettings:), nil);
    let _: () = msg_send![window, makeKeyAndOrderFront: nil];
    spin(0.3);
    let back: id = *this.get_ivar("backButton");
    if attribute(back, sel!(toolTip)).as_deref() != Some("Back") {
        return Err("the interface did not return to English".into());
    }
    println!("Languages passed: {} texts seen", shown.len());
    Ok(())
}

/// A saved choice of Spanish reaches web pages when the browser starts.
unsafe fn check_web_language(view: id) -> Result<(), String> {
    script(
        view,
        "document.title = `speaks ${navigator.language.slice(0, 2)}`",
    );
    wait_for_title(view, "speaks es")?;
    println!("Pages are asked for Spanish");
    Ok(())
}

/// Buttons that a page styles in part lose the raised edge and square corners.
/// Untouched ones stay native, and those that a site designs stay as they are.
unsafe fn check_web_buttons(controller: id, view: id) -> Result<(), String> {
    let start = std::env::var("RUSTCHROME_START_URL").map_err(|error| error.to_string())?;
    load(&*controller, view, &format!("{start}forms"));
    wait_for_title(view, "Forms")?;
    script(
        view,
        "document.title = [...document.querySelectorAll('button')].map(button => {
           const style = getComputedStyle(button);
           return `${style.borderTopStyle} ${style.borderTopLeftRadius}`;
         }).join(', ')",
    );
    wait_for_title(view, "solid 6px, solid 6px, solid 6px, none 0px")?;
    println!("Buttons on pages passed");
    Ok(())
}

/// The page scrolls behind the bars, but its own layout stays clear of them, and
/// the pointer over a bar does not reach it.
unsafe fn check_page_under_bars(controller: id, window: id, view: id) -> Result<(), String> {
    if !glass::page_goes_under_bars() {
        println!("Page under the bars: needs macOS 26, skipped");
        return Ok(());
    }
    let this = &*controller;
    let start = std::env::var("RUSTCHROME_START_URL").map_err(|error| error.to_string())?;
    load(this, view, &format!("{start}under-bars"));
    let area = (*shell(this)).page_area;
    let full: NSRect = msg_send![view, frame];
    if full.size.height <= area.size.height {
        return Err("the page does not reach behind the bars".into());
    }
    // An earlier run may have left the site zoomed in.
    let zoom: f64 = msg_send![view, pageZoom];
    let width = (area.size.width / zoom).round();
    let height = (area.size.height / zoom).round();
    wait_for_title(view, &format!("{width}x{height} top 0"))?;
    script(
        view,
        "document.title = 'still'; onmousemove = () => document.title = 'moved'",
    );
    wait_for_title(view, "still")?;
    let toolbar: id = *this.get_ivar("toolbarRow");
    let over_bar = centre(toolbar);
    let over_page = NSPoint::new(area.size.width / 2.0, area.origin.y + 100.0);
    // As AppKit does it: whoever tracks the pointer over the view hears of it,
    // even where another view covers it.
    let move_to = |at: NSPoint| {
        let areas: id = msg_send![view, trackingAreas];
        let count: usize = msg_send![areas, count];
        for index in 0..count {
            let area: id = msg_send![areas, objectAtIndex: index];
            let owner: id = msg_send![area, owner];
            let hears: BOOL = msg_send![owner, respondsToSelector: sel!(mouseMoved:)];
            if hears == YES {
                let _: () = msg_send![owner, mouseMoved: mouse(window, 5, at)];
            }
        }
    };
    // WebKit ignores the pointer unless the window is in front, and other apps may
    // take its place at any time. So move, and only trust a round that began and
    // ended in front.
    let app: id = msg_send![class!(NSApplication), sharedApplication];
    for _ in 0..20 {
        let _: () = msg_send![app, activateIgnoringOtherApps: YES];
        let _: () = msg_send![window, makeKeyAndOrderFront: nil];
        script(view, "document.title = 'still'");
        wait_for_title(view, "still")?;
        move_to(over_bar);
        spin(0.2);
        let title: id = msg_send![view, title];
        if text(title).as_deref() != Some("still") {
            return Err("the pointer over a bar reached the page behind it".into());
        }
        move_to(over_page);
        spin(0.2);
        let title: id = msg_send![view, title];
        if text(title).as_deref() == Some("moved") {
            println!("Page under the bars passed");
            return Ok(());
        }
    }
    Err("the page never heard of the pointer".into())
}

/// Data must be gone after a run that ended with "clear on quit".
unsafe fn check_cleared(view: id) -> Result<(), String> {
    let start = std::env::var("RUSTCHROME_START_URL").map_err(|error| error.to_string())?;
    let check = format!("{start}rc-check-cookie");
    navigate(view, &check);
    wait_for_title(view, "COOKIE_NONE")?;
    println!("Site data was cleared on quit");
    Ok(())
}

/// Save a picture of the window as macOS draws it, glass included.
unsafe fn snapshot(controller: id, window: id, page: &str, path: &str) -> Result<(), String> {
    let this = &*controller;
    if std::env::var_os("RUSTCHROME_UI_TEST_SNAPSHOT_PROFILES").is_some() {
        let window = super::profiles::show(super::profiles::manager());
        spin(1.5);
        return capture(window, path);
    }
    let private = std::env::var_os("RUSTCHROME_UI_TEST_SNAPSHOT_PRIVATE").is_some();
    // A picture taken while the window still grows would show it distorted.
    let _: () = msg_send![window, setAnimationBehavior: 2isize]; // none
    let bookmarks = rc_core::store::bookmarks_path();
    for (title, path) in [("Mail", "mail"), ("Calendar", "calendar"), ("News", "news")] {
        crate::bookmarks::save(&bookmarks, title, &format!("{page}{path}"))
            .map_err(|error| error.to_string())?;
    }
    settings::set(this, "show_bookmarks", "true");
    settings::set(this, "show_resources", "true");
    for index in 1..=3 {
        add_tab(this, &format!("{page}site-{index}"), private).map_err(str::to_string)?;
        wait_for_url(active_view(this), &format!("{page}site-{index}"))?;
    }
    if std::env::var_os("RUSTCHROME_UI_TEST_SNAPSHOT_FORMS").is_some() {
        load(this, active_view(this), &format!("{page}forms"));
        spin(1.5);
        return capture(window, path);
    }
    // How far down to scroll the panel.
    if let Ok(down) = std::env::var("RUSTCHROME_UI_TEST_SNAPSHOT_SETTINGS") {
        settings::show(this, settings::Panel::Settings);
        let down: f64 = down.parse().map_err(|_| "how far must be a number")?;
        if down > 0.0 {
            spin(0.5);
            let scroll: id = *this.get_ivar("settingsScroll");
            let page: id = msg_send![scroll, documentView];
            let _: () = msg_send![page, scrollPoint: NSPoint::new(0.0, down)];
        }
    } else {
        chrome::open_find(this, sel!(openFind:), nil);
    }
    if std::env::var_os("RUSTCHROME_UI_TEST_SNAPSHOT_SCROLLED").is_some() {
        load(this, active_view(this), &format!("{page}gallery"));
        spin(2.5);
        return capture(window, path);
    }
    let tabs: id = *this.get_ivar("tabs");
    let _: () = msg_send![tabs, selectTabViewItemAtIndex: 2isize];
    if std::env::var_os("RUSTCHROME_UI_TEST_SNAPSHOT_HOVER").is_some() {
        spin(2.0);
        let content: id = msg_send![window, contentView];
        let frame: id = msg_send![content, superview];
        highlight_all(frame);
        return capture(window, path);
    }
    if std::env::var_os("RUSTCHROME_UI_TEST_SNAPSHOT_SETTINGS").is_none() {
        chrome::open_find(this, sel!(openFind:), nil);
    }
    spin(2.5);
    capture(window, path)
}

/// Show every button as if the pointer were over it.
unsafe fn highlight_all(view: id) {
    let is_button: BOOL = msg_send![view, isKindOfClass: super::hover::button_class()];
    if is_button == YES {
        let _: () = msg_send![view, mouseEntered: nil];
    }
    let children: id = msg_send![view, subviews];
    let count: usize = msg_send![children, count];
    for index in 0..count {
        highlight_all(msg_send![children, objectAtIndex: index]);
    }
}

unsafe fn capture(window: id, path: &str) -> Result<(), String> {
    type Capture = unsafe extern "C" fn(NSRect, u32, u32, u32) -> id;
    // Stage Manager tilts the windows of an app that is not in front.
    let app: id = msg_send![class!(NSApplication), sharedApplication];
    let _: () = msg_send![app, activateIgnoringOtherApps: YES];
    let _: () = msg_send![window, makeKeyAndOrderFront: nil];
    spin(1.0);
    // An app may always capture its own windows. The function is no longer in the
    // SDK, so look it up.
    let name = c"CGWindowListCreateImage";
    let capture = libc::dlsym(libc::RTLD_DEFAULT, name.as_ptr());
    if capture.is_null() {
        return Err("this macOS cannot capture its own window".into());
    }
    let capture: Capture = std::mem::transmute(capture);
    let number: isize = msg_send![window, windowNumber];
    let infinity = f64::INFINITY;
    let null = NSRect::new(NSPoint::new(infinity, infinity), NSSize::new(0.0, 0.0));
    let image = capture(null, 1 << 3, number as u32, 1);
    if image == nil {
        return Err("macOS returned no picture of the window".into());
    }
    let bitmap: id = msg_send![class!(NSBitmapImageRep), alloc];
    let init: unsafe extern "C" fn(id, Sel, id) -> id =
        std::mem::transmute(objc_msgSend as *const c_void);
    let bitmap = init(bitmap, sel!(initWithCGImage:), image);
    let properties: id = msg_send![class!(NSDictionary), dictionary];
    let data: id = msg_send![bitmap, representationUsingType: 4usize properties: properties];
    let path = string(path);
    let saved: BOOL = msg_send![data, writeToFile: path atomically: YES];
    let _: () = msg_send![path, release];
    if saved == NO {
        return Err("could not save the picture of the window".into());
    }
    Ok(())
}

unsafe fn toggle_status_check(controller: id, window: id) -> Result<(), String> {
    let this = &*controller;
    let label: id = *this.get_ivar("resourceLabel");
    if shown(controller, "resourceLabel") {
        return Err("resource usage must be hidden by default".into());
    }
    chrome::toggle_status(this, sel!(toggleStatus:), nil);
    check_layout(controller, window, crate::layout::STATUS_HEIGHT)?;
    spin(0.3);
    update_resources(this, sel!(updateResources:), nil);
    let value: id = msg_send![label, stringValue];
    let status = text(value).unwrap_or_default();
    // At least the browser and one page process.
    if !status.contains('%') || !status.contains("MB") || !status.contains("processes") {
        return Err(format!("resource usage is incomplete: {status}"));
    }
    println!("Resource usage: {status}");
    chrome::toggle_status(this, sel!(toggleStatus:), nil);
    Ok(())
}

/// Finds, zooms, pop-ups, failures, dialogs and links from other apps. Starts and
/// ends with `view` as the only tab, showing a page from the test server.
unsafe fn check_browsing(
    app: id,
    controller: id,
    window: id,
    view: id,
    base: &url::Url,
) -> Result<(), String> {
    let this = &*controller;
    let page = |query: &str| {
        let mut url = base.clone();
        url.set_query(Some(query));
        url.to_string()
    };
    let home = page("tab=browsing");
    load(this, view, &home);
    wait_for_url(view, &home)?;

    // Favourites bar: toggled with a shortcut, persisted, hidden in private tabs.
    press(app, window, "B", COMMAND | SHIFT)?;
    if !rc_core::store::Prefs::load().show_bookmarks {
        return Err("favourites bar preference was not saved".into());
    }
    check_layout(controller, window, crate::layout::FAVOURITES_HEIGHT)?;
    add_tab(this, "about:blank", true).map_err(str::to_string)?;
    check_layout(controller, window, 0.0)?;
    if !shown(controller, "privateBadge") {
        return Err("private badge is missing".into());
    }
    let closed_before = (*shell(this)).closed.closed.len();
    press(app, window, "w", COMMAND)?;
    if (*shell(this)).closed.closed.len() != closed_before {
        return Err("a private tab was remembered as closed".into());
    }
    press(app, window, "B", COMMAND | SHIFT)?;

    // Find.
    let result: id = *this.get_ivar("findResult");
    let field: id = *this.get_ivar("findField");
    press(app, window, "f", COMMAND)?;
    if !shown(controller, "findBar") {
        return Err("the find bar did not open".into());
    }
    set_text(field, "no such words here");
    press(app, window, "g", COMMAND)?;
    wait_until("a failed search", || {
        let value: id = msg_send![result, stringValue];
        text(value).as_deref() == Some("Not found")
    })?;
    set_text(field, "test page");
    press(app, window, "G", COMMAND | SHIFT)?;
    wait_until("a successful search", || {
        let value: id = msg_send![result, stringValue];
        text(value).as_deref() == Some("")
    })?;
    chrome::field_command(this, sel!(x), field, nil, sel!(cancelOperation:));
    if shown(controller, "findBar") {
        return Err("Escape did not close the find bar".into());
    }
    wait_until("the site's icon", || (*tab_state(this, view)).icon != nil)?;

    // Zoom is remembered for normal tabs only.
    press(app, window, "0", COMMAND)?;
    press(app, window, "=", COMMAND)?;
    let zoom: f64 = msg_send![view, pageZoom];
    let saved = rc_core::filter::zoom_for(&rc_core::filter::load_zooms(), &home);
    if zoom != 1.1 || saved != Some(1.1) {
        return Err(format!("zoom in failed: {zoom}, saved {saved:?}"));
    }
    add_tab(this, &home, true).map_err(str::to_string)?;
    let private = active_view(this);
    wait_for_url(private, &home)?;
    let private_zoom: f64 = msg_send![private, pageZoom];
    press(app, window, "-", COMMAND)?;
    let saved = rc_core::filter::zoom_for(&rc_core::filter::load_zooms(), &home);
    if private_zoom != 1.0 || saved != Some(1.1) {
        return Err("a private tab used or changed the saved zoom".into());
    }

    // Pop-ups inherit private mode; scripts cannot open them without a click.
    script(private, "window.open('?tab=popup'); 0");
    wait_until("a pop-up", || tab_count(controller) == 3)?;
    let popup = active_view(this);
    if popup == private || !is_private(popup) {
        return Err("a pop-up from a private tab is not private".into());
    }
    wait_for_url(popup, &page("tab=popup"))?;
    script(popup, "window.close(); 0");
    wait_until("window.close()", || tab_count(controller) == 2)?;
    if active_view(this) != private {
        return Err("closing a pop-up did not return to its opener".into());
    }
    script(private, "window.open(); 0");
    wait_until("an empty pop-up", || tab_count(controller) == 3)?;
    close_tab(this, sel!(closeTab:), nil);
    script(
        private,
        "setTimeout(() => window.open('?tab=blocked'), 1500); 0",
    );
    spin(2.5);
    if tab_count(controller) != 2 {
        return Err("a page opened a pop-up without a click".into());
    }
    script(private, "window.close(); 0");
    spin(0.3);
    if tab_count(controller) != 2 {
        return Err("a page closed a tab it did not open".into());
    }

    // Background tabs share the opener's session and leave it selected.
    let target = page("tab=background");
    let value = string(&target);
    let address: id = msg_send![class!(NSURL), URLWithString: value];
    let _: () = msg_send![value, release];
    let request: id = msg_send![class!(NSURLRequest), requestWithURL: address];
    open_in_background(this, private, request);
    if active_view(this) != private || tab_count(controller) != 3 {
        return Err("a background tab took the selection".into());
    }

    // Links from other apps open in normal tabs even from a private one.
    let outside = page("tab=outside");
    let value = string(&outside);
    let address: id = msg_send![class!(NSURL), URLWithString: value];
    let _: () = msg_send![value, release];
    let urls: id = msg_send![class!(NSArray), arrayWithObject: address];
    open_urls(this, sel!(application:openURLs:), app, urls);
    let opened = active_view(this);
    if is_private(opened) || tab_count(controller) != 4 {
        return Err("an outside link did not open in a normal tab".into());
    }
    wait_for_url(opened, &outside)?;

    // Reopening, and choosing tabs by number.
    press(app, window, "w", COMMAND)?;
    press(app, window, "T", COMMAND | SHIFT)?;
    let reopened = active_view(this);
    wait_for_url(reopened, &outside)?;
    press(app, window, "1", COMMAND)?;
    if active_view(this) != view {
        return Err("Cmd+1 did not select the first tab".into());
    }
    press(app, window, "9", COMMAND)?;
    if active_view(this) != reopened {
        return Err("Cmd+9 did not select the last tab".into());
    }
    while tab_count(controller) > 1 {
        press(app, window, "9", COMMAND)?;
        press(app, window, "w", COMMAND)?;
    }

    // A failed page keeps its address and stays out of history.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").map_err(|e| e.to_string())?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    drop(listener);
    let missing = format!("http://127.0.0.1:{port}/missing");
    load(this, view, &missing);
    wait_for_title(view, "Page not available")?;
    spin(0.2);
    if page_url(this, view).as_deref() != Some(missing.as_str()) {
        return Err(format!(
            "the error page shows {:?} instead of {missing}",
            page_url(this, view)
        ));
    }
    let visits = crate::history::load(&crate::history::path()).map_err(|e| e.to_string())?;
    if visits.iter().any(|visit| visit.url == missing) {
        return Err("a failed page was written to history".into());
    }
    let server = std::net::TcpListener::bind(("127.0.0.1", port)).map_err(|e| e.to_string())?;
    let answer = std::thread::spawn(move || {
        use std::io::{Read, Write};
        if let Ok((mut stream, _)) = server.accept() {
            let _ = stream.read(&mut [0u8; 2048]);
            let body = "<title>Recovered</title>";
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
        }
    });
    press(app, window, "r", COMMAND)?;
    wait_for_title(view, "Recovered")?;
    let _ = answer.join();
    if (*tab_state(this, view)).failed_url.is_some() {
        return Err("the error state survived a successful reload".into());
    }
    press(app, window, "[", COMMAND)?;
    wait_for_url(view, &home)?;

    // Script dialogs answer the page on both paths.
    for (accept, expected) in [(true, "true"), (false, "false")] {
        let mode = string("NSModalPanelRunLoopMode");
        let modes: id = msg_send![class!(NSArray), arrayWithObject: mode];
        let action = if accept {
            sel!(acceptTestAlert:)
        } else {
            sel!(dismissTestAlert:)
        };
        let _: () = msg_send![controller, performSelector: action
            withObject: nil afterDelay: 0.6f64 inModes: modes];
        let _: () = msg_send![mode, release];
        script(view, "document.title = String(confirm('Continue?')); 0");
        wait_for_title(view, expected)?;
    }
    (*tab_state(this, view)).dialogs_blocked = true;
    script(view, "document.title = 'blocked ' + prompt('Name?'); 0");
    wait_for_title(view, "blocked null")?;

    // Pages may build their own frames.
    script(
        view,
        "const f = document.createElement('iframe');
         f.srcdoc = '<script>parent.document.title = \"frame loaded\"</script>';
         document.body.append(f); 0",
    );
    wait_for_title(view, "frame loaded")?;

    // A script cannot open background tabs by faking Cmd+click.
    let faked = page("tab=faked");
    script(
        view,
        "const a = document.createElement('a'); a.href = '?tab=faked';
         document.body.append(a);
         a.dispatchEvent(new MouseEvent('click', {metaKey: true, bubbles: true})); 0",
    );
    spin(0.7);
    if tab_count(controller) != 1 {
        return Err("a script opened a tab with a fake Cmd+click".into());
    }
    load(this, view, &faked);
    wait_for_url(view, &faked)?;

    // Leaving an error page for a blank one must drop the failed address.
    load(this, view, &missing);
    wait_for_title(view, "Page not available")?;
    navigate(view, "about:blank");
    wait_until("the failed address to clear", || {
        (*tab_state(this, view)).failed_url.is_none()
    })?;
    let field: id = *this.get_ivar("address");
    let shown: id = msg_send![field, stringValue];
    if text(shown).is_some_and(|shown| !shown.is_empty()) {
        return Err("a blank page is shown under another address".into());
    }

    load(this, view, &format!("{home}&name=España y más"));
    wait_for_url(view, &format!("{home}&name=Espa%C3%B1a%20y%20m%C3%A1s"))?;
    load(this, view, &home);
    wait_for_url(view, &home)?;
    println!("Find, zoom, pop-ups, failures and dialogs passed");
    Ok(())
}
