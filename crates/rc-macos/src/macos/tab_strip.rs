//! Chrome-style tabs in the title bar. Each tab keeps one view for its whole
//! life, so hovering, dragging and assistive technology are not disturbed when a
//! page changes its title.

use super::chrome::{rect, symbol_button, text_label};
use super::*;
use crate::layout::{self, TABS_HEIGHT, TAB_FOOT};

const TOP_GAP: f64 = 6.0;
const CORNER: f64 = 9.0;
const ICON: f64 = 16.0;

unsafe fn flag(this: &Object, name: &str) -> bool {
    *this.get_ivar::<BOOL>(name) == YES
}

unsafe fn redraw(view: id) {
    let _: () = msg_send![view, setNeedsDisplay: YES];
}

unsafe fn controller(this: &Object) -> &Object {
    let controller: id = *this.get_ivar("controller");
    &*controller
}

/// The outline of the selected tab: round shoulders, and feet that flow into the
/// toolbar below.
unsafe fn outline(size: NSSize) -> id {
    let (width, top) = (size.width, size.height - TOP_GAP);
    let path: id = msg_send![class!(NSBezierPath), bezierPath];
    let to = |x: f64, y: f64| NSPoint::new(x, y);
    let _: () = msg_send![path, moveToPoint: to(0.0, 0.0)];
    let _: () = msg_send![path, appendBezierPathWithArcFromPoint: to(TAB_FOOT, 0.0)
        toPoint: to(TAB_FOOT, TAB_FOOT) radius: TAB_FOOT];
    let _: () = msg_send![path, appendBezierPathWithArcFromPoint: to(TAB_FOOT, top)
        toPoint: to(TAB_FOOT + CORNER, top) radius: CORNER];
    let _: () = msg_send![path, appendBezierPathWithArcFromPoint: to(width - TAB_FOOT, top)
        toPoint: to(width - TAB_FOOT, top - CORNER) radius: CORNER];
    let _: () = msg_send![path, appendBezierPathWithArcFromPoint: to(width - TAB_FOOT, 0.0)
        toPoint: to(width, 0.0) radius: TAB_FOOT];
    let _: () = msg_send![path, lineToPoint: to(width, 0.0)];
    let _: () = msg_send![path, closePath];
    path
}

extern "C" fn draw(this: &Object, _: Sel, _: NSRect) {
    unsafe {
        let bounds: NSRect = msg_send![this, bounds];
        let size = bounds.size;
        if flag(this, "selected") {
            let _: () = msg_send![glass::surface(), setFill];
            let _: () = msg_send![outline(size), fill];
        } else if flag(this, "hovered") {
            let colour: id = msg_send![class!(NSColor), quaternaryLabelColor];
            let _: () = msg_send![colour, setFill];
            let pill = rect(
                TAB_FOOT + 1.0,
                4.0,
                size.width - 2.0 * TAB_FOOT - 2.0,
                size.height - TOP_GAP - 4.0,
            );
            let path: id = msg_send![class!(NSBezierPath), bezierPathWithRoundedRect: pill
                xRadius: CORNER yRadius: CORNER];
            let _: () = msg_send![path, fill];
        }
        if flag(this, "separated") {
            let colour: id = msg_send![class!(NSColor), tertiaryLabelColor];
            let _: () = msg_send![colour, setFill];
            let line = rect(
                size.width - TAB_FOOT,
                11.0,
                1.0,
                size.height - TOP_GAP - 18.0,
            );
            let _: () = msg_send![class!(NSBezierPath), fillRect: line];
        }
    }
}

