//! Site icons. The page's own sandboxed process downloads and decodes them, and
//! hands over plain pixels, so the browser never parses an image from the web.

use super::*;

const SIDE: usize = 32;
const BYTES: usize = SIDE * SIDE * 4;

/// Runs in a world of its own that page scripts cannot see. Answers with
/// `SIDE`x`SIDE` RGBA pixels in base64, or nothing.
const SCRIPT: &str = r#"
const links = [...document.querySelectorAll('link[rel~="icon" i]')]
  .map(link => link.href).filter(url => /^(https?|data):/.test(url)).slice(0, 4);
links.push(new URL('/favicon.ico', location.href).href);
const draw = async (blob) => {
  let image;
  try { image = await createImageBitmap(blob); }
  catch (e) {
    const url = URL.createObjectURL(blob);
    image = new Image(side, side);
    image.src = url;
    await image.decode();
  }
  const canvas = document.createElement('canvas');
  canvas.width = canvas.height = side;
  const context = canvas.getContext('2d');
  context.drawImage(image, 0, 0, side, side);
  return context.getImageData(0, 0, side, side).data;
};
for (const url of links) {
  try {
    const limit = new AbortController();
    setTimeout(() => limit.abort(), 5000);
    const answer = await fetch(url, {
      credentials: 'omit', referrerPolicy: 'no-referrer', signal: limit.signal
    });
    if (!answer.ok) continue;
    const blob = await answer.blob();
    if (!blob.size || blob.size > 1048576) continue;
    const pixels = await draw(blob);
    if (pixels.some(value => value)) return btoa(String.fromCharCode(...pixels));
  } catch (e) {}
}
return null;
"#;

pub unsafe fn world() -> id {
    let name = string("RustChrome");
    let world: id = msg_send![class!(WKContentWorld), worldWithName: name];
    let _: () = msg_send![name, release];
    world
}

/// Images are kept for the app's lifetime, one per site and session kind.
unsafe fn image(pixels: &[u8]) -> Option<id> {
    if pixels.len() != BYTES {
        return None;
    }
    let space = string("NSDeviceRGBColorSpace");
    let bitmap: id = msg_send![class!(NSBitmapImageRep), alloc];
    let bitmap: id = msg_send![bitmap, initWithBitmapDataPlanes: std::ptr::null_mut::<*mut u8>()
        pixelsWide: SIDE as isize pixelsHigh: SIDE as isize bitsPerSample: 8isize
        samplesPerPixel: 4isize hasAlpha: YES isPlanar: NO colorSpaceName: space
        bitmapFormat: 2usize bytesPerRow: (SIDE * 4) as isize bitsPerPixel: 32isize];
    let _: () = msg_send![space, release];
    if bitmap == nil {
        return None;
    }
    let data: *mut u8 = msg_send![bitmap, bitmapData];
    std::ptr::copy_nonoverlapping(pixels.as_ptr(), data, BYTES);
    let image: id = msg_send![class!(NSImage), alloc];
    let image: id = msg_send![image, initWithSize: NSSize::new(16.0, 16.0)];
    let _: () = msg_send![image, addRepresentation: bitmap];
    let _: () = msg_send![bitmap, release];
    Some(image)
}

unsafe fn symbol(name: &str) -> id {
    let name = string(name);
    let image: id = msg_send![class!(NSImage), imageWithSystemSymbolName: name
        accessibilityDescription: nil];
    let _: () = msg_send![name, release];
    image
}

/// A saved icon's file. Hosts come from parsed addresses, but check anyway that
/// one cannot name another folder.
fn file(host: &str) -> Option<std::path::PathBuf> {
    let safe = !host.starts_with('.')
        && host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-.".contains(&b));
    (safe && !host.is_empty()).then(|| {
        rc_core::data_dir()
            .join("macos-icons")
            .join(format!("{host}.rgba"))
    })
}

