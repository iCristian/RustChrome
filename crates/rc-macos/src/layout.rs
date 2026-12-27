//! Window geometry. Pure arithmetic, so it can be tested without AppKit.
//!
//! Coordinates are AppKit's: the origin is the bottom-left corner of the window,
//! and the content fills it, title bar included.

pub const TABS_HEIGHT: f64 = 40.0;
pub const TOOLBAR_HEIGHT: f64 = 44.0;
pub const FAVOURITES_HEIGHT: f64 = 30.0;
pub const STATUS_HEIGHT: f64 = 24.0;
pub const SETTINGS_WIDTH: f64 = 340.0;
/// The narrowest window.
pub const MIN_WIDTH: f64 = 640.0;

/// With the settings panel open, the find bar and password prompt must still fit.
pub fn min_width(settings_open: bool) -> f64 {
    if settings_open {
        MIN_WIDTH + 120.0
    } else {
        MIN_WIDTH
    }
}
pub const TAB_MAX_WIDTH: f64 = 240.0;
/// Room for the site icon alone.
pub const TAB_MIN_WIDTH: f64 = 44.0;
/// How far the selected tab's feet reach under its neighbours.
pub const TAB_FOOT: f64 = 8.0;

/// Which optional rows are visible.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rows {
    pub favourites: bool,
    pub status: bool,
}

/// One full-width row: distance from the bottom, and height.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Row {
    pub y: f64,
    pub height: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frames {
    pub tabs: Row,
    pub toolbar: Row,
    pub favourites: Row,
    pub page: Row,
    pub status: Row,
}

/// Stack the rows from the top down and give the page whatever remains.
/// Hidden rows get zero height.
pub fn frames(height: f64, rows: Rows) -> Frames {
    let mut top = height;
    let mut take = |visible: bool, size: f64| {
        let size = if visible { size } else { 0.0 };
        top -= size;
        Row {
            y: top,
            height: size,
        }
    };
    let tabs = take(true, TABS_HEIGHT);
    let toolbar = take(true, TOOLBAR_HEIGHT);
    let favourites = take(rows.favourites, FAVOURITES_HEIGHT);
    let bottom = if rows.status { STATUS_HEIGHT } else { 0.0 };
    Frames {
        tabs,
        toolbar,
        favourites,
        page: Row {
            y: bottom,
            height: (top - bottom).max(0.0),
        },
        status: Row {
            y: 0.0,
            height: bottom,
        },
    }
}

/// Equal widths, as in Chrome: tabs never grow past a comfortable size, and
/// shrink until only the site icon is left. After that the bar scrolls.
pub fn tab_width(available: f64, count: usize) -> f64 {
    (available / count.max(1) as f64)
        .floor()
        .clamp(TAB_MIN_WIDTH, TAB_MAX_WIDTH)
}

/// Where a dragged tab belongs, from the position of its left edge.
pub fn drop_index(left: f64, width: f64, count: usize) -> usize {
    let index = (left / width).round().max(0.0) as usize;
    index.min(count.saturating_sub(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: Rows = Rows {
        favourites: true,
        status: true,
    };

    #[test]
    fn rows_stack_without_gaps_or_overlap() {
        let f = frames(600.0, ALL);
        assert_eq!(f.tabs.y + f.tabs.height, 600.0);
        assert_eq!(f.toolbar.y + f.toolbar.height, f.tabs.y);
        assert_eq!(f.favourites.y + f.favourites.height, f.toolbar.y);
        assert_eq!(f.page.y + f.page.height, f.favourites.y);
        assert_eq!(f.status.y + f.status.height, f.page.y);
        assert_eq!(f.status.y, 0.0);
    }

    #[test]
    fn hidden_rows_leave_their_room_to_the_page() {
        let f = frames(600.0, Rows::default());
        assert_eq!(f.page.y, 0.0);
        assert_eq!(f.page.height, 600.0 - TABS_HEIGHT - TOOLBAR_HEIGHT);
    }

    #[test]
    fn page_height_never_goes_negative() {
        assert_eq!(frames(50.0, ALL).page.height, 0.0);
    }

    #[test]
    fn tabs_shrink_between_the_limits() {
        assert_eq!(tab_width(1000.0, 1), TAB_MAX_WIDTH);
        assert_eq!(tab_width(1000.0, 10), 100.0);
        assert_eq!(tab_width(1000.0, 200), TAB_MIN_WIDTH);
        assert_eq!(tab_width(1000.0, 0), TAB_MAX_WIDTH);
    }

    #[test]
    fn a_dragged_tab_moves_after_passing_half_its_neighbour() {
        assert_eq!(drop_index(49.0, 100.0, 3), 0);
        assert_eq!(drop_index(51.0, 100.0, 3), 1);
        assert_eq!(drop_index(-80.0, 100.0, 3), 0);
        assert_eq!(drop_index(900.0, 100.0, 3), 2);
    }
}
