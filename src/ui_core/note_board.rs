use std::ops::Range;

pub(crate) const PAGE_SIZE: usize = 48;

pub(crate) fn page_range(page: &mut usize, count: usize) -> Range<usize> {
    *page = (*page).min(count.saturating_sub(1) / PAGE_SIZE);
    let start = *page * PAGE_SIZE;
    start..start.saturating_add(PAGE_SIZE).min(count)
}

pub(crate) fn preview(text: &str, limit: usize) -> String {
    let mut chars = text.chars();
    let mut result: String = chars.by_ref().take(limit).collect();
    if chars.next().is_some() {
        result.push('…');
    }
    result
}
