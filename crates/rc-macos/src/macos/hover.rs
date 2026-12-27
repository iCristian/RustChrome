//! The highlight under the pointer, the same for every small button.
//!
//! AppKit's own is a box of a fixed height with small corners. It does not fit the
//! round ends of the glass that most of these buttons sit on.

use std::sync::Once;

use super::chrome::rect;
use super::*;

/// The largest highlight behind a symbol. It leaves a margin inside the toolbar's
/// glass that is the same on every side.
pub const SIZE: f64 = 26.0;

unsafe fn flag(this: &Object, name: &str) -> bool {
    *this.get_ivar::<BOOL>(name) == YES
}

/// Where the highlight goes in a button of this size, and its corner radius. A
/// symbol gets a circle in its middle, and a title gets a capsule. `corner` is for
/// a button that lies on a shape with corners of its own.
fn shape(size: NSSize, symbol: bool, corner: f64) -> (NSRect, f64) {
    let NSSize { width, height } = size;
    if corner > 0.0 {
        return (rect(0.0, 0.0, width, height), corner);
    }
    if !symbol {
        return (rect(0.0, 0.0, width, height), height / 2.0);
    }
    let side = width.min(height).min(SIZE);
    let (x, y) = ((width - side) / 2.0, (height - side) / 2.0);
    (rect(x, y, side, side), side / 2.0)
}

extern "C" fn draw(this: &Object, _: Sel, dirty: NSRect) {
    unsafe {
        let enabled: BOOL = msg_send![this, isEnabled];
        let pressed: BOOL = msg_send![this, isHighlighted];
        if enabled == YES && (flag(this, "under") || pressed == YES) {
            let colour: id = if pressed == YES {
                msg_send![class!(NSColor), tertiaryLabelColor]
            } else {
                msg_send![class!(NSColor), quaternaryLabelColor]
            };
            let _: () = msg_send![colour, setFill];
            let bounds: NSRect = msg_send![this, bounds];
            let position: usize = msg_send![this, imagePosition];
            let symbol = position == 1; // image only
            let (frame, radius) = shape(bounds.size, symbol, *this.get_ivar("corner"));
            let path: id = msg_send![class!(NSBezierPath), bezierPathWithRoundedRect: frame
                xRadius: radius yRadius: radius];
            let _: () = msg_send![path, fill];
        }
        let _: () = msg_send![super(this, class!(NSButton)), drawRect: dirty];
    }
}

unsafe fn set_under(this: &mut Object, under: BOOL) {
    this.set_ivar("under", under);
    let _: () = msg_send![this, setNeedsDisplay: YES];
}

extern "C" fn entered(this: &mut Object, _: Sel, _: id) {
    unsafe { set_under(this, YES) }
}

extern "C" fn exited(this: &mut Object, _: Sel, _: id) {
    unsafe { set_under(this, NO) }
}

pub fn button_class() -> &'static Class {
    static REGISTER: Once = Once::new();
    REGISTER.call_once(|| unsafe {
        let mut decl = ClassDecl::new("RustChromeButton", class!(NSButton))
            .expect("RustChrome button class already exists");
        decl.add_ivar::<BOOL>("under");
        decl.add_ivar::<f64>("corner");
        decl.add_method(sel!(drawRect:), draw as extern "C" fn(&Object, Sel, NSRect));
        decl.add_method(
            sel!(mouseEntered:),
            entered as extern "C" fn(&mut Object, Sel, id),
        );
        decl.add_method(
            sel!(mouseExited:),
            exited as extern "C" fn(&mut Object, Sel, id),
        );
        decl.register();
    });
    Class::get("RustChromeButton").expect("button class registration failed")
}

/// Follow the pointer over a button of `button_class`.
pub unsafe fn enable(button: id) {
    let colour: id = msg_send![class!(NSColor), labelColor];
    let _: () = msg_send![button, setContentTintColor: colour];
    let area: id = msg_send![class!(NSTrackingArea), alloc];
    let area: id = msg_send![area, initWithRect: rect(0.0, 0.0, 0.0, 0.0)
        options: 0x241usize owner: button userInfo: nil]; // enter/exit, active app, visible
    let _: () = msg_send![button, addTrackingArea: area];
    let _: () = msg_send![area, release];
}

pub unsafe fn set_corner(button: id, radius: f64) {
    (*button).set_ivar("corner", radius);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parts(size: (f64, f64), symbol: bool, corner: f64) -> (f64, f64, f64, f64, f64) {
        let (frame, radius) = shape(NSSize::new(size.0, size.1), symbol, corner);
        let NSRect { origin, size } = frame;
        (origin.x, origin.y, size.width, size.height, radius)
    }

    #[test]
    fn symbols_get_a_centred_circle() {
        assert_eq!(parts((32.0, 32.0), true, 0.0), (3.0, 3.0, 26.0, 26.0, 13.0));
        assert_eq!(parts((18.0, 18.0), true, 0.0), (0.0, 0.0, 18.0, 18.0, 9.0));
        assert_eq!(parts((40.0, 26.0), true, 0.0), (7.0, 0.0, 26.0, 26.0, 13.0));
    }

    #[test]
    fn titles_get_a_capsule_and_cards_keep_their_corners() {
        assert_eq!(
            parts((90.0, 24.0), false, 0.0),
            (0.0, 0.0, 90.0, 24.0, 12.0)
        );
        assert_eq!(
            parts((150.0, 160.0), true, 12.0),
            (0.0, 0.0, 150.0, 160.0, 12.0)
        );
    }
}
