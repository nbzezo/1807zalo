//! What the user is told when the local data of the account is being deleted.

/// The worker deletes the data of the account that is signed in, so somebody has to be.
pub const WIPE_NEEDS_LOGIN: &str = "Phiên đăng nhập đã hết hạn. Hãy đăng nhập lại rồi xoá dữ liệu cục bộ.";
/// Told when something would write while the stored messages are being deleted.
pub const BEING_WIPED: &str = "Đang xoá dữ liệu cục bộ, vui lòng chờ.";