/// Clicks belong to the tab, except on its close button. The feet belong to the
/// neighbours they overlap.
extern "C" fn hit_test(this: &Object, _: Sel, point: NSPoint) -> id {
    unsafe {
        let parent: id = msg_send![this, superview];
        let local: NSPoint = msg_send![this, convertPoint: point fromView: parent];
        let bounds: NSRect = msg_send![this, bounds];
        let inside = local.x >= TAB_FOOT
            && local.x < bounds.size.width - TAB_FOOT
            && local.y >= 0.0
            && local.y < bounds.size.height;
        if !inside {
            return nil;
        }
        let close: id = *this.get_ivar("close");
        let hidden: BOOL = msg_send![close, isHidden];
        let frame: NSRect = msg_send![close, frame];
        let on_close = local.x >= frame.origin.x
            && local.x < frame.origin.x + frame.size.width
            && local.y >= frame.origin.y
            && local.y < frame.origin.y + frame.size.height;
        if hidden == NO && on_close {
            close
        } else {
            this as *const Object as id
        }
    }
}

extern "C" fn yes_event(_: &Object, _: Sel, _: id) -> BOOL {
    YES
}

extern "C" fn yes(_: &Object, _: Sel) -> BOOL {
    YES
}

extern "C" fn no(_: &Object, _: Sel) -> BOOL {
    NO
}

unsafe fn select(this: &Object) {
    let shell = controller(this);
    let item: id = *this.get_ivar("item");
    if tab_index(shell, item).is_some() {
        let tabs: id = *shell.get_ivar("tabs");
        let _: () = msg_send![tabs, selectTabViewItem: item];
    }
}

extern "C" fn press(this: &Object, _: Sel) -> BOOL {
    unsafe { select(this) };
    YES
}

unsafe fn pointer_x(this: &Object, event: id) -> f64 {
    let point: NSPoint = msg_send![event, locationInWindow];
    let strip: id = msg_send![this, superview];
    let point: NSPoint = msg_send![strip, convertPoint: point fromView: nil];
    point.x
}

extern "C" fn mouse_down(this: &mut Object, _: Sel, event: id) {
    unsafe {
        select(this);
        let frame: NSRect = msg_send![&*this, frame];
        let grip = pointer_x(this, event) - frame.origin.x;
        this.set_ivar("grip", grip);
        this.set_ivar("pressedAt", frame.origin.x);
    }
}

/// Follow the pointer, and let the neighbours make room. The neighbours move
/// rather than this tab, because taking the selected page out of its window
/// would interrupt it.
extern "C" fn mouse_dragged(this: &Object, _: Sel, event: id) {
    unsafe {
        let shell_object = controller(this);
        let item: id = *this.get_ivar("item");
        let Some(index) = tab_index(shell_object, item) else {
            return;
        };
        let tabs: id = *shell_object.get_ivar("tabs");
        let count: isize = msg_send![tabs, numberOfTabViewItems];
        let grip: f64 = *this.get_ivar("grip");
        let pressed: f64 = *this.get_ivar("pressedAt");
        let frame: NSRect = msg_send![this, frame];
        let width = frame.size.width - 2.0 * TAB_FOOT;
        let left = pointer_x(this, event) - grip;
        let view = this as *const Object as id;
        let dragged = (*shell(shell_object)).dragged_tab == view;
        if count < 2 || (!dragged && (left - pressed).abs() < 5.0) {
            return;
        }
        (*shell(shell_object)).dragged_tab = view;
        let left = left.clamp(0.0, width * (count - 1) as f64);
        let wanted = layout::drop_index(left, width, count as usize) as isize;
        let mut index = index;
        while index != wanted {
            let next = if wanted > index { index + 1 } else { index - 1 };
            let neighbour: id = msg_send![tabs, tabViewItemAtIndex: next];
            let _: id = msg_send![neighbour, retain];
            let _: () = msg_send![tabs, removeTabViewItem: neighbour];
            let _: () = msg_send![tabs, insertTabViewItem: neighbour atIndex: index];
            let _: () = msg_send![neighbour, release];
            index = next;
        }
        refresh(shell_object);
        let _: () = msg_send![this, setFrameOrigin: NSPoint::new(left, 0.0)];
    }
}

extern "C" fn mouse_up(this: &Object, _: Sel, _: id) {
    unsafe {
        let controller = controller(this);
        if (*shell(controller)).dragged_tab != nil {
            (*shell(controller)).dragged_tab = nil;
            refresh(controller);
        }
    }
}

