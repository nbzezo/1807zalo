//! Documents opened with Google Docs, Sheets and Slides as their cards show them: the menu beside
//! "Mở", the questions before a copy goes up and the line below the buttons. The work itself lives
//! in [`crate::app_core::google_copies`].

use std::collections::HashMap;
use std::sync::Arc;

use super::downloads::Told;
use super::drive_files::{Reporter, Tone};
use super::videos::Transfer;
use crate::app_core::drive_files::{in_background, DriveFilesEvent};
use crate::app_core::google_copies::{trash_copy, GoogleEvent};
use crate::drive_backup::RECONNECT;
use crate::google_copy::{self, Editor, GoogleCopy};
use crate::ui_core::lucide;

pub const CHOOSE: &str = "Chọn cách mở";
pub const OPEN_HERE: &str = "Mở bằng ứng dụng trên máy";
pub const OPEN_HERE_ABOUT: &str = "Như khi bấm Mở";
pub const NO_QUESTION: &str = "Không hỏi lại";
pub const SIGN_IN: &str = "Hãy đăng nhập Google và bấm cho phép trong trình duyệt";
pub const BUSY: &str = "Đang sao lưu, hãy thử lại sau";
const NOT_STARTED: &str = "Ứng dụng chưa sẵn sàng, hãy thử lại";

/// The document of a message that the user wants to open with Google.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Document {
    pub msg_id: String,
    pub file_name: String,
}

/// What a card asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GoogleAsk {
    Open(Document),
    /// Stop opening the document of this message.
    Stop(String),
    /// Move its copy to the trash of Drive.
    Remove(String),
    /// Sign in to Google again, then open it.
    Connect(Document),
}

/// Where the copy of a document is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CopyState {
    None,
    /// On its way to Google, with how many percent are there.
    Uploading(Option<u8>),
    /// It is there and the browser is asked to show it.
    Opening,
    Made,
    Removing,
    Failed(String),
}

/// What the card of a document offers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CardCopy {
    pub editor: Editor,
    pub state: CopyState,
}

/// The line about the copy below the buttons of a card.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CopyLine {
    pub glyph: &'static str,
    pub text: String,
    pub tone: Tone,
    /// Draws a track below the words.
    pub percent: Option<u8>,
    /// Name of each button, whether it is the main one, and what it asks for.
    pub buttons: Vec<(&'static str, bool, GoogleAsk)>,
}

impl CardCopy {
    /// The second row of the menu: its name and what it does.
    pub fn choice(&self) -> (String, &'static str) {
        let about = match (&self.state, self.editor) {
            (CopyState::Made, _) => "Mở lại bản đã có trên Google Drive của bạn",
            (_, Editor::Viewer) => "Chỉ xem. Tải một bản lên Google Drive của bạn",
            _ => "Tải một bản lên Google Drive của bạn",
        };
        (format!("Mở bằng {}", self.editor.name()), about)
    }

    /// Whether the menu can open it now.
    pub fn is_idle(&self) -> bool {
        !matches!(self.state, CopyState::Uploading(_) | CopyState::Opening | CopyState::Removing)
    }

    pub fn line(&self, document: &Document) -> Option<CopyLine> {
        let app = self.editor.name();
        let id = || document.msg_id.clone();
        let stop = || vec![("Dừng", false, GoogleAsk::Stop(id()))];
        let line = |text, tone, percent, buttons| CopyLine { glyph: lucide::GLOBE, text, tone, percent, buttons };
        Some(match &self.state {
            CopyState::None => return None,
            CopyState::Uploading(percent) => {
                let shown = percent.filter(|percent| *percent > 0);
                let text = match shown {
                    Some(percent) => format!("Đang tải lên {app}… {percent}%"),
                    None => format!("Đang tải lên {app}…"),
                };
                line(text, Tone::Working, Some(percent.unwrap_or(0)), stop())
            }
            CopyState::Opening => line(format!("Đang mở {app}…"), Tone::Working, None, stop()),
            CopyState::Removing => line("Đang xóa khỏi Drive…".to_owned(), Tone::Working, None, Vec::new()),
            CopyState::Made => {
                let again = ("Mở lại", true, GoogleAsk::Open(document.clone()));
                let buttons = vec![again, ("Xóa khỏi Drive", false, GoogleAsk::Remove(id()))];
                line(format!("Trên {app}"), Tone::Muted, None, buttons)
            }
            CopyState::Failed(reason) => {
                let again = if reason == RECONNECT {
                    ("Kết nối lại", true, GoogleAsk::Connect(document.clone()))
                } else {
                    ("Thử lại", true, GoogleAsk::Open(document.clone()))
                };
                let mut line = line(format!("Chưa mở được: {reason}"), Tone::Warning, None, vec![again]);
                line.glyph = lucide::ALERT_TRIANGLE;
                line
            }
        })
    }
}

