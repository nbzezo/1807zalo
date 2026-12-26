//! Page "Dung lượng trên Drive": what the file store takes by kind, conversation and month, and
//! the removal of a month from Drive.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use super::downloads::{not_fetched, Told};
use super::drive_files::Reporter;
use crate::app_core::drive_files::{in_background, save_in_folder, Ask, DriveFilesEvent, StorageEvent};
use crate::app_core::worker;
use crate::chat::{is_thread_archived_in_set, Thread};
use crate::drive_local::{self, Month, MonthFile, ThreadUse, Usage};
use crate::drive_store::{self, Choice, Kind};
use crate::local_backup::{user_message, CANCELLED};
use crate::storage_manager::{format_bytes, media_account_dir};

/// Conversations listed by name.
pub const LARGEST: usize = 5;
pub const EMPTY: &str = "Chưa có tệp nào trên Drive.";
pub const MONTHS_ABOUT: &str = "Xóa khỏi Drive để lấy lại chỗ trống.";
pub const LARGEST_ABOUT: &str = "Chọn Không lưu để dừng tải tệp mới. Tệp đã lên Drive vẫn giữ.";
pub const CHOICES: [(Option<Choice>, &str); 3] =
    [(None, "Theo cài đặt chung"), (Some(Choice::Always), "Luôn lưu"), (Some(Choice::Never), "Không lưu")];

/// State of the page.
#[derive(Default)]
pub struct Storage {
    asked: bool,
    pub usage: Option<Arc<Usage>>,
    choices: HashMap<String, Choice>,
    room: Option<Result<(u64, Option<u64>), String>>,
    /// The month whose removal waits for an answer.
    pub asking: Option<(Month, Arc<Vec<MonthFile>>)>,
    running: Option<(String, Arc<AtomicBool>)>,
}

impl Drop for Storage {
    fn drop(&mut self) {
        self.stop();
    }
}

/// The question before a month is removed from Drive.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question {
    pub title: String,
    pub body: String,
    pub confirm: String,
    /// Files that are only on Drive can be saved here first.
    pub save_first: Option<&'static str>,
}

/// A conversation that takes much room.
#[derive(Clone, Debug, PartialEq)]
pub struct LargeThread {
    pub id: String,
    pub name: String,
    pub about: String,
    pub size: String,
    /// Part of what the largest one takes.
    pub part: f32,
    /// Place in [`CHOICES`].
    pub choice: usize,
}

impl Storage {
    /// Measure again, unless files are being saved or removed.
    pub fn reset(&mut self) {
        if self.running.is_none() {
            *self = Self::default();
        }
    }

    /// Measure once.
    pub fn load(&mut self, reporter: &Reporter) {
        if std::mem::replace(&mut self.asked, true) {
            return;
        }
        reporter.store_job("gui::drive_storage", |conn| {
            Ok(DriveFilesEvent::Storage(StorageEvent::Usage(drive_local::usage(conn)?, drive_store::choices(conn)?)))
        });
        let room = |uin: String, _, _: Box<dyn Fn(String)>| async move {
            let room = match worker::connected_drive(&uin) {
                Ok(drive) => drive.room().await,
                Err(e) => Err(e),
            };
            StorageEvent::Room(room.map_err(|e| user_message(&e)))
        };
        work(reporter, room, &Arc::default());
    }

    /// Take news. Returns what the user is told, and whether files that wait can go on.
    pub fn came(&mut self, event: StorageEvent) -> (Option<Told>, bool) {
        match event {
            StorageEvent::Usage(usage, choices) => (self.usage, self.choices) = (Some(Arc::new(usage)), choices),
            StorageEvent::Room(room) => self.room = Some(room),
            StorageEvent::Month(month, files) => self.asking = Some((month, Arc::new(files))),
            StorageEvent::Progress(line) => {
                if let Some((shown, _)) = &mut self.running {
                    *shown = line;
                }
            }
            StorageEvent::Saved(done) => {
                self.running = None;
                return (Some(saved_told(done)), false);
            }
            StorageEvent::Deleted(done) => {
                self.running = None;
                self.asked = false;
                let went = done.is_ok();
                return (Some(deleted_told(done)), went);
            }
        }
        (None, false)
    }

    /// What goes on, while files are being saved or removed.
    pub fn progress(&self) -> Option<&str> {
        self.running.as_ref().map(|(line, _)| line.as_str())
    }

    /// Stop saving or removing files.
    pub fn stop(&self) {
        if let Some((_, cancelled)) = &self.running {
            cancelled.store(true, Ordering::SeqCst);
        }
    }

    /// Room taken in all, and what the Google account has left.
    pub fn heading(&self, usage: &Usage) -> (String, String) {
        let room = match &self.room {
            None => "Đang xem dung lượng còn trống…".to_owned(),
            Some(Ok((used, Some(limit)))) => {
                let free = format_bytes(limit.saturating_sub(*used));
                format!("Google Drive còn trống {free} / {}", format_bytes(*limit))
            }
            Some(Ok((used, None))) => format!("Google Drive đã dùng {}, không giới hạn", format_bytes(*used)),
            Some(Err(error)) => format!("Chưa xem được dung lượng còn trống: {error}"),
        };
        (format!("Kho tệp: {}", format_bytes(total(usage))), room)
    }

