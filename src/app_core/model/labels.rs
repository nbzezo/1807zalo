//! Labels shared by conversations, notes, tasks and folders: the window that manages them and the
//! changes it asks for.

use std::collections::HashMap;

use anyhow::Result;

use crate::app_core::settings::AppSettings;
use crate::labels::{Label, LabelSet, LabelTarget, Labels, DEFAULT_LABELS};

pub const TITLE: &str = "Quản lý phân loại";
pub const ABOUT: &str = "Dùng chung cho hội thoại, Ghi chú và Công việc. Kéo tay nắm ở đầu dòng để sắp xếp.";
pub const NONE_YET: &str = "Chưa có phân loại nào.";
pub const NAME: &str = "Tên phân loại";
pub const ADD: &str = "Thêm phân loại";

/// One change of the labels of an account.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LabelChange {
    Create {
        name: String,
        color: [u8; 3],
    },
    Edit {
        id: i64,
        name: String,
        color: [u8; 3],
    },
    Delete(i64),
    /// Every label, in the new order.
    Reorder(Vec<i64>),
    /// Attach a label to something, or take it off.
    Link {
        target: LabelTarget,
        id: String,
        label: i64,
        on: bool,
    },
    /// Take all labels off something.
    Unlink {
        target: LabelTarget,
        id: String,
    },
}

impl LabelChange {
    /// # Errors
    /// Returns why the change is refused, in words for the user, or the error of the store.
    pub fn run(&self, labels: &Labels<'_>) -> Result<()> {
        match self {
            Self::Create { name, color } => labels.create(name, *color).map(drop),
            Self::Edit { id, name, color } => labels.edit(*id, name, *color),
            Self::Delete(id) => labels.delete(*id),
            Self::Reorder(ids) => labels.reorder(ids),
            Self::Link { target, id, label, on } => labels.set_link(*target, id, *label, *on),
            Self::Unlink { target, id } => labels.clear_links(*target, id),
        }
    }

    /// Whether the manager asked for it, which does one thing after the other.
    pub fn is_managing(&self) -> bool {
        !matches!(self, Self::Link { .. } | Self::Unlink { .. })
    }
}

/// The labels as stored now, with how many things carry each.
#[derive(Debug, Default)]
pub struct StoredLabels {
    pub set: LabelSet,
    pub usage: HashMap<i64, usize>,
}

impl StoredLabels {
    /// # Errors
    /// Returns the error of the store.
    pub fn read(labels: &Labels<'_>) -> Result<Self> {
        let set = LabelSet {
            catalog: labels.list()?,
            threads: labels.links(LabelTarget::Thread)?,
            folders: labels.links(LabelTarget::Folder)?,
        };
        Ok(Self { set, usage: labels.usage()? })
    }
}

/// What a frontend asks of the store.
#[derive(Clone, Debug)]
pub enum LabelAsk {
    /// Read the labels of an account for the first time, taking over those of older versions.
    Load(Box<AppSettings>),
    Read,
    Change(LabelChange),
}

impl LabelAsk {
    /// # Errors
    /// Returns why it did not work.
    pub fn run(&self, store: &crate::store::MessageStore, account: &str) -> Result<StoredLabels> {
        let labels = Labels::new(&store.conn, account)?;
        match self {
            Self::Load(settings) => drop(LabelSet::load(&store.conn, account, settings)?),
            Self::Read => {}
            Self::Change(change) => change.run(&labels)?,
        }
        StoredLabels::read(&labels)
    }

    /// Run it after the writes queued before. `reply` is called once, on another thread.
    pub fn submit(self, account: String, reply: impl FnOnce(Result<StoredLabels, String>) + Send + 'static) {
        let db = crate::store::db_path_for_account(&account);
        let work = move |store: &mut crate::store::MessageStore| self.run(store, &account);
        crate::store_jobs::shared()
            .submit_with_reply(db, "labels", work, move |result| reply(result.map_err(|error| error.to_string())));
    }
}

pub fn load_failed(error: &str) -> String {
    format!("Không thể tải phân loại: {error}")
}

pub fn save_failed(error: &str) -> String {
    format!("Không thể lưu phân loại: {error}")
}

/// Forget labels that no longer exist among picked ones.
pub fn keep_known(picked: &mut Vec<i64>, catalog: &[Label]) {
    picked.retain(|id| catalog.iter().any(|label| label.id == *id));
}

/// Color offered for a new label when there are `count`.
pub fn next_color(count: usize) -> [u8; 3] {
    DEFAULT_LABELS[count % DEFAULT_LABELS.len()].1
}