/// The middle button closes a tab.
extern "C" fn other_mouse_up(this: &Object, _: Sel, event: id) {
    unsafe {
        let button: isize = msg_send![event, buttonNumber];
        if button == 2 {
            let view = this as *const Object as id;
            let _: id = msg_send![view, retain];
            let _: id = msg_send![view, autorelease];
            close_tab_item(controller(this), *this.get_ivar("item"));
        }
    }
}

unsafe fn set_hover(this: &mut Object, hovered: BOOL) {
    this.set_ivar("hovered", hovered);
    arrange(this);
    redraw(this);
}

extern "C" fn mouse_entered(this: &mut Object, _: Sel, _: id) {
    unsafe { set_hover(this, YES) }
}

extern "C" fn mouse_exited(this: &mut Object, _: Sel, _: id) {
    unsafe { set_hover(this, NO) }
}

extern "C" fn close_clicked(this: &Object, _: Sel, _: id) {
    unsafe {
        // Closing releases this view, and AppKit is still using it.
        let view = this as *const Object as id;
        let _: id = msg_send![view, retain];
        let _: id = msg_send![view, autorelease];
        close_tab_item(controller(this), *this.get_ivar("item"));
    }
}

fn tab_class() -> &'static Class {
    static REGISTER: Once = Once::new();
    REGISTER.call_once(|| unsafe {
        // A control: in the title bar of a window that is not in front, AppKit does
        // not pass the first click to a plain view.
        let mut decl = ClassDecl::new("RustChromeTab", class!(NSControl))
            .expect("RustChrome tab class already exists");
        for name in ["controller", "item", "icon", "label", "close"] {
            decl.add_ivar::<id>(name);
        }
        for name in ["selected", "hovered", "separated"] {
            decl.add_ivar::<BOOL>(name);
        }
        decl.add_ivar::<f64>("grip");
        decl.add_ivar::<f64>("pressedAt");
        decl.add_method(sel!(drawRect:), draw as extern "C" fn(&Object, Sel, NSRect));
        decl.add_method(
            sel!(hitTest:),
            hit_test as extern "C" fn(&Object, Sel, NSPoint) -> id,
        );
        decl.add_method(
            sel!(acceptsFirstMouse:),
            yes_event as extern "C" fn(&Object, Sel, id) -> BOOL,
        );
        decl.add_method(
            sel!(isAccessibilityElement),
            yes as extern "C" fn(&Object, Sel) -> BOOL,
        );
        decl.add_method(
            sel!(accessibilityPerformPress),
            press as extern "C" fn(&Object, Sel) -> BOOL,
        );
        decl.add_method(
            sel!(mouseDownCanMoveWindow),
            no as extern "C" fn(&Object, Sel) -> BOOL,
        );
        decl.add_method(
            sel!(mouseDown:),
            mouse_down as extern "C" fn(&mut Object, Sel, id),
        );
        decl.add_method(
            sel!(mouseEntered:),
            mouse_entered as extern "C" fn(&mut Object, Sel, id),
        );
        decl.add_method(
            sel!(mouseExited:),
            mouse_exited as extern "C" fn(&mut Object, Sel, id),
        );
        for (selector, function) in [
            (
                sel!(mouseDragged:),
                mouse_dragged as extern "C" fn(&Object, Sel, id),
            ),
            (sel!(mouseUp:), mouse_up),
            (sel!(otherMouseUp:), other_mouse_up),
            (sel!(closeClicked:), close_clicked),
        ] {
            decl.add_method(selector, function);
        }
        decl.register();
    });
    Class::get("RustChromeTab").expect("tab class registration failed")
}

