//! Requests to Zalo made in windows of their own: polls, shared reminders and bank accounts of a
//! conversation, and what the signed-in account tells about itself. What is sent and how answers are
//! read is in the module of each; here is only the sending.

use std::sync::Arc;
use std::time::Duration;

use anyhow::{anyhow, Result};
use serde_json::Value;

use crate::bank_card::BankCard;
use crate::friend_suggestions::Acquaintances;
use crate::linked_devices::LinkedDevices;
use crate::message_model::DeliveryState;
use crate::outgoing::failure_state;
use crate::own_profile::{OwnDetails, UsedPicture};
use crate::poll::NewPoll;
use crate::session::{Session, SessionError};
use crate::shared_reminder::{Ask, Board, ReminderDraft, SharedReminder};

/// Largest picture of a code that is read.
const QR_BYTES: usize = 2 * 1024 * 1024;

/// A conversation: its id as the app keeps it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Place {
    pub id: String,
    pub is_group: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ToolJob {
    CreatePoll { place: Place, poll: NewPoll },
    EndPoll(String),
    CreateReminder { place: Place, draft: ReminderDraft },
    ChangeReminder { place: Place, id: String, draft: ReminderDraft },
    RemoveReminder { place: Place, id: String },
    ListReminders(Place),
    SendAccount { place: Place, card: BankCard },
    ListAccounts,
    SaveAccount(BankCard),
    ReadProfile,
    SaveProfile { before: OwnDetails, now: OwnDetails },
    ListPictures,
    /// A new picture of the account, as a square JPEG.
    SendPicture(Arc<Vec<u8>>),
    ReusePicture(String),
    ReadQr,
    ListDevices,
    ListAcquaintances,
}

/// What a job brought.
#[derive(Debug, Clone, PartialEq)]
pub enum ToolDone {
    /// It was done; there is nothing to show.
    Done,
    Reminders(Vec<SharedReminder>),
    Accounts(Vec<BankCard>),
    /// The account as it is now.
    Profile(OwnDetails),
    Pictures(Vec<UsedPicture>),
    /// The picture of the code.
    Qr(Arc<Vec<u8>>),
    Devices(LinkedDevices),
    Acquaintances(Acquaintances),
}

/// Why a job did not work, in words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Trouble {
    pub text: String,
    /// Zalo may have done it all the same: doing it again could double it.
    pub is_unsure: bool,
    /// Zalo said no, so trying again as it is brings nothing.
    pub is_refused: bool,
}

impl Trouble {
    pub fn certain(text: impl Into<String>) -> Self {
        Self { text: text.into(), is_unsure: false, is_refused: false }
    }

    pub fn account_changed() -> Self {
        Self::certain("Tài khoản đã đổi, việc này chưa được thực hiện.")
    }
}

impl ToolJob {
    /// Whether it makes something that a second try could double.
    fn makes_new(&self) -> bool {
        matches!(self, Self::CreatePoll { .. } | Self::CreateReminder { .. } | Self::SendAccount { .. })
    }

    /// Whether what others see of the account is different afterwards.
    pub fn changes_account(&self) -> bool {
        matches!(self, Self::SaveProfile { .. } | Self::SendPicture(_) | Self::ReusePicture(_))
    }

    /// How long to wait for Zalo.
    pub fn patience(&self) -> Duration {
        Duration::from_secs(if matches!(self, Self::SendPicture(_)) { 90 } else { 25 })
    }

    fn unsure_text(&self) -> &'static str {
        const POLL: &str = "Mất mạng khi đang tạo, chưa rõ Zalo đã nhận chưa. Xem lại trong nhóm trước khi tạo tiếp, để khỏi bị trùng.";
        const REMINDER: &str = "Mất mạng khi đang tạo, chưa rõ Zalo đã nhận chưa. Xem lại trong cuộc trò chuyện trước khi tạo tiếp, để khỏi bị trùng.";
        const ACCOUNT: &str = "Mất mạng khi đang gửi, chưa rõ Zalo đã nhận chưa. Xem lại trong cuộc trò chuyện trước khi gửi tiếp, để khỏi bị trùng.";
        match self {
            Self::CreatePoll { .. } => POLL,
            Self::CreateReminder { .. } => REMINDER,
            _ => ACCOUNT,
        }
    }

    /// The words for a request that did not work.
    pub fn trouble(&self, error: &anyhow::Error) -> Trouble {
        if let Some(refused) = error.downcast_ref::<SessionError>() {
            let known = match self {
                Self::SaveAccount(_) => crate::bank_card::save_refusal(refused.code),
                Self::ListDevices if refused.code == crate::linked_devices::ERR_WAIT => {
                    Some("Zalo hẹn thử lại sau ít phút.")
                }
                _ => None,
            };
            let text = known.map_or_else(|| said(refused), str::to_owned);
            return Trouble { text, is_unsure: false, is_refused: true };
        }
        let is_net = error.chain().any(|cause| cause.is::<reqwest::Error>()) || error.is::<TimedOut>();
        if !is_net {
            return Trouble::certain(error.to_string());
        }
        let is_unsure = self.makes_new() && (error.is::<TimedOut>() || failure_state(error) != DeliveryState::Failed);
        if is_unsure {
            return Trouble { text: self.unsure_text().to_owned(), is_unsure, is_refused: false };
        }
        Trouble::certain("Không kết nối được với Zalo. Kiểm tra mạng rồi thử lại.")
    }
}

