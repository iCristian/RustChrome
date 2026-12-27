//! JavaScript dialogs and file inputs. WebKit shows nothing by itself, and
//! raises an exception if a completion handler is dropped, so every path here
//! calls its handler exactly once.

use super::*;

const OK: isize = 1000; // NSAlertFirstButtonReturn

unsafe fn host(frame: id) -> String {
    let origin: id = msg_send![frame, securityOrigin];
    let host: id = msg_send![origin, host];
    text(host)
        .filter(|host| !host.is_empty())
        .unwrap_or_else(|| tr("This page").into())
}

/// Show a dialog for `view`. Returns `None` when it was cancelled or blocked,
/// otherwise the text field's contents (empty when there is no field).
unsafe fn ask(
    this: &Object,
    view: id,
    frame: id,
    message: id,
    cancellable: bool,
    default_text: Option<id>,
) -> Option<String> {
    let state = &mut *tab_state(this, view);
    if state.dialogs_blocked {
        return None;
    }
    state.dialogs += 1;
    let repeated = state.dialogs > 1;
    let item = item_for_view(this, view);
    if item == nil {
        return None;
    }
    let tabs: id = *this.get_ivar("tabs");
    let _: () = msg_send![tabs, selectTabViewItem: item];

    let alert: id = msg_send![class!(NSAlert), new];
    let title = string(&say!("{} says", host(frame)));
    let _: () = msg_send![alert, setMessageText: title];
    let _: () = msg_send![title, release];
    if message != nil {
        let _: () = msg_send![alert, setInformativeText: message];
    }
    for (label, shown) in [(tr("OK"), true), (tr("Cancel"), cancellable)] {
        if shown {
            let label = string(label);
            let _: id = msg_send![alert, addButtonWithTitle: label];
            let _: () = msg_send![label, release];
        }
    }
    if repeated {
        let label = string(tr("Don’t allow this page to show more dialogs"));
        let _: () = msg_send![alert, setShowsSuppressionButton: YES];
        let button: id = msg_send![alert, suppressionButton];
        let _: () = msg_send![button, setTitle: label];
        let _: () = msg_send![label, release];
    }
    let mut field = nil;
    if let Some(value) = default_text {
        field = msg_send![class!(NSTextField), alloc];
        field = msg_send![field, initWithFrame:
            NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(260.0, 24.0))];
        if value != nil {
            let _: () = msg_send![field, setStringValue: value];
        }
        let _: () = msg_send![alert, setAccessoryView: field];
        let _: () = msg_send![field, release];
        let window: id = msg_send![alert, window];
        let _: () = msg_send![window, setInitialFirstResponder: field];
    }
    let response: isize = msg_send![alert, runModal];
    if repeated {
        let button: id = msg_send![alert, suppressionButton];
        let checked: isize = msg_send![button, state];
        (*tab_state(this, view)).dialogs_blocked = checked == 1;
    }
    let result = (response == OK).then(|| {
        if field == nil {
            String::new()
        } else {
            let value: id = msg_send![field, stringValue];
            text(value).unwrap_or_default()
        }
    });
    let _: () = msg_send![alert, release];
    result
}

extern "C" fn alert(this: &Object, _: Sel, view: id, message: id, frame: id, handler: id) {
    unsafe {
        ask(this, view, frame, message, false, None);
        let handler = &*(handler as *const Block<(), ()>);
        handler.call(());
    }
}

extern "C" fn confirm(this: &Object, _: Sel, view: id, message: id, frame: id, handler: id) {
    unsafe {
        let accepted = ask(this, view, frame, message, true, None).is_some();
        let handler = &*(handler as *const Block<(BOOL,), ()>);
        handler.call((if accepted { YES } else { NO },));
    }
}

extern "C" fn prompt(
    this: &Object,
    _: Sel,
    view: id,
    message: id,
    default_text: id,
    frame: id,
    handler: id,
) {
    unsafe {
        let answer = ask(this, view, frame, message, true, Some(default_text));
        let handler = &*(handler as *const Block<(id,), ()>);
        match answer {
            Some(answer) => {
                let answer = string(&answer);
                handler.call((answer,));
                let _: () = msg_send![answer, release];
            }
            None => handler.call((nil,)),
        }
    }
}

extern "C" fn choose_files(_: &Object, _: Sel, _: id, parameters: id, _: id, handler: id) {
    unsafe {
        let multiple: BOOL = msg_send![parameters, allowsMultipleSelection];
        let directories: BOOL = msg_send![parameters, allowsDirectories];
        let panel: id = msg_send![class!(NSOpenPanel), openPanel];
        let _: () = msg_send![panel, setAllowsMultipleSelection: multiple];
        let _: () = msg_send![panel, setCanChooseDirectories: directories];
        let _: () = msg_send![panel, setCanChooseFiles: YES];
        let response: isize = msg_send![panel, runModal];
        let urls: id = if response == 1 {
            msg_send![panel, URLs]
        } else {
            nil
        };
        let handler = &*(handler as *const Block<(id,), ()>);
        handler.call((urls,));
    }
}

pub unsafe fn register(decl: &mut ClassDecl) {
    decl.add_method(
        sel!(webView:runJavaScriptAlertPanelWithMessage:initiatedByFrame:completionHandler:),
        alert as extern "C" fn(&Object, Sel, id, id, id, id),
    );
    decl.add_method(
        sel!(webView:runJavaScriptConfirmPanelWithMessage:initiatedByFrame:completionHandler:),
        confirm as extern "C" fn(&Object, Sel, id, id, id, id),
    );
    decl.add_method(
        sel!(webView:runJavaScriptTextInputPanelWithPrompt:defaultText:initiatedByFrame:completionHandler:),
        prompt as extern "C" fn(&Object, Sel, id, id, id, id, id),
    );
    decl.add_method(
        sel!(webView:runOpenPanelWithParameters:initiatedByFrame:completionHandler:),
        choose_files as extern "C" fn(&Object, Sel, id, id, id, id),
    );
}