/// What the user is asked before the first copy goes up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Question {
    /// No Google account is connected.
    Connect,
    /// The copy is not encrypted.
    Upload,
}

impl Question {
    /// Title, text, and the buttons that say yes and no. `file_name`: the document asked about.
    pub fn texts(self, file_name: &str) -> (String, String, &'static str, &'static str) {
        let editor = Editor::of(file_name).unwrap_or(Editor::Viewer);
        let app = editor.name();
        match self {
            Self::Connect => (
                "Kết nối Google Drive trước".to_owned(),
                format!(
                    "Để mở bằng {app}, ứng dụng cần quyền tạo tập tin trên Google Drive của bạn. Ứng dụng chỉ thấy những tập tin do nó tạo."
                ),
                "Kết nối",
                "Để sau",
            ),
            Self::Upload => {
                let edits = match editor {
                    Editor::Viewer => "",
                    _ => " Sửa trên Google không làm đổi tập tin trong tin nhắn.",
                };
                (
                    format!("Mở tập tin này bằng {app}?"),
                    format!(
                        "Ứng dụng tải một bản lên Google Drive của bạn rồi mở trong trình duyệt. Chỉ bạn xem được, trừ khi bạn tự chia sẻ.\n\nBản này không mã hóa như các bản sao lưu.{edits}"
                    ),
                    "Tải lên và mở",
                    "Hủy",
                )
            }
        }
    }
}

/// What the frontend does next.
#[derive(Debug)]
pub enum Next {
    /// Hand it to the worker; tell [`GoogleCopies::not_started`] when that did not work.
    Open(Document, Arc<Transfer>),
    /// Sign in to Google; tell [`GoogleCopies::connected`] once that is done.
    Connect,
}

enum Work {
    Opening(Arc<Transfer>),
    Removing,
    Failed(String),
}

/// The copies of the signed-in account and what happens to them.
#[derive(Default)]
pub struct GoogleCopies {
    /// Google can be used here at all.
    usable: bool,
    /// A Google account is connected.
    connected: bool,
    known: HashMap<String, GoogleCopy>,
    /// `known` was asked for.
    asked: bool,
    works: HashMap<String, Work>,
    question: Option<(Question, Document)>,
    /// Do not ask about the next ones; ticked in the question.
    pub quiet: bool,
    /// Opened once Google is connected.
    waiting: Option<Document>,
}

impl Drop for GoogleCopies {
    /// Another account is coming: nothing of this one goes on.
    fn drop(&mut self) {
        for work in self.works.values() {
            if let Work::Opening(transfer) = work {
                transfer.stop();
            }
        }
    }
}

impl GoogleCopies {
    /// Follow the connection, and learn the copies once. `connected`: whether a Google account is.
    pub fn follow(&mut self, usable: bool, connected: bool, reporter: &Reporter) {
        (self.usable, self.connected) = (usable, connected);
        if usable && !self.asked {
            self.asked = true;
            reporter.store_job("gui::google_copies", |conn| {
                Ok(DriveFilesEvent::Google(GoogleEvent::Known(google_copy::all(conn)?)))
            });
        }
    }

    /// What the card of the document `file_name` offers; `None` when Google cannot open it.
    pub fn card(&self, msg_id: &str, file_name: &str) -> Option<CardCopy> {
        let editor = Editor::of(file_name).filter(|_| self.usable)?;
        let state = match self.works.get(msg_id) {
            Some(Work::Opening(_)) if self.known.contains_key(msg_id) => CopyState::Opening,
            Some(Work::Opening(transfer)) => CopyState::Uploading(transfer.percent()),
            Some(Work::Removing) => CopyState::Removing,
            Some(Work::Failed(reason)) => CopyState::Failed(reason.clone()),
            None if self.known.contains_key(msg_id) => CopyState::Made,
            None => CopyState::None,
        };
        Some(CardCopy { editor, state })
    }

