//! Applies the chosen language to this process.

use std::sync::OnceLock;

use super::*;
use crate::language::{self, Choice};

/// The Mac's own languages, read before anything here changes them.
unsafe fn system() -> &'static [String] {
    static SYSTEM: OnceLock<Vec<String>> = OnceLock::new();
    SYSTEM.get_or_init(|| {
        #[cfg(feature = "ui-test")]
        if let Ok(tag) = std::env::var("RUSTCHROME_TEST_LANGUAGE") {
            return vec![tag];
        }
        let list: id = msg_send![class!(NSLocale), preferredLanguages];
        let count: usize = msg_send![list, count];
        (0..count)
            .filter_map(|index| {
                let tag: id = msg_send![list, objectAtIndex: index];
                text(tag)
            })
            .collect()
    })
}

/// Our own texts follow at once. Those of AppKit and WebKit, and the languages
/// that sites are asked for, are read once per process, so they follow when this
/// runs before the app object exists. Nothing is saved: other profiles may differ.
pub unsafe fn apply(choice: Choice) {
    let system = system();
    language::set_current(choice.language(system));
    let defaults: id = msg_send![class!(NSUserDefaults), standardUserDefaults];
    let domain = string("NSArgumentDomain");
    let key = string("AppleLanguages");
    let arguments: id = msg_send![defaults, volatileDomainForName: domain];
    let arguments: id = msg_send![arguments, mutableCopy];
    if let Some(order) = choice.order(system) {
        let list: id = msg_send![class!(NSMutableArray), array];
        for tag in order {
            let tag = string(&tag);
            let _: () = msg_send![list, addObject: tag];
            let _: () = msg_send![tag, release];
        }
        let _: () = msg_send![arguments, setObject: list forKey: key];
    } else {
        let _: () = msg_send![arguments, removeObjectForKey: key];
    }
    let _: () = msg_send![defaults, setVolatileDomain: arguments forName: domain];
    for object in [arguments, key, domain] {
        let _: () = msg_send![object, release];
    }
}