/// Create the view for a new tab. The caller owns it.
pub unsafe fn new_tab_view(controller: id, item: id) -> id {
    let view: id = msg_send![tab_class(), alloc];
    let view: id = msg_send![view, initWithFrame: rect(0.0, 0.0, 200.0, TABS_HEIGHT)];
    (*view).set_ivar("controller", controller);
    (*view).set_ivar("item", item);
    let icon: id = msg_send![class!(NSImageView), new];
    let _: () = msg_send![icon, setAccessibilityElement: NO];
    let label = text_label("", 12.0);
    let cell: id = msg_send![label, cell];
    let _: () = msg_send![cell, setLineBreakMode: 4usize];
    let _: () = msg_send![label, setAccessibilityElement: NO];
    let close = symbol_button(
        rect(0.0, 0.0, 18.0, 18.0),
        "xmark",
        "Close Tab",
        view,
        sel!(closeClicked:),
    );
    let small: id = msg_send![class!(NSImageSymbolConfiguration),
        configurationWithPointSize: 9.0f64 weight: 0.23f64];
    let _: () = msg_send![close, setSymbolConfiguration: small];
    for child in [icon, label, close] {
        let _: () = msg_send![view, addSubview: child];
    }
    let _: () = msg_send![icon, release];
    (*view).set_ivar("icon", icon);
    (*view).set_ivar("label", label);
    (*view).set_ivar("close", close);
    let area: id = msg_send![class!(NSTrackingArea), alloc];
    let area: id = msg_send![area, initWithRect: rect(0.0, 0.0, 0.0, 0.0)
        options: 0x241usize owner: view userInfo: nil]; // enter/exit, active app, visible
    let _: () = msg_send![view, addTrackingArea: area];
    let _: () = msg_send![area, release];
    let role = string("AXRadioButton");
    let _: () = msg_send![view, setAccessibilityRole: role];
    let _: () = msg_send![role, release];
    view
}

/// Place the icon, title and close button for the tab's current width.
unsafe fn arrange(this: &Object) {
    let bounds: NSRect = msg_send![this, bounds];
    let width = bounds.size.width - 2.0 * TAB_FOOT;
    let narrow = width < 80.0;
    let selected = flag(this, "selected");
    let closable = selected || (flag(this, "hovered") && !narrow) || width >= 110.0;
    let icon: id = *this.get_ivar("icon");
    let label: id = *this.get_ivar("label");
    let close: id = *this.get_ivar("close");
    let middle = (TABS_HEIGHT - TOP_GAP) / 2.0 + 1.0;
    let left = TAB_FOOT;
    let _: () = msg_send![close, setHidden: if closable { NO } else { YES }];
    let _: () = msg_send![label, setHidden: if narrow { YES } else { NO }];
    // A narrow selected tab has room for one thing, and closing matters more.
    let _: () = msg_send![icon, setHidden: if narrow && selected { YES } else { NO }];
    if narrow {
        let x = left + ((width - ICON) / 2.0).round();
        let _: () = msg_send![icon, setFrame: rect(x, middle - 8.0, ICON, ICON)];
        let _: () = msg_send![close, setFrame: rect(x - 1.0, middle - 9.0, 18.0, 18.0)];
        return;
    }
    let _: () = msg_send![icon, setFrame: rect(left + 10.0, middle - 8.0, ICON, ICON)];
    let end = left + width - 8.0 - if closable { 20.0 } else { 0.0 };
    let start = left + 10.0 + ICON + 8.0;
    let _: () = msg_send![label, setFrame: rect(start, middle - 8.0, (end - start).max(0.0), 16.0)];
    let _: () = msg_send![close, setFrame: rect(left + width - 26.0, middle - 9.0, 18.0, 18.0)];
}

unsafe fn set_flag(view: id, name: &str, value: bool) {
    (*view).set_ivar(name, if value { YES } else { NO });
}

