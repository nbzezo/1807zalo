/// Cloud stays reachable from navigation and search, without a duplicate inbox row.
pub fn show_in_middle_list(thread_id: &str, send2me_id: &str, searching: bool) -> bool {
    searching || send2me_id.is_empty() || thread_id != send2me_id
}