    /// The conversations that take most, and a line about the others. A conversation that `hidden`
    /// says is hidden is not named. `split`: the list has the tabs "Ưu tiên" and "Khác", and `other`
    /// holds the latter.
    pub fn largest(
        &self,
        usage: &Usage,
        threads: &[Thread],
        hidden: impl Fn(&str, bool) -> bool,
        (split, other): (bool, &HashSet<String>),
    ) -> (Vec<LargeThread>, Option<String>) {
        let most = usage.threads.first().map_or(0, |thread| thread.bytes);
        let row = |thread: &ThreadUse| {
            let known = threads.iter().find(|known| known.id == thread.thread_id);
            let name = if hidden(&thread.thread_id, known.is_some_and(|known| known.presentation.hidden)) {
                "Cuộc trò chuyện đã ẩn"
            } else {
                known.map(|known| known.name.as_str()).filter(|name| !name.is_empty()).unwrap_or(&thread.name)
            };
            let kind = if thread.is_group { "Nhóm" } else { "Cá nhân" };
            let tab = match is_thread_archived_in_set(&thread.thread_id, thread.is_group, other) {
                _ if !split => "",
                true => " · Khác",
                false => " · Ưu tiên",
            };
            let saved = self.choices.get(&thread.thread_id).copied().filter(|choice| *choice != Choice::Later);
            LargeThread {
                id: thread.thread_id.clone(),
                name: if name.is_empty() { "Cuộc trò chuyện không rõ tên" } else { name }.to_owned(),
                about: format!("{kind}{tab}"),
                size: format_bytes(thread.bytes),
                part: fraction(thread.bytes, most),
                choice: CHOICES.iter().position(|(value, _)| *value == saved).unwrap_or(0),
            }
        };
        let rows = usage.threads.iter().take(LARGEST).map(row).collect();
        let rest = usage.threads.iter().skip(LARGEST);
        let (count, bytes) = rest.fold((0u64, 0u64), |(count, bytes), thread| (count + 1, bytes + thread.bytes));
        let rest = (count > 0).then(|| format!("Và {count} cuộc trò chuyện khác: {}", format_bytes(bytes)));
        (rows, rest)
    }

    /// Set what happens to the files of a conversation to the choice at `place`.
    pub fn choose(&mut self, thread_id: String, place: usize, reporter: &Reporter) {
        let Some((choice, _)) = CHOICES.get(place) else { return };
        reporter.choose(&thread_id, *choice);
        match choice {
            Some(choice) => self.choices.insert(thread_id, *choice),
            None => self.choices.remove(&thread_id),
        };
    }

    /// Look up the files of a month that is to be removed, for the question about it.
    pub fn ask_month(month: Month, reporter: &Reporter) {
        let media = media_account_dir(reporter.uin());
        reporter.store_job("gui::drive_storage_month", move |conn| {
            let files = drive_local::month_files(conn, &media, &month.key)?;
            Ok(DriveFilesEvent::Storage(StorageEvent::Month(month, files)))
        });
    }

    pub fn question(&self) -> Option<Question> {
        let (month, files) = self.asking.as_ref()?;
        let here = files.iter().filter(|file| file.here).count();
        let gone = files.len() - here;
        let lost = match (gone, here) {
            (0, _) => "Các tệp này còn trên máy và vẫn được giữ.".to_owned(),
            (gone, 0) => format!("{gone} tệp không còn trên máy và sẽ mất hẳn nếu Zalo đã hết hạn."),
            (gone, here) => {
                format!("{gone} tệp không còn trên máy và sẽ mất hẳn nếu Zalo đã hết hạn. {here} tệp còn trên máy vẫn được giữ.")
            }
        };
        let size = format_bytes(month.bytes);
        Some(Question {
            title: format!("Xóa tệp {} khỏi Drive?", month_title(&month.key)),
            body: format!(
                "{} tệp · {size}\n\n{lost}\n\nTin nhắn không bị xóa, chỉ không mở được tệp nữa. Máy khác dùng chung kho này cũng mất các tệp đó.",
                files.len()
            ),
            confirm: format!("Xóa {} tệp", files.len()),
            save_first: (gone > 0).then_some("Tải về máy trước"),
        })
    }

    fn start(&mut self, line: &str) -> Arc<AtomicBool> {
        let cancelled = Arc::new(AtomicBool::new(false));
        self.running = Some((line.to_owned(), cancelled.clone()));
        cancelled
    }

    /// Save the files of the month asked about that are not here, below the download folder.
    pub fn save_month(&mut self, download_dir: &str, reporter: &Reporter) {
        let Some((month, files)) = self.asking.take().filter(|_| self.running.is_none()) else { return };
        let cancelled = self.start("Đang chuẩn bị tải về…");
        let (dir, folder) = (download_dir.to_owned(), format!("1807zalo Drive {}", month.key));
        let save = |_, cancelled, show: Box<dyn Fn(String)>| async move {
            let progress = |done, total| show(format!("Đang tải về máy: {done}/{total} tệp"));
            StorageEvent::Saved(save_files(&files, &dir, &folder, &cancelled, &progress).await)
        };
        work(reporter, save, &cancelled);
    }

