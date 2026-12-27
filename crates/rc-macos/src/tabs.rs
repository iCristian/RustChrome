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
}