/// Bring every tab view in line with the tab list.
pub unsafe fn refresh(this: &Object) {
    let bar: id = *this.get_ivar("tabBar");
    let scroll: id = *this.get_ivar("tabScroll");
    let strip: id = *this.get_ivar("tabStrip");
    let plus: id = *this.get_ivar("newTabButton");
    let tabs: id = *this.get_ivar("tabs");
    let bounds: NSRect = msg_send![bar, bounds];
    // Leave room for the window's buttons, which full screen hides.
    let start = if (*shell(this)).full_screen {
        8.0
    } else {
        78.0
    };
    let search: id = *this.get_ivar("tabSearchButton");
    let _: () = msg_send![search, setFrame: rect(start, 5.0, 26.0, 26.0)];
    let start = start + 28.0;
    let room = bounds.size.width - start - 2.0 * TAB_FOOT - 40.0;
    let count: isize = msg_send![tabs, numberOfTabViewItems];
    let width = layout::tab_width(room, count as usize);
    let total = width * count as f64 + 2.0 * TAB_FOOT;
    let shown = total.min(room + 2.0 * TAB_FOOT).max(0.0);
    let _: () = msg_send![scroll, setFrame: rect(start, 0.0, shown, TABS_HEIGHT)];
    let _: () = msg_send![strip, setFrameSize: NSSize::new(total, TABS_HEIGHT)];
    let _: () = msg_send![plus, setFrame: rect(start + shown + 2.0, 5.0, 26.0, 26.0)];

    let selected: id = msg_send![tabs, selectedTabViewItem];
    let selected = tab_index(this, selected).unwrap_or(-1);
    for index in 0..count {
        let item: id = msg_send![tabs, tabViewItemAtIndex: index];
        let page: id = msg_send![item, view];
        let view = (*tab_state(this, page)).tab;
        if view == nil {
            continue;
        }
        if (*shell(this)).dragged_tab != view {
            let _: () = msg_send![view, setFrame:
                rect(index as f64 * width, 0.0, width + 2.0 * TAB_FOOT, TABS_HEIGHT)];
        }
        set_flag(view, "selected", index == selected);
        // Lines only between two resting tabs, as in Chrome.
        set_flag(
            view,
            "separated",
            index != selected && index + 1 != selected && index + 1 < count,
        );
        let title: id = msg_send![item, label];
        let label: id = *(*view).get_ivar("label");
        let _: () = msg_send![label, setStringValue: title];
        let colour: id = if index == selected {
            msg_send![class!(NSColor), labelColor]
        } else {
            msg_send![class!(NSColor), secondaryLabelColor]
        };
        let _: () = msg_send![label, setTextColor: colour];
        let _: () = msg_send![view, setToolTip: title];
        let _: () = msg_send![view, setAccessibilityLabel: title];
        let value: id = msg_send![class!(NSNumber), numberWithBool:
            if index == selected { YES } else { NO }];
        let _: () = msg_send![view, setAccessibilityValue: value];
        let close: id = *(*view).get_ivar("close");
        let name = string(&format!("Close tab: {}", text(title).unwrap_or_default()));
        let _: () = msg_send![close, setAccessibilityLabel: name];
        let _: () = msg_send![name, release];
        let icon: id = *(*view).get_ivar("icon");
        let _: () = msg_send![icon, setImage: favicons::for_tab(this, page)];
        arrange(&*view);
        redraw(view);
    }
    // Not on every refresh: a page that changes its title must not undo scrolling.
    let place = (selected, count, room);
    if selected >= 0 && (*shell(this)).dragged_tab == nil && (*shell(this)).scrolled_to != place {
        (*shell(this)).scrolled_to = place;
        let _: BOOL = msg_send![strip, scrollRectToVisible:
            rect(selected as f64 * width, 0.0, width + 2.0 * TAB_FOOT, TABS_HEIGHT)];
    }
}

/// Empty space in the tab bar moves the window; a double click zooms it.
extern "C" fn bar_mouse_down(this: &Object, _: Sel, event: id) {
    unsafe {
        let window: id = msg_send![this, window];
        let clicks: isize = msg_send![event, clickCount];
        if clicks == 2 {
            let _: () = msg_send![window, performZoom: nil];
        } else {
            let _: () = msg_send![window, performWindowDragWithEvent: event];
        }
    }
}