/// The time for a request is over.
#[derive(Debug)]
pub struct TimedOut;

impl std::fmt::Display for TimedOut {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("hết thời gian chờ")
    }
}

impl std::error::Error for TimedOut {}

fn said(refused: &SessionError) -> String {
    let words = refused.message.trim();
    let words = if words.is_empty() { "Zalo từ chối yêu cầu" } else { words.trim_end_matches('.') };
    format!("{words} (mã {}).", refused.code)
}

/// The answer, unless Zalo refused.
fn accepted(answer: Value) -> Result<Value> {
    match answer.get("error_code").and_then(Value::as_i64) {
        None | Some(0) => Ok(answer),
        Some(code) => {
            let words = answer.get("error_message").and_then(Value::as_str).unwrap_or_default();
            Err(SessionError::new(code, words).into())
        }
    }
}

/// The host that serves `service`. Requests that make something go to one host only: trying another
/// one after a failure could make it twice.
fn host(s: &Session, service: &str) -> Result<String> {
    s.candidates(service).into_iter().next().ok_or_else(|| anyhow!("Tài khoản này chưa có dịch vụ này của Zalo."))
}

/// Do `job` for the signed-in account.
///
/// # Errors
/// When Zalo refuses, or when it cannot be reached.
pub async fn work(s: &Session, job: &ToolJob) -> Result<ToolDone> {
    let Some(login) = &s.login else { anyhow::bail!("Chưa đăng nhập.") };
    let done = |answer: Value| accepted(answer).map(|_| ToolDone::Done);
    match job {
        ToolJob::CreatePoll { place, poll } => {
            let body = crate::poll::create_params(&crate::chat::board_grid(&place.id), poll, &s.imei);
            done(s.call_post_sent(&host(s, "group_poll")?, "/api/poll/create", &body).await?)
        }
        ToolJob::EndPoll(id) => {
            let body = crate::poll::end_params(id, &s.imei);
            done(s.call_post_sent(&host(s, "group_poll")?, "/api/poll/end", &body).await?)
        }
        ToolJob::CreateReminder { place, draft } => {
            on_board(s, place, &login.uin, |board| board.create(draft)).await.map(|_| ToolDone::Done)
        }
        ToolJob::ChangeReminder { place, id, draft } => {
            on_board(s, place, &login.uin, |board| board.change(id, draft)).await.map(|_| ToolDone::Done)
        }
        ToolJob::RemoveReminder { place, id } => {
            on_board(s, place, &login.uin, |board| board.remove(id)).await.map(|_| ToolDone::Done)
        }
        ToolJob::ListReminders(place) => {
            let Ask { path, body } = with_board(s, place, &login.uin, |board| board.list());
            let answer = accepted(s.call_get_payload(crate::endpoints::GROUP_BOARD, path, &body, "").await?)?;
            Ok(ToolDone::Reminders(crate::shared_reminder::listed(&answer)))
        }
        ToolJob::SendAccount { place, card } => {
            let client_id = crate::chat::next_client_message_id();
            let to = crate::chat::board_grid(&place.id);
            let body = crate::bank_card::send_body(card, &to, place.is_group, client_id);
            done(s.call_post_sent(&host(s, "zimsg")?, "/api/transfer/card", &body).await?)
        }
        ToolJob::ListAccounts => {
            let body = crate::bank_card::list_body();
            let answer = s.call_get_payload(&host(s, "zimsg")?, "/api/transfer/list", &body, "").await?;
            Ok(ToolDone::Accounts(crate::bank_card::saved_accounts(&accepted(answer)?)))
        }
        ToolJob::SaveAccount(card) => {
            let body = crate::bank_card::save_body(card, "vi");
            done(s.call_post_sent(&host(s, "zimsg")?, "/api/transfer/create", &body).await?)
        }
        ToolJob::ReadProfile => read_profile(s).await.map(ToolDone::Profile),
        ToolJob::SaveProfile { before, now } => save_profile(s, before, now).await.map(ToolDone::Profile),
        ToolJob::ListPictures => {
            let body = crate::own_profile::pictures_body(&s.imei);
            let answer =
                s.call_get_payload(&s.domains.profile, "/api/social/avatar-list", &body, "&os=8").await?;
            Ok(ToolDone::Pictures(crate::own_profile::used_pictures(&accepted(answer)?)))
        }
        ToolJob::SendPicture(jpeg) => {
            let clock = chrono::Local::now().format("%H:%M %d/%m/%Y").to_string();
            let side = crate::own_profile::PICTURE_SIDE;
            let body = crate::own_profile::upload_body(&login.uin, side, jpeg.len(), &clock);
            let (path, common) = ("/api/profile/upavatar", s.common_params());
            let url = crate::api_call::encoded_get_url(&s.domains.file, path, &common, &s.encoded_params(&body)?, "");
            let answer = s.post_multipart(&url, "fileContent", "blob", "image/jpeg", jpeg).await?;
            done(crate::api_call::open_payload(answer, s.session_key_bytes())?)
        }
        ToolJob::ReusePicture(id) => {
            let body = crate::own_profile::reuse_body(id, &s.imei);
            done(s.call_get_payload(&s.domains.profile, "/api/social/reuse-avatar", &body, "").await?)
        }
        ToolJob::ReadQr => read_qr(s, &login.uin).await.map(|picture| ToolDone::Qr(Arc::new(picture))),
        ToolJob::ListDevices => {
            let body = crate::linked_devices::list_body(&s.imei);
            let answer = accepted(s.call_get_payload(&host(s, "aext")?, "/api/devices/linked", &body, "").await?)?;
            LinkedDevices::of(&answer).map(ToolDone::Devices).ok_or_else(unread)
        }
        ToolJob::ListAcquaintances => {
            let body = crate::friend_suggestions::list_body(&s.imei);
            let answer =
                s.call_get_payload(&s.domains.friend, "/api/friend/recommendsv2/list", &body, "").await?;
            Acquaintances::of(&accepted(answer)?).map(ToolDone::Acquaintances).ok_or_else(unread)
        }
    }
}