/// The change that puts the label `id` at the place `to`; `None` when it is there already.
pub fn moved(catalog: &[Label], id: i64, to: usize) -> Option<LabelChange> {
    let from = catalog.iter().position(|label| label.id == id)?;
    if from == to || to >= catalog.len() {
        return None;
    }
    let mut order: Vec<_> = catalog.iter().map(|label| label.id).collect();
    order.remove(from);
    order.insert(to, id);
    Some(LabelChange::Reorder(order))
}

/// The change of a click on `picked` in the menu of a conversation that carries `own`; `None` takes
/// every label off.
pub fn picked_for_thread(thread: &str, own: &[i64], picked: Option<i64>) -> LabelChange {
    let (target, id) = (LabelTarget::Thread, thread.to_owned());
    match picked {
        Some(label) => LabelChange::Link { target, id, label, on: !own.contains(&label) },
        None => LabelChange::Unlink { target, id },
    }
}

/// The row being typed in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LabelRow {
    New,
    Of(i64),
}

/// State of the window that manages labels.
#[derive(Debug, Default)]
pub struct LabelManager {
    row: Option<LabelRow>,
    pub name: String,
    pub color: [u8; 3],
    /// Things per label, as last read.
    pub usage: HashMap<i64, usize>,
    /// Why the last change was not saved, or the labels not read.
    pub error: String,
    /// The label whose deletion is asked about.
    deleting: Option<i64>,
}

impl LabelManager {
    /// Open the row of a new label, one of `count` so far.
    pub fn add(&mut self, count: usize) {
        self.row = Some(LabelRow::New);
        self.name.clear();
        self.color = next_color(count);
        self.error.clear();
    }

    pub fn edit(&mut self, label: &Label) {
        self.row = Some(LabelRow::Of(label.id));
        self.name.clone_from(&label.name);
        self.color = label.color;
        self.error.clear();
    }

    /// Close the row without saving it.
    pub fn cancel(&mut self) {
        self.close_row();
        self.error.clear();
    }

    fn close_row(&mut self) {
        self.row = None;
        self.name.clear();
    }

    /// The row being typed in.
    pub fn row(&self) -> Option<LabelRow> {
        self.row
    }

    pub fn is_ready(&self) -> bool {
        !self.name.trim().is_empty()
    }

    pub fn save_text(&self) -> &'static str {
        if self.row == Some(LabelRow::New) {
            "Thêm"
        } else {
            "Lưu"
        }
    }

    /// The change typed in; `None` while it has no name.
    pub fn typed(&self) -> Option<LabelChange> {
        let (name, color) = (self.name.clone(), self.color);
        match self.row.filter(|_| self.is_ready())? {
            LabelRow::New => Some(LabelChange::Create { name, color }),
            LabelRow::Of(id) => Some(LabelChange::Edit { id, name, color }),
        }
    }

    pub fn count(&self, id: i64) -> usize {
        self.usage.get(&id).copied().unwrap_or(0)
    }

    pub fn ask_to_delete(&mut self, id: i64) {
        self.deleting = Some(id);
    }

    /// The label whose deletion is asked about.
    pub fn deleting(&self) -> Option<i64> {
        self.deleting
    }

    /// Keep the label. Returns whether its deletion was asked about.
    pub fn keep(&mut self) -> bool {
        self.deleting.take().is_some()
    }

    /// Title and text of the question about the label being deleted.
    pub fn question(&self, catalog: &[Label]) -> Option<(String, String)> {
        let id = self.deleting?;
        let name = catalog.iter().find(|label| label.id == id).map_or("", |label| label.name.as_str());
        let about = match self.count(id) {
            0 => "Nhãn này chưa gắn vào mục nào. Nội dung và nhãn khác không bị ảnh hưởng.".to_owned(),
            count => format!("Nhãn này sẽ được gỡ khỏi {count} mục trong hội thoại, Ghi chú, Công việc và bộ lọc thư mục. Nội dung và nhãn khác được giữ lại."),
        };
        Some((format!("Xóa phân loại “{name}”?"), about))
    }

    /// `change` is stored.
    pub fn saved(&mut self, change: &LabelChange) {
        self.error.clear();
        match change {
            LabelChange::Create { .. } if self.row == Some(LabelRow::New) => self.close_row(),
            LabelChange::Edit { id, .. } if self.row == Some(LabelRow::Of(*id)) => self.close_row(),
            LabelChange::Delete(id) => {
                self.deleting = self.deleting.filter(|asked| asked != id);
                if self.row == Some(LabelRow::Of(*id)) {
                    self.close_row();
                }
            }
            _ => {}
        }
    }
}
