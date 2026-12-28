//! The imported address book of the shown account, as the window holds it.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use crate::app_core::worker;
use crate::chat::{FriendshipStatus, PhoneLookupResult, Thread};
use crate::contact_book::{AddressBook, BookEntry, BookSource, PhoneBookEvent};
use crate::contact_import::display_phone;

pub const READING: &str = "Đang đọc danh bạ…";
pub const UNREADABLE: &str = "Không đọc được danh bạ đã nhập.";
pub const EMPTY: &str = "Chưa nhập liên hệ nào.";
pub const NO_MATCH: &str = "Không có liên hệ nào khớp tìm kiếm.";
pub const ASK_CLEAR: &str = "Xóa mọi tên và số đã nhập khỏi máy này?";
const NOT_SAVED: &str = "Chưa lưu được thay đổi của danh bạ, hãy thử lại";

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Load {
    #[default]
    Missing,
    Loading,
    Loaded,
    Failed,
}

/// What the user is told about the address book.
#[derive(Debug, PartialEq, Eq)]
pub enum Told {
    News(String),
    Error(String),
}

/// Address book of the account, and what is being done with it.
#[derive(Default)]
pub struct PhoneBook {
    pub load: Load,
    pub book: AddressBook,
    /// Set to stop the import that is running.
    importing: Option<(BookSource, Arc<AtomicBool>)>,
    /// The user is asked whether to delete it.
    pub confirm_clear: bool,
}

impl PhoneBook {
    pub fn importing(&self) -> Option<BookSource> {
        self.importing.as_ref().map(|(source, _)| *source)
    }

    /// Start one import at a time. Returns what stops it, for the worker.
    pub fn start_import(&mut self, source: BookSource) -> Option<Arc<AtomicBool>> {
        if self.importing.is_some() {
            return None;
        }
        let cancelled = Arc::new(AtomicBool::new(false));
        self.importing = Some((source, cancelled.clone()));
        Some(cancelled)
    }

    pub fn cancel_import(&self) {
        if let Some((_, cancelled)) = &self.importing {
            cancelled.store(true, Ordering::SeqCst);
        }
    }

    /// Take in what the store or the worker answered.
    pub fn take(&mut self, event: PhoneBookEvent) -> Option<Told> {
        match event {
            PhoneBookEvent::Loaded(Ok(book)) => {
                self.book = book;
                self.load = Load::Loaded;
                None
            }
            PhoneBookEvent::Loaded(Err(_)) if self.load == Load::Loaded => Some(Told::Error(NOT_SAVED.to_owned())),
            PhoneBookEvent::Loaded(Err(_)) => {
                self.load = Load::Failed;
                None
            }
            PhoneBookEvent::Imported(result) => {
                self.importing = None;
                match result {
                    Ok(done) => done.map(|done| Told::News(done.toast())),
                    Err(error) => Some(Told::Error(error)),
                }
            }
        }
    }

    /// The line shown in the place of the rows, if there are none for `typed`.
    pub fn note(&self, rows: usize) -> Option<&'static str> {
        match self.load {
            Load::Missing | Load::Loading => Some(READING),
            Load::Failed => Some(UNREADABLE),
            Load::Loaded if self.book.entries().is_empty() => Some(EMPTY),
            Load::Loaded => (rows == 0).then_some(NO_MATCH),
        }
    }

    /// Main and secondary name of a conversation. Groups are never in an address book.
    pub fn names(&self, thread: &Thread, prefer_book: bool) -> (String, Option<String>) {
        if thread.is_group {
            return (thread.name.clone(), None);
        }
        self.book.names((&thread.id, &thread.name), thread.presentation.contact_name, prefer_book)
    }
}

/// Have the worker look at the queue of numbers again, after a change here.
pub fn wake_queue() {
    worker::wake_phone_book_queue();
}

/// The account behind `entry`, as if its number had just been looked up.
pub fn profile_of(entry: &BookEntry, friendship: FriendshipStatus) -> PhoneLookupResult {
    let phone = display_phone(&entry.phone);
    let name = [&entry.zalo_name, &entry.name].into_iter().find(|name| !name.is_empty());
    PhoneLookupResult {
        user_id: entry.user_id.clone(),
        display_name: name.unwrap_or(&phone).clone(),
        zalo_name: entry.zalo_name.clone(),
        avatar: entry.avatar.clone(),
        phone,
        friendship,
        ..Default::default()
    }
}

/// Text of the button that asks a person to be friends, and whether it does anything.
pub fn befriend_label(friendship: FriendshipStatus) -> (&'static str, bool) {
    match friendship {
        FriendshipStatus::OutgoingPending => ("Đã gửi lời mời", false),
        FriendshipStatus::IncomingPending => ("Đồng ý kết bạn", true),
        _ => ("Kết bạn", true),
    }
}
