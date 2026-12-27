pub fn adjacent(selected: usize, count: usize, forward: bool) -> Option<usize> {
    if count == 0 || selected >= count {
        return None;
    }
    Some(if forward {
        (selected + 1) % count
    } else {
        (selected + count - 1) % count
    })
}

/// The tab for Cmd+1 to Cmd+9. As in Chrome and Safari, 9 means the last tab.
pub fn numbered(number: usize, count: usize) -> Option<usize> {
    match number {
        9 => count.checked_sub(1),
        1..=8 if number <= count => Some(number - 1),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cycles_between_tabs_and_wraps() {
        assert_eq!(adjacent(0, 3, true), Some(1));
        assert_eq!(adjacent(2, 3, true), Some(0));
        assert_eq!(adjacent(0, 3, false), Some(2));
        assert_eq!(adjacent(0, 1, false), Some(0));
    }

    #[test]
    fn rejects_empty_or_invalid_selection() {
        assert_eq!(adjacent(0, 0, true), None);
        assert_eq!(adjacent(2, 2, false), None);
    }

    #[test]
    fn number_shortcuts_pick_a_tab_and_nine_is_the_last() {
        assert_eq!(numbered(1, 3), Some(0));
        assert_eq!(numbered(4, 3), None);
        assert_eq!(numbered(9, 3), Some(2));
        assert_eq!(numbered(9, 0), None);
        assert_eq!(numbered(0, 3), None);
    }
}