/// The icon for a bookmark. Only bookmarked sites are kept on disk.
pub unsafe fn for_bookmark(this: &Object, url: &str) -> id {
    let globe = symbol("globe");
    let Some(host) = rc_core::features::host_of(url) else {
        return globe;
    };
    if let Some(icon) = (*shell(this)).icons.get(&host) {
        return *icon;
    }
    let saved = file(&host)
        .and_then(|path| std::fs::read(path).ok())
        .and_then(|pixels| image(&pixels));
    match saved {
        Some(icon) => {
            (*shell(this)).icons.insert(host, icon);
            icon
        }
        None => globe,
    }
}

pub unsafe fn for_tab(this: &Object, view: id) -> id {
    let state = tab_state(this, view);
    if (*state).icon != nil {
        return (*state).icon;
    }
    symbol(if is_private(view) {
        "eyeglasses"
    } else {
        "globe"
    })
}

/// Forget the icon when the tab moves to another site.
pub unsafe fn committed(this: &Object, view: id, url: &str) {
    let host = rc_core::features::host_of(url).unwrap_or_default();
    let state = tab_state(this, view);
    if (*state).icon_host != host {
        (*state).icon = if is_private(view) {
            nil
        } else {
            (*shell(this)).icons.get(&host).copied().unwrap_or(nil)
        };
        (*state).icon_host = host;
        tab_strip::refresh(this);
    }
}

/// Delete saved icons whose site is no longer bookmarked.
pub fn prune(bookmarked: &[String]) {
    let Ok(files) = std::fs::read_dir(rc_core::data_dir().join("macos-icons")) else {
        return;
    };
    for entry in files.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some(host) = name.strip_suffix(".rgba") else {
            continue;
        };
        if !bookmarked.iter().any(|kept| kept == host) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// Write the icon of a bookmarked site, if it is known.
unsafe fn remember(host: &str, pixels: &[u8]) {
    let bookmarks = crate::bookmarks::load(&rc_core::store::bookmarks_path()).unwrap_or_default();
    let bookmarked = bookmarks
        .iter()
        .any(|b| rc_core::features::host_of(&b.url).as_deref() == Some(host));
    let Some(path) = file(host).filter(|_| bookmarked) else {
        return;
    };
    let saved = std::fs::create_dir_all(path.parent().expect("icons live in a folder"))
        .and_then(|()| std::fs::write(&path, pixels));
    if let Err(error) = saved {
        eprintln!("RustChrome: could not save a site icon: {error}");
    }
}

/// Ask the page for its icon once it has loaded.
pub unsafe fn fetch(this: &Object, view: id, url: &str) {
    let Some(host) = rc_core::features::host_of(url) else {
        return;
    };
    let controller = this as *const Object as id;
    let private = is_private(view);
    let done = ConcreteBlock::new(move |result: id, _: id| {
        let is_text: BOOL = if result == nil {
            NO
        } else {
            msg_send![result, isKindOfClass: class!(NSString)]
        };
        // The tab may have closed or moved on in the meantime.
        let this = &*controller;
        if is_text == NO
            || item_for_view(this, view) == nil
            || (*tab_state(this, view)).icon_host != host
        {
            return;
        }
        let data: id = msg_send![class!(NSData), alloc];
        let data: id = msg_send![data, initWithBase64EncodedString: result options: 0usize];
        if data == nil {
            return;
        }
        let bytes: *const u8 = msg_send![data, bytes];
        let length: usize = msg_send![data, length];
        if length == BYTES {
            let pixels = std::slice::from_raw_parts(bytes, length);
            if let Some(icon) = image(pixels) {
                (*tab_state(this, view)).icon = icon;
                if !private {
                    (*shell(this)).icons.insert(host.clone(), icon);
                    remember(&host, pixels);
                    chrome::refresh_favourites(this);
                }
                tab_strip::refresh(this);
            }
        }
        let _: () = msg_send![data, release];
    })
    .copy();
    let source = string(SCRIPT);
    let side: id = msg_send![class!(NSNumber), numberWithInt: SIDE as i32];
    let key = string("side");
    let arguments: id = msg_send![class!(NSDictionary), dictionaryWithObject: side forKey: key];
    let _: () = msg_send![view, callAsyncJavaScript: source arguments: arguments
        inFrame: nil inContentWorld: world() completionHandler: &*done];
    let _: () = msg_send![source, release];
    let _: () = msg_send![key, release];
}
