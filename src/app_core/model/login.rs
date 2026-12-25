//! The login screen: QR code panel and password form.

use crate::app_core::worker::{WorkerCmd, WORKER_TX};
use crate::login_attempt::ATTEMPTS;
use crate::login_error::LoginFailure;

/// QR panel text while a new code is on its way.
pub const REQUESTING_QR: &str = "Đang xin mã QR mới…";
const RETIRED_QR: &str = "Mã QR cũ đã hết hiệu lực, vui lòng tạo mã mới.";
/// Shortest validity given to a code, whatever the server says.
const MIN_QR_SECS: u64 = 10;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoginTab {
    QrCode,
    Password,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QrVisualState {
    Loading,
    Ready,
    Scanned,
    ExpiredOrFailed,
}

/// Times are seconds on the clock of the frontend.
#[derive(Debug, Clone)]
pub struct QrPanel {
    pub state: QrVisualState,
    /// Whether the frontend keeps the sharp picture of a code. Expiry and failure do not change it.
    pub has_code: bool,
    pub scanned_name: String,
    /// Line under the code: a hint, progress or the raw error.
    pub status: String,
    expires_at: Option<f64>,
    timeout_secs: u64,
}

impl Default for QrPanel {
    fn default() -> Self {
        Self {
            state: QrVisualState::Loading,
            has_code: false,
            scanned_name: String::new(),
            status: "Đang tạo mã QR đăng nhập…".into(),
            expires_at: None,
            timeout_secs: 180,
        }
    }
}

impl QrPanel {
    /// Wait for a new code.
    pub fn reset(&mut self, status: impl Into<String>) {
        self.state = QrVisualState::Loading;
        self.has_code = false;
        self.scanned_name.clear();
        self.expires_at = None;
        self.status = status.into();
    }

    pub fn ready(&mut self, timeout_secs: u64, now: f64) {
        self.state = QrVisualState::Ready;
        self.has_code = true;
        self.scanned_name.clear();
        self.timeout_secs = timeout_secs.max(MIN_QR_SECS);
        self.expires_at = Some(now + self.timeout_secs as f64);
        self.status = "Mở ứng dụng Zalo trên điện thoại và quét mã".into();
    }

    pub fn scanned(&mut self, name: String) {
        self.state = QrVisualState::Scanned;
        self.expires_at = None;
        self.status = format!("Đã quét bởi {name} — Vui lòng bấm Đăng nhập trên điện thoại…");
        self.scanned_name = name;
    }

    fn end(&mut self, status: String) {
        self.state = QrVisualState::ExpiredOrFailed;
        self.expires_at = None;
        self.status = status;
    }

    /// The code on screen no longer logs in, because another login took over.
    fn retire(&mut self) {
        self.has_code = false;
        self.end(RETIRED_QR.into());
    }

    /// Whole seconds the code is still good for; expires it when they run out.
    pub fn remaining_secs(&mut self, now: f64) -> Option<u64> {
        let left = self.expires_at.filter(|_| self.state == QrVisualState::Ready)? - now;
        if left > 0.0 {
            return Some(left.ceil() as u64);
        }
        self.end(format!("hết thời gian chờ quét QR ({}s)", self.timeout_secs));
        None
    }
}

/// Not `Debug`: it holds the password being typed.
pub struct LoginModel {
    pub tab: LoginTab,
    pub phone: String,
    pub password: String,
    /// A code was asked for or a password is being checked: the buttons wait.
    pub in_progress: bool,
    /// Progress or failure of the password login.
    pub status: String,
    failure: Option<LoginFailure>,
    pub qr: QrPanel,
}

impl Default for LoginModel {
    fn default() -> Self {
        Self {
            tab: LoginTab::QrCode,
            phone: String::new(),
            password: String::new(),
            in_progress: false,
            status: String::new(),
            failure: None,
            qr: QrPanel::default(),
        }
    }
}

impl LoginModel {
    pub fn qr_ready(&mut self, timeout_secs: u64, now: f64) {
        self.in_progress = false;
        self.qr.ready(timeout_secs, now);
    }

    pub fn qr_failed(&mut self, error: String) {
        self.in_progress = false;
        self.qr.end(error);
    }

    pub fn failed(&mut self, failure: LoginFailure) {
        self.in_progress = false;
        self.status = failure.message();
        self.failure = Some(failure);
    }

    /// A failed account switch also ended the login that was under way.
    pub fn switch_failed(&mut self) {
        if self.in_progress || self.qr.has_code {
            self.in_progress = false;
            self.qr.retire();
            self.status = self.qr.status.clone();
        }
    }

    /// The user asked for another code. Returns whether one was requested.
    pub fn request_qr(&mut self) -> bool {
        if self.in_progress {
            return false;
        }
        self.in_progress = true;
        self.qr.reset(REQUESTING_QR);
        send_request_qr();
        true
    }

    /// Whether Enter in the password field logs in.
    pub fn enter_submits(&self) -> bool {
        !self.in_progress && !self.phone.trim().is_empty()
    }

    /// Log in with the phone number and password.
    pub fn submit_password(&mut self) {
        if self.in_progress {
            return;
        }
        self.in_progress = true;
        self.status = "Đang kết nối…".into();
        self.qr.retire();
        if let Some(tx) = WORKER_TX.get() {
            ATTEMPTS.invalidate();
            let _ = tx.send(WorkerCmd::LoginPassword { phone: self.phone.clone(), pass: self.password.clone() });
        }
    }

    /// Technical detail of the failure on screen, for its copy button.
    pub fn failure_detail(&self) -> Option<&str> {
        let failure = self.failure.as_ref().filter(|_| !self.in_progress)?;
        (!failure.detail.is_empty() && failure.message() == self.status).then_some(failure.detail.as_str())
    }
}

/// Whether the app starts signed in. The server already refused a session marked as expired.
pub fn is_signed_in(session: &crate::session::Session) -> bool {
    session.login.is_some() && !session.is_expired_marked()
}

/// Ask the worker for a new code, dropping the login under way.
pub fn send_request_qr() {
    if let Some(tx) = WORKER_TX.get() {
        ATTEMPTS.invalidate_discarding_installed();
        let _ = tx.send(WorkerCmd::RequestQr);
    }
}