fn unread() -> anyhow::Error {
    anyhow!("Chưa đọc được trả lời của Zalo. Hãy thử lại sau.")
}

fn with_board(s: &Session, place: &Place, own_id: &str, ask: impl FnOnce(Board<'_>) -> Ask) -> Ask {
    let id = crate::chat::board_grid(&place.id);
    ask(Board { id: &id, is_group: place.is_group, own_id, imei: &s.imei })
}

async fn on_board(s: &Session, place: &Place, own_id: &str, ask: impl FnOnce(Board<'_>) -> Ask) -> Result<Value> {
    let Ask { path, body } = with_board(s, place, own_id, ask);
    accepted(s.call_post_sent(crate::endpoints::GROUP_BOARD, path, &body).await?)
}

async fn read_profile(s: &Session) -> Result<OwnDetails> {
    let body = serde_json::json!({ "avatar_size": 240, "imei": s.imei });
    let answer = s.call_get_payload(&s.domains.profile, "/api/social/profile/me-v2", &body, "&os=8").await?;
    OwnDetails::of(&accepted(answer)?).ok_or_else(unread)
}

async fn save_profile(s: &Session, before: &OwnDetails, now: &OwnDetails) -> Result<OwnDetails> {
    let base = &s.domains.profile;
    if now.changes_profile(before) {
        accepted(s.call_post_payload(base, "/api/social/profile/update", &now.profile_body()).await?)?;
    }
    if now.changes_bio(before) {
        // This one reads its parameters from the address.
        accepted(s.call_post_url_sent(base, "/api/social/profile/status", &now.bio_body()).await?)?;
    }
    Ok(now.clone())
}

async fn read_qr(s: &Session, own_id: &str) -> Result<Vec<u8>> {
    let body = crate::own_profile::qr_body(own_id);
    let answer = accepted(s.call_post_payload(&s.domains.friend, "/api/friend/mget-qr", &body).await?)?;
    let url = crate::own_profile::qr_url(&answer, own_id).ok_or_else(unread)?;
    if !crate::endpoints::is_zalo_media_url(&url) {
        return Err(unread());
    }
    let picture = s.image_client().get(&url).send().await.and_then(reqwest::Response::error_for_status);
    let picture = picture.map_err(reqwest::Error::without_url)?;
    crate::external_media::read_limited(picture, QR_BYTES).await.ok_or_else(unread)
}

/// Address of the code of `id`, which a contact card carries.
///
/// # Errors
/// When Zalo refuses, or when it cannot be reached.
pub async fn qr_url_of(s: &Session, id: &str) -> Result<String> {
    let body = crate::own_profile::qr_body(id);
    let answer = accepted(s.call_post_payload(&s.domains.friend, "/api/friend/mget-qr", &body).await?)?;
    crate::own_profile::qr_url(&answer, id).ok_or_else(unread)
}

/// Send the contact card of `person`. The answer holds the number of the message.
///
/// # Errors
/// When Zalo refuses, or when it cannot be reached.
pub async fn send_contact(
    s: &Session,
    place: &Place,
    client_id: u64,
    person: &crate::contact_card::SharedPerson,
) -> Result<Value> {
    anyhow::ensure!(s.login.is_some(), "Chưa đăng nhập.");
    let code = qr_url_of(s, &person.id).await?;
    let to = crate::chat::board_grid(&place.id);
    let (path, body) = person.request(&to, place.is_group, client_id, &code, &s.imei);
    accepted(s.call_post_sent(&s.domains.file, path, &body).await?)
}
