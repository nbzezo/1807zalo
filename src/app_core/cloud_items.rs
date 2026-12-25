//! Items of the "Kho" library as they travel from the store writer to the interface.

use crate::cloud_library::{FolderState, ItemRef};

/// Which chip an item belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemKind {
    Media,
    File,
    Link,
    Text,
}

/// What "Mở" does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OpenTarget {
    Photo { thumb: String, full: String },
    Video { url: String },
    File { url: String, name: String },
    Url(String),
    /// Nothing to open outside the conversation: show the message.
    Message,
}

/// Mark on the 44 px tile when there is no picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tile {
    Photo,
    Video,
    Voice,
    Word,
    Excel,
    PowerPoint,
    Pdf,
    Archive,
    OtherFile,
    Link,
    Text,
}

/// One row of the library.
#[derive(Clone, Debug)]
pub struct CloudItem {
    pub item: ItemRef,
    /// Id the conversation shows the message under.
    pub message_id: String,
    pub ts: i64,
    pub time: String,
    pub sender: String,
    pub kind: ItemKind,
    pub tile: Tile,
    pub title: String,
    /// Domain, or the type and size.
    pub source: String,
    pub open: OpenTarget,
    pub thumb: Option<String>,
    pub(crate) search_text: String,
    pub(crate) sort_key: String,
}

/// What came back from the store writer for the library.
pub enum CloudLibraryEvent {
    Loaded(Result<(Vec<CloudItem>, FolderState), String>),
    /// A folder change with the text of its toast.
    Changed { result: Result<(FolderState, String), String> },
}
