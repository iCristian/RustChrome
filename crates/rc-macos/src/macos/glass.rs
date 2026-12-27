//! Translucent materials. macOS 26 and later get Liquid Glass; older systems get
//! the frosted material they had. Both turn opaque by themselves when the user
//! asks for reduced transparency.

use super::*;

/// The window's backdrop: the desktop shows through, blurred.
pub unsafe fn backdrop(frame: NSRect) -> id {
    let view: id = msg_send![class!(NSVisualEffectView), alloc];
    let view: id = msg_send![view, initWithFrame: frame];
    let _: () = msg_send![view, setMaterial: 7isize]; // sidebar
    let _: () = msg_send![view, setBlendingMode: 0isize]; // behind the window
    let _: () = msg_send![view, setAutoresizingMask: 18usize]; // width and height
    msg_send![view, autorelease]
}

/// Shared by the selected tab and the toolbar, so that they read as one piece.
pub unsafe fn surface() -> id {
    adaptive((1.0, 0.62), (1.0, 0.13))
}

/// A grey that follows the theme, given as (brightness, opacity).
unsafe fn adaptive(light: (f64, f64), dark: (f64, f64)) -> id {
    let provider = ConcreteBlock::new(move |appearance: id| -> id {
        let name: id = msg_send![appearance, name];
        let is_dark = text(name).is_some_and(|name| name.contains("Dark"));
        let (grey, alpha) = if is_dark { dark } else { light };
        msg_send![class!(NSColor), colorWithSRGBRed: grey green: grey blue: grey alpha: alpha]
    })
    .copy();
    msg_send![class!(NSColor), colorWithName: nil dynamicProvider: &*provider]
}

/// Put `content` on a rounded sheet of glass. Returns the sheet. Text over a web
/// page needs a tint behind it, because the page can have any colour.
pub unsafe fn sheet(content: id, radius: f64, over_page: bool) -> id {
    let bounds: NSRect = msg_send![content, frame];
    let _: () = msg_send![content, setAutoresizingMask: 18usize];
    if let Some(glass) = Class::get("NSGlassEffectView") {
        let view: id = msg_send![glass, alloc];
        let view: id = msg_send![view, initWithFrame: bounds];
        let _: () = msg_send![view, setCornerRadius: radius];
        let _: () = msg_send![view, setContentView: content];
        if over_page {
            let _: () = msg_send![view, setTintColor: adaptive((0.96, 0.7), (0.13, 0.7))];
        }
        return msg_send![view, autorelease];
    }
    let view: id = msg_send![class!(NSVisualEffectView), alloc];
    let view: id = msg_send![view, initWithFrame: bounds];
    let _: () = msg_send![view, setMaterial: 6isize]; // popover
    let _: () = msg_send![view, setBlendingMode: 1isize]; // within the window
    let _: () = msg_send![view, setWantsLayer: YES];
    let layer: id = msg_send![view, layer];
    let _: () = msg_send![layer, setCornerRadius: radius];
    let _: () = msg_send![layer, setMasksToBounds: YES];
    let _: () = msg_send![content, setFrameOrigin: NSPoint::new(0.0, 0.0)];
    let _: () = msg_send![view, addSubview: content];
    msg_send![view, autorelease]
}
