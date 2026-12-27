//! Saved passwords, in the user's login Keychain. macOS encrypts them, unlocks
//! them with the login password, and asks the user before letting any app other
//! than the one that saved an item read it.

use super::*;
use crate::logins::Origin;

#[link(name = "Security", kind = "framework")]
extern "C" {
    static kSecClass: id;
    static kSecClassInternetPassword: id;
    static kSecAttrSecurityDomain: id;
    static kSecAttrServer: id;
    static kSecAttrPort: id;
    static kSecAttrProtocol: id;
    static kSecAttrProtocolHTTP: id;
    static kSecAttrProtocolHTTPS: id;
    static kSecAttrAccount: id;
    static kSecAttrLabel: id;
    static kSecValueData: id;
    static kSecReturnData: id;
    static kSecReturnAttributes: id;
    static kSecMatchLimit: id;
    static kSecMatchLimitAll: id;
    fn SecItemAdd(attributes: id, result: *mut id) -> i32;
    fn SecItemCopyMatching(query: id, result: *mut id) -> i32;
    fn SecItemUpdate(query: id, changes: id) -> i32;
    fn SecItemDelete(query: id) -> i32;
    fn SecCopyErrorMessageString(status: i32, reserved: *const c_void) -> id;
}

const NOT_FOUND: i32 = -25300;

/// Marks our items, so that passwords saved by other apps are never listed,
/// changed or deleted. It is part of an item's identity in the Keychain.
fn domain(profile: &str) -> String {
    let mut domain = "RustChrome".to_owned();
    #[cfg(feature = "ui-test")]
    if std::env::var_os("RUSTCHROME_UI_SELFTEST").is_some() {
        // One group per run: several run side by side.
        domain.push_str(" self-test ");
        domain.push_str(&std::env::var("RUSTCHROME_TEST_STORE").unwrap_or_default());
    }
    if profile != crate::profiles::FIRST {
        domain.push_str(" profile ");
        domain.push_str(profile);
    }
    domain
}

#[derive(Clone, Debug, PartialEq)]
pub struct Login {
    pub origin: Origin,
    pub user: String,
}

fn check(status: i32) -> Result<(), String> {
    if status == 0 {
        return Ok(());
    }
    unsafe {
        let message = SecCopyErrorMessageString(status, std::ptr::null());
        let result = text(message);
        if message != nil {
            let _: () = msg_send![message, release];
        }
        Err(result.unwrap_or_else(|| say!("Keychain error {}", status)))
    }
}

unsafe fn put(query: id, key: id, value: &str) {
    let value = string(value);
    let _: () = msg_send![query, setObject: value forKey: key];
    let _: () = msg_send![value, release];
}

unsafe fn put_flag(query: id, key: id) {
    let yes: id = msg_send![class!(NSNumber), numberWithBool: YES];
    let _: () = msg_send![query, setObject: yes forKey: key];
}

/// The logins of the open profile.
unsafe fn ours() -> id {
    of_profile(profiles::current())
}

unsafe fn of_profile(profile: &str) -> id {
    let query: id = msg_send![class!(NSMutableDictionary), dictionary];
    let _: () = msg_send![query, setObject: kSecClassInternetPassword forKey: kSecClass];
    put(query, kSecAttrSecurityDomain, &domain(profile));
    query
}

unsafe fn find(login: &Login) -> id {
    let query = ours();
    let protocol = if login.origin.https {
        kSecAttrProtocolHTTPS
    } else {
        kSecAttrProtocolHTTP
    };
    let _: () = msg_send![query, setObject: protocol forKey: kSecAttrProtocol];
    put(query, kSecAttrServer, &login.origin.host);
    let port: id = msg_send![class!(NSNumber), numberWithInt: i32::from(login.origin.port)];
    let _: () = msg_send![query, setObject: port forKey: kSecAttrPort];
    put(query, kSecAttrAccount, &login.user);
    query
}

unsafe fn secret(password: &str) -> id {
    msg_send![class!(NSData), dataWithBytes: password.as_ptr() length: password.len()]
}

/// Save a password, replacing the one for the same site and user name.
pub unsafe fn save(login: &Login, password: &str) -> Result<(), String> {
    let changes: id = msg_send![class!(NSMutableDictionary), dictionary];
    let _: () = msg_send![changes, setObject: secret(password) forKey: kSecValueData];
    match SecItemUpdate(find(login), changes) {
        NOT_FOUND => {}
        status => return check(status),
    }
    let item = find(login);
    let _: () = msg_send![item, setObject: secret(password) forKey: kSecValueData];
    put(
        item,
        kSecAttrLabel,
        &format!("RustChrome: {}", login.origin.host),
    );
    check(SecItemAdd(item, std::ptr::null_mut()))
}

/// Every saved login, without its password. macOS does not ask for this.
pub unsafe fn list() -> Result<Vec<Login>, String> {
    let query = ours();
    let _: () = msg_send![query, setObject: kSecMatchLimitAll forKey: kSecMatchLimit];
    put_flag(query, kSecReturnAttributes);
    let mut found = nil;
    match SecItemCopyMatching(query, &mut found) {
        NOT_FOUND => return Ok(Vec::new()),
        status => check(status)?,
    }
    let count: usize = msg_send![found, count];
    let mut logins = Vec::new();
    for index in 0..count {
        let item: id = msg_send![found, objectAtIndex: index];
        let host: id = msg_send![item, objectForKey: kSecAttrServer];
        let user: id = msg_send![item, objectForKey: kSecAttrAccount];
        let port: id = msg_send![item, objectForKey: kSecAttrPort];
        let protocol: id = msg_send![item, objectForKey: kSecAttrProtocol];
        let (Some(host), false, false) = (text(host), port == nil, protocol == nil) else {
            continue;
        };
        let port: i32 = msg_send![port, intValue];
        let https: BOOL = msg_send![protocol, isEqual: kSecAttrProtocolHTTPS];
        logins.push(Login {
            origin: Origin {
                https: https == YES,
                host,
                port: port as u16,
            },
            user: text(user).unwrap_or_default(),
        });
    }
    let _: () = msg_send![found, release];
    logins.sort_by(|a, b| (&a.origin.host, &a.user).cmp(&(&b.origin.host, &b.user)));
    Ok(logins)
}

/// Read one password. Callers must have checked the user's identity first.
pub unsafe fn password(login: &Login) -> Result<String, String> {
    let query = find(login);
    put_flag(query, kSecReturnData);
    let mut data = nil;
    check(SecItemCopyMatching(query, &mut data))?;
    let bytes: *const u8 = msg_send![data, bytes];
    let length: usize = msg_send![data, length];
    let value = if length == 0 {
        Vec::new()
    } else {
        std::slice::from_raw_parts(bytes, length).to_vec()
    };
    let _: () = msg_send![data, release];
    String::from_utf8(value).map_err(|_| tr("The saved password is damaged.").into())
}

pub unsafe fn delete(login: &Login) -> Result<(), String> {
    match SecItemDelete(find(login)) {
        NOT_FOUND => Ok(()),
        status => check(status),
    }
}

/// Delete every login of a profile.
pub unsafe fn delete_all(profile: &str) -> Result<(), String> {
    loop {
        match SecItemDelete(of_profile(profile)) {
            NOT_FOUND => return Ok(()),
            status => check(status)?,
        }
    }
}