    /// How high the line below the buttons of this message is, in steps that differ.
    pub fn height(&self, msg_id: &str) -> u8 {
        match self.works.get(msg_id) {
            Some(Work::Opening(_)) if !self.known.contains_key(msg_id) => 2,
            // Its reason may take several lines.
            Some(Work::Failed(_)) => 3,
            Some(_) => 1,
            None => u8::from(self.known.contains_key(msg_id)),
        }
    }

    /// Do what a card asks for. `unasked`: the user wants no question before a copy goes up.
    pub fn ask(&mut self, ask: GoogleAsk, unasked: bool, reporter: &Reporter) -> Option<Next> {
        match ask {
            GoogleAsk::Open(document) => return self.open(document, unasked),
            GoogleAsk::Stop(msg_id) => {
                if let Some(Work::Opening(transfer)) = self.works.remove(&msg_id) {
                    transfer.stop();
                }
            }
            GoogleAsk::Remove(msg_id) => {
                self.works.insert(msg_id.clone(), Work::Removing);
                let reporter = reporter.clone();
                in_background(move || async move {
                    let result = trash_copy(reporter.uin(), &msg_id).await;
                    reporter.send(DriveFilesEvent::Google(GoogleEvent::Removed { msg_id, result }));
                });
            }
            GoogleAsk::Connect(document) => {
                self.waiting = Some(document);
                return Some(Next::Connect);
            }
        }
        None
    }

    fn open(&mut self, document: Document, unasked: bool) -> Option<Next> {
        if matches!(self.works.get(&document.msg_id), Some(Work::Opening(_) | Work::Removing)) {
            return None;
        }
        let known = self.known.contains_key(&document.msg_id);
        let question = match self.connected {
            _ if known => None,
            false => Some(Question::Connect),
            true => (!unasked).then_some(Question::Upload),
        };
        if let Some(question) = question {
            self.question = Some((question, document));
            self.quiet = false;
            return None;
        }
        Some(self.start(document))
    }

    fn start(&mut self, document: Document) -> Next {
        let transfer = Arc::<Transfer>::default();
        self.works.insert(document.msg_id.clone(), Work::Opening(transfer.clone()));
        Next::Open(document, transfer)
    }

    /// The question on screen and the document it is about.
    pub fn question(&self) -> Option<(Question, &Document)> {
        self.question.as_ref().map(|(question, document)| (*question, document))
    }

    /// The question was answered.
    pub fn answer(&mut self, yes: bool) -> Option<Next> {
        let (question, document) = self.question.take()?;
        if !yes {
            return None;
        }
        Some(match question {
            Question::Upload => self.start(document),
            Question::Connect => {
                self.waiting = Some(document);
                Next::Connect
            }
        })
    }

    /// Signing in to Google ended. Goes on with the document that waited for it.
    pub fn connected(&mut self, done: bool, unasked: bool) -> Option<Next> {
        let document = self.waiting.take()?;
        self.connected |= done;
        if done {
            self.open(document, unasked)
        } else {
            None
        }
    }

    /// The worker did not take the document.
    pub fn not_started(&mut self, msg_id: &str) {
        self.works.insert(msg_id.to_owned(), Work::Failed(NOT_STARTED.to_owned()));
    }

    /// Take news. Returns what the user is told.
    pub fn came(&mut self, event: GoogleEvent) -> Option<Told> {
        match event {
            GoogleEvent::Known(known) => self.known = known,
            GoogleEvent::Opened { msg_id, transfer, result } => {
                let current =
                    matches!(self.works.get(&msg_id), Some(Work::Opening(running)) if Arc::ptr_eq(running, &transfer));
                if current {
                    self.works.remove(&msg_id);
                }
                match result {
                    Ok(copy) => {
                        self.known.insert(msg_id, copy);
                    }
                    Err(reason) => {
                        // The copy it had may have gone from Drive.
                        self.asked = false;
                        if current {
                            self.works.insert(msg_id, Work::Failed(reason));
                        }
                    }
                }
            }
            GoogleEvent::Removed { msg_id, result } => {
                self.works.remove(&msg_id);
                return Some(match result {
                    Ok(()) => {
                        self.known.remove(&msg_id);
                        Told::Info("Đã chuyển bản này vào thùng rác của Google Drive".to_owned())
                    }
                    Err(reason) => Told::Failed(format!("Chưa xóa được khỏi Google Drive: {reason}")),
                });
            }
        }
        None
    }
}
