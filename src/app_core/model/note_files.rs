//! "Chọn tệp hội thoại": attaching a file of the stored history to a note or a task.

use anyhow::Result;

use crate::note_history::{
    HistoryCursor, HistoryFile, HistoryJob, HistoryPage, HistoryReply, HistorySelection, LocalFileSearch,
};
use crate::vn_search::NameQuery;

pub struct FileChooser {
    /// The files are for the open task, not the open note.
    pub task: bool,
    pub account: String,
    /// The opening of the editor the files are for.
    pub nonce: u64,
    threads: Vec<(String, String)>,
    pub thread_query: String,
    /// Page of the list of conversations.
    pub page: usize,
    /// The conversation chosen.
    pub thread: Option<String>,
    pub file_query: String,
    /// The files found in it.
    pub history: Option<HistoryPage>,
    /// Index of the file picked there.
    pub selected: Option<usize>,
    pub loading: bool,
    retry: Option<HistoryJob>,
    pub error: String,
    /// Put the cursor in the search field.
    pub focus: bool,
}

/// "Người gửi · 16/12 14:15" below the name of a file.
pub fn file_detail(file: &HistoryFile) -> String {
    let time = chrono::DateTime::from_timestamp_millis(file.timestamp)
        .map(|time| time.with_timezone(&chrono::Local).format("%d/%m %H:%M").to_string())
        .unwrap_or_else(|| "Không rõ thời gian".into());
    format!("{} · {time}", file.sender)
}

impl FileChooser {
    pub fn new(task: bool, account: &str, nonce: u64) -> Self {
        Self {
            task,
            account: account.to_owned(),
            nonce,
            threads: Vec::new(),
            thread_query: String::new(),
            page: 0,
            thread: None,
            file_query: String::new(),
            history: None,
            selected: None,
            loading: false,
            retry: None,
            error: String::new(),
            focus: true,
        }
    }

    /// Ids and names of the conversations that match the search.
    pub fn matching_threads(&self) -> Vec<&(String, String)> {
        let query = NameQuery::new(&self.thread_query);
        self.threads.iter().filter(|(_, name)| query.matches(name)).collect()
    }

    fn find_files(&self, cursor: Option<HistoryCursor>) -> Option<HistoryJob> {
        let search = LocalFileSearch::new(&self.account, self.nonce, self.thread.as_ref()?, &self.file_query).ok()?;
        Some(HistoryJob::Files { search, cursor })
    }

    fn drop_files(&mut self) {
        self.history = None;
        self.selected = None;
    }

    fn stop_reading(&mut self) {
        self.loading = false;
        self.retry = None;
        self.error.clear();
    }

    /// Show the files of another conversation. The caller cancels the read on its way.
    pub fn choose_thread(&mut self, id: &str) -> Option<HistoryJob> {
        self.stop_reading();
        self.drop_files();
        self.thread = Some(id.to_owned());
        self.file_query.clear();
        self.focus = true;
        self.find_files(None)
    }

    /// The name searched for changed. The caller cancels the read on its way.
    pub fn file_query_changed(&mut self) -> Option<HistoryJob> {
        self.stop_reading();
        self.drop_files();
        self.find_files(None)
    }

    /// Search again for the name typed.
    pub fn search_files(&self) -> Option<HistoryJob> {
        self.find_files(None)
    }

    /// "Tìm tiếp phần cũ hơn".
    pub fn older_files(&mut self) -> Option<HistoryJob> {
        let cursor = self.history.as_ref()?.next.clone()?;
        self.selected = None;
        self.find_files(Some(cursor))
    }

    /// "Tải lại danh sách": the files, or the conversations with `catalog` while none is chosen.
    pub fn reload(&mut self, catalog: HistoryJob) -> Option<HistoryJob> {
        self.drop_files();
        if self.thread.is_some() {
            self.find_files(None)
        } else {
            Some(catalog)
        }
    }

    /// The job behind "Thử lại", when the last one failed.
    pub fn retry(&self) -> Option<&HistoryJob> {
        self.retry.as_ref().filter(|_| !self.loading)
    }

    /// The job that attaches file `index`.
    pub fn attach(&self, index: usize) -> Option<HistoryJob> {
        Some(HistoryJob::Select { page: self.history.clone()?, index })
    }

    /// `job` was handed to the worker, or could not be (`sent`).
    pub fn started(&mut self, job: HistoryJob, sent: bool) {
        self.retry = Some(job);
        self.loading = sent;
        self.error = if sent { String::new() } else { "Chưa gửi được yêu cầu. Hãy thử lại.".into() };
    }

    /// Stop a read that is running, and say why.
    pub fn interrupt(&mut self, reason: &str) {
        if std::mem::take(&mut self.loading) {
            self.error = reason.to_owned();
        }
    }

    /// The worker answered. Gives back the file to attach when one was chosen; the chooser closes
    /// if [`Self::error`] stays empty after that.
    pub fn came(&mut self, result: Result<HistoryReply, String>) -> Option<HistorySelection> {
        self.loading = false;
        match result {
            Ok(HistoryReply::Catalog(threads)) => {
                self.threads = threads;
                self.stop_reading();
            }
            Ok(HistoryReply::Files(page)) => {
                self.history = Some(page);
                self.stop_reading();
            }
            Ok(HistoryReply::Selected(selection)) => return Some(selection),
            Err(error) => self.error = error,
        }
        None
    }
}