fn bar_class() -> &'static Class {
    static REGISTER: Once = Once::new();
    REGISTER.call_once(|| unsafe {
        let mut decl = ClassDecl::new("RustChromeTabBar", class!(NSView))
            .expect("RustChrome tab bar class already exists");
        decl.add_method(
            sel!(mouseDown:),
            bar_mouse_down as extern "C" fn(&Object, Sel, id),
        );
        decl.add_method(
            sel!(mouseDownCanMoveWindow),
            no as extern "C" fn(&Object, Sel) -> BOOL,
        );
        decl.register();
    });
    Class::get("RustChromeTabBar").expect("tab bar class registration failed")
}

pub unsafe fn install(content: id, controller: id, width: f64) {
    let bar: id = msg_send![bar_class(), alloc];
    let bar: id = msg_send![bar, initWithFrame: rect(0.0, 0.0, width, TABS_HEIGHT)];
    let _: () = msg_send![content, addSubview: bar];
    let _: () = msg_send![bar, release];
    let scroll: id = msg_send![class!(NSScrollView), alloc];
    let scroll: id = msg_send![scroll, initWithFrame: rect(0.0, 0.0, width, TABS_HEIGHT)];
    let _: () = msg_send![scroll, setDrawsBackground: NO];
    // The bar lies in the title bar, which AppKit would otherwise pad.
    let _: () = msg_send![scroll, setAutomaticallyAdjustsContentInsets: NO];
    let _: () = msg_send![scroll, setVerticalScrollElasticity: 1isize]; // none
    let strip: id = msg_send![class!(NSView), alloc];
    let strip: id = msg_send![strip, initWithFrame: rect(0.0, 0.0, width, TABS_HEIGHT)];
    let _: () = msg_send![scroll, setDocumentView: strip];
    let _: () = msg_send![strip, release];
    let _: () = msg_send![bar, addSubview: scroll];
    let _: () = msg_send![scroll, release];
    let search = symbol_button(
        rect(0.0, 0.0, 26.0, 26.0),
        "chevron.down",
        "Search Tabs",
        controller,
        sel!(showTabList:),
    );
    let plus = symbol_button(
        rect(0.0, 0.0, 26.0, 26.0),
        "plus",
        "New Tab",
        controller,
        sel!(newTab:),
    );
    for button in [search, plus] {
        chrome::hover_style(button);
        let _: () = msg_send![bar, addSubview: button];
    }
    (*controller).set_ivar("tabBar", bar);
    (*controller).set_ivar("tabScroll", scroll);
    (*controller).set_ivar("tabStrip", strip);
    (*controller).set_ivar("tabSearchButton", search);
    (*controller).set_ivar("newTabButton", plus);
}

/// The chevron lists every open tab by title.
pub extern "C" fn show_tab_list(this: &Object, _: Sel, sender: id) {
    unsafe {
        let menu: id = msg_send![class!(NSMenu), new];
        let tabs: id = *this.get_ivar("tabs");
        let count: isize = msg_send![tabs, numberOfTabViewItems];
        let selected: id = msg_send![tabs, selectedTabViewItem];
        for index in 0..count {
            let item: id = msg_send![tabs, tabViewItemAtIndex: index];
            let page: id = msg_send![item, view];
            let title: id = msg_send![item, label];
            let title: String = text(title).unwrap_or_default().chars().take(80).collect();
            let entry = chrome::menu_item(
                menu,
                &title,
                "",
                0,
                sel!(selectListedTab:),
                this as *const Object as id,
            );
            let _: () = msg_send![entry, setTag: index];
            let _: () = msg_send![entry, setImage: favicons::for_tab(this, page)];
            let _: () = msg_send![entry, setState: isize::from(item == selected)];
        }
        let _: BOOL = msg_send![menu, popUpMenuPositioningItem: nil
            atLocation: NSPoint::new(0.0, -4.0) inView: sender];
        let _: () = msg_send![menu, release];
    }
}

pub extern "C" fn select_listed_tab(this: &Object, _: Sel, sender: id) {
    unsafe {
        let tabs: id = *this.get_ivar("tabs");
        let index: isize = msg_send![sender, tag];
        let count: isize = msg_send![tabs, numberOfTabViewItems];
        if (0..count).contains(&index) {
            let _: () = msg_send![tabs, selectTabViewItemAtIndex: index];
        }
    }
}