    /// Remove the month asked about from Drive.
    pub fn delete_month(&mut self, reporter: &Reporter) {
        let Some((_, files)) = self.asking.take().filter(|_| self.running.is_none()) else { return };
        let cancelled = self.start("Đang xóa khỏi Drive…");
        let delete = |uin: String, cancelled: Arc<AtomicBool>, show: Box<dyn Fn(String)>| async move {
            let total = files.len();
            let progress = |done| show(format!("Đang xóa khỏi Drive: {done}/{total} tệp"));
            let db = PathBuf::from(crate::store::db_path_for_account(&uin));
            let deleted = match worker::connected_drive(&uin) {
                Ok(drive) => drive_local::delete_files(&drive, &db, &files, &cancelled, &progress).await,
                Err(e) => Err(e),
            };
            StorageEvent::Deleted(deleted.map(|()| total).map_err(|e| user_message(&e)))
        };
        work(reporter, delete, &cancelled);
    }
}

fn saved_told(done: Result<PathBuf, String>) -> Told {
    done.map_or_else(not_fetched, |dir| {
        Told::Info(format!("Đã tải về {}. Giờ bạn có thể xóa khỏi Drive", dir.display()))
    })
}

fn deleted_told(done: Result<usize, String>) -> Told {
    match done {
        Ok(count) => Told::Info(format!("Đã xóa {count} tệp khỏi Google Drive")),
        Err(error) if error == CANCELLED => Told::Info("Đã dừng. Các tệp còn lại vẫn nằm trên Drive".to_owned()),
        Err(error) => Told::Failed(format!("Chưa xóa hết khỏi Drive: {error}")),
    }
}

/// Run `run` with the account, a flag that stops it and a way to show its progress.
fn work<F: std::future::Future<Output = StorageEvent>>(
    reporter: &Reporter,
    run: impl FnOnce(String, Arc<AtomicBool>, Box<dyn Fn(String)>) -> F + Send + 'static,
    cancelled: &Arc<AtomicBool>,
) {
    let (reporter, cancelled) = (reporter.clone(), cancelled.clone());
    in_background(move || async move {
        let shows = reporter.clone();
        let progress = move |line| shows.send(DriveFilesEvent::Storage(StorageEvent::Progress(line)));
        let done = run(reporter.uin().to_owned(), cancelled, Box::new(progress)).await;
        reporter.send(DriveFilesEvent::Storage(done));
    });
}

/// Save the files of a month that are not here; it stops at the first problem.
async fn save_files(
    files: &[MonthFile],
    download_dir: &str,
    folder: &str,
    cancelled: &Arc<AtomicBool>,
    progress: &dyn Fn(usize, usize),
) -> Result<PathBuf, String> {
    let dir = worker::download_folder(download_dir).await?.join(folder);
    tokio::fs::create_dir_all(&dir).await.map_err(|e| format!("Không tạo được thư mục: {e}"))?;
    let missing: Vec<&MonthFile> = files.iter().filter(|file| !file.here).collect();
    for (done, file) in missing.iter().enumerate() {
        if cancelled.load(Ordering::SeqCst) {
            return Err(CANCELLED.to_owned());
        }
        progress(done, missing.len());
        let mut ask = Ask::message("", &file.msg_id);
        ask.cancelled = cancelled.clone();
        let (kind, hint, ts) = (file.kind, file.text.clone(), file.ts);
        let name = move |head: &[u8], _: &_| worker::stored_file_name(head, kind, &hint, "", ts);
        save_in_folder(ask, dir.clone(), name).await?.ok_or("Tệp không còn trên Google Drive")?;
    }
    Ok(dir)
}

/// Bytes of all files.
pub fn total(usage: &Usage) -> u64 {
    usage.kinds.iter().map(|(_, bytes)| bytes).sum()
}

/// Part of `whole` that `part` makes up.
pub fn fraction(part: u64, whole: u64) -> f32 {
    if whole == 0 {
        0.0
    } else {
        (part as f64 / whole as f64).min(1.0) as f32
    }
}

pub fn kind_label(kind: Kind) -> &'static str {
    match kind {
        Kind::Photo => "Ảnh",
        Kind::Video => "Video",
        Kind::Document => "Tài liệu",
        Kind::Voice => "Ghi âm",
    }
}

/// "tháng 5/2026" for "2026-05".
fn month_title(key: &str) -> String {
    match key.split_once('-') {
        Some((year, month)) => format!("tháng {}/{year}", month.trim_start_matches('0')),
        None => "không rõ tháng".to_owned(),
    }
}

/// Title, number of files and size of the row of a month.
pub fn month_row(month: &Month) -> (String, String, String) {
    let title = month_title(&month.key);
    let mut letters = title.chars();
    let first: String = letters.next().into_iter().flat_map(char::to_uppercase).collect();
    (format!("{first}{}", letters.as_str()), format!("{} tệp", month.files), format_bytes(month.bytes))
}
