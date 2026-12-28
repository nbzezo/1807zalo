//! The call on screen: what is known of it, what its window says, and what its buttons do.

use std::time::{Duration, Instant};

use crate::account_manager::AccountStamp;
use crate::app_core::worker::WorkerCmd;
use crate::chat::{SidebarMember, Thread};

/// Pictures of the camera of this device, and of the first person at the other end.
pub const LOCAL_VIDEO: &str = "call_local_video";
pub const REMOTE_VIDEO: &str = "call_remote_video";
/// There when more than one person sends pictures.
pub const SECOND_REMOTE_VIDEO: &str = "call_remote_video_1";
pub const REMOTE_VIDEOS: [&str; 6] = [
    REMOTE_VIDEO,
    SECOND_REMOTE_VIDEO,
    "call_remote_video_2",
    "call_remote_video_3",
    "call_remote_video_4",
    "call_remote_video_5",
];

pub const IN_CALL: &str = "Đang trong cuộc gọi (Pure-Rust VoIP)";
pub const RINGS: &str = "Cuộc gọi đến đang đổ chuông…";
pub const ANSWERING: &str = "Đang kết nối cuộc gọi…";
pub const NOT_CONNECTED: &str = "Cuộc gọi chưa kết nối được";
pub const RECORDING: &str = "Đang ghi âm cuộc gọi";
pub const BUSY: &str = "Đang có cuộc gọi, kết thúc cuộc gọi trước khi chuyển tài khoản.";
pub const PICK_REPLY: &str = "Chọn tin nhắn để từ chối & gửi ngay:";
/// How loud the microphone is when its owner speaks, in thousandths.
const SPEAKS: u32 = 45;

/// Who a call is with, and what kind it is.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Callee {
    pub id: String,
    pub name: String,
    pub is_video: bool,
    pub is_group: bool,
}

#[derive(Debug, Clone)]
pub struct ActiveCall {
    pub partner_id: String,
    pub partner_name: String,
    pub is_video: bool,
    pub is_group: bool,
    pub state_label: String,
    pub started_at: Instant,
    pub mic_muted: bool,
    pub cam_enabled: bool,
    pub is_incoming_ringing: bool,
    /// The other side is being rung: the caller hears a tone.
    pub is_waiting_for_answer: bool,
    pub error_code: Option<i64>,
    pub error_reason: Option<String>,
    pub speaker_view: bool,
    pub pinned_tile_idx: usize,
    pub call_page: usize,
    pub members_popover_open: bool,
    pub invite_search_query: String,
    pub quick_reply_popover_open: bool,
}

/// What a call says while it is being connected.
pub fn connecting_label(is_video: bool) -> &'static str {
    if is_video {
        "Đang kết nối cuộc gọi video…"
    } else {
        "Đang kết nối cuộc gọi thoại…"
    }
}

/// The same for a call started from the header of a conversation.
pub fn dialing_label(is_video: bool, is_group: bool) -> &'static str {
    if is_group {
        "Đang gọi nhóm…"
    } else {
        connecting_label(is_video)
    }
}

/// What the lock screen says about a call, and its button.
pub fn lock_strip(rings: bool) -> (&'static str, &'static str) {
    if rings {
        ("📲 Cuộc gọi đến — mở khoá để xem & trả lời", "Từ chối")
    } else {
        ("📞 Cuộc gọi đang diễn ra", "Kết thúc")
    }
}

/// Name of the picture of the person at `place` in [`ActiveCall::people`].
pub fn video_key(place: usize) -> String {
    match place {
        0 => LOCAL_VIDEO.to_owned(),
        1 => REMOTE_VIDEO.to_owned(),
        place => format!("{REMOTE_VIDEO}_{}", place - 1),
    }
}

/// What a quick reply tells: whether it could be sent.
pub fn replied(sent: bool) -> &'static str {
    if sent {
        "Đã từ chối và gửi phản hồi nhanh"
    } else {
        "Đã từ chối cuộc gọi; chưa gửi phản hồi vì đang chuyển tài khoản"
    }
}

/// Whether the picture with this name is one of a call, which changes many times a second.
pub fn is_video_key(key: &str) -> bool {
    key == LOCAL_VIDEO || key.starts_with(REMOTE_VIDEO)
}

/// Whether the camera of this device can be used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CameraReadiness {
    Ready,
    MissingFfmpeg,
    NoCameraDevice,
}

impl CameraReadiness {
    pub fn of(has_ffmpeg: bool, cameras: &[String]) -> Self {
        if !has_ffmpeg {
            Self::MissingFfmpeg
        } else if cameras.is_empty() {
            Self::NoCameraDevice
        } else {
            Self::Ready
        }
    }

    /// Why there is no picture. `starting`: the call begins, otherwise its camera was turned on.
    pub fn problem(self, starting: bool) -> Option<&'static str> {
        let text = match (self, starting) {
            (Self::Ready, _) => return None,
            (Self::MissingFfmpeg, true) => {
                "⚠️ Không tìm thấy ffmpeg để bật Camera (cài bằng: winget install Gyan.FFmpeg hoặc đặt FFMPEG_PATH)"
            }
            (Self::MissingFfmpeg, false) => {
                "⚠️ Cần cài đặt ffmpeg để bật Camera (winget install Gyan.FFmpeg hoặc đặt FFMPEG_PATH)"
            }
            (Self::NoCameraDevice, true) => "⚠️ Không phát hiện thiết bị Camera trên máy — đang gọi không hình",
            (Self::NoCameraDevice, false) => {
                "⚠️ Không tìm thấy thiết bị Camera nào trên máy (kiểm tra kết nối hoặc bấm Quét lại)"
            }
        };
        Some(text)
    }
}

/// Whether the camera of an incoming call starts on. Devices that are still being looked for count.
pub fn camera_at_ring(is_video: bool, has_ffmpeg: bool, cameras: &[String], looking: bool) -> bool {
    is_video && has_ffmpeg && (looking || !cameras.is_empty())
}

/// Name of the camera in use.
pub fn camera_name<'a>(selected: &'a str, cameras: &'a [String], looking: bool) -> &'a str {
    match cameras.first() {
        _ if !selected.is_empty() => selected,
        Some(first) => first,
        None if looking => "Đang quét…",
        None => "Không có camera",
    }
}

/// Name of the microphone in use.
pub fn microphone_name<'a>(selected: &'a str, microphones: &'a [String]) -> &'a str {
    match microphones.first() {
        _ if !selected.is_empty() => selected,
        Some(first) => first,
        None => "Mic mặc định",
    }
}

impl ActiveCall {
    fn new(callee: Callee, state_label: &str, cam_enabled: bool, rings: bool, now: Instant) -> Self {
        Self {
            partner_id: callee.id,
            partner_name: callee.name,
            is_video: callee.is_video,
            is_group: callee.is_group,
            state_label: state_label.to_owned(),
            started_at: now,
            mic_muted: false,
            cam_enabled,
            is_incoming_ringing: rings,
            is_waiting_for_answer: false,
            error_code: None,
            error_reason: None,
            speaker_view: false,
            pinned_tile_idx: 0,
            call_page: 0,
            members_popover_open: false,
            invite_search_query: String::new(),
            quick_reply_popover_open: false,
        }
    }

    /// A call this device starts.
    pub fn dialing(callee: Callee, state_label: &str, cam_enabled: bool, now: Instant) -> Self {
        Self::new(callee, state_label, cam_enabled, false, now)
    }

    /// A call that comes in.
    pub fn ringing(caller: Callee, cam_enabled: bool, now: Instant) -> Self {
        Self::new(caller, RINGS, cam_enabled, true, now)
    }

    /// Whether this is a call, not only the reason why there is none.
    pub fn is_live(&self) -> bool {
        self.error_reason.is_none()
    }

    /// Follow the engine. Returns whether it has to be told that the camera is off.
    pub fn follow(&mut self, state: &str) -> bool {
        let joined = matches!(state, "incall" | "connected");
        let was_in_call = self.state_label == IN_CALL;
        if joined {
            self.is_incoming_ringing = false;
        }
        if self.is_live() {
            self.is_waiting_for_answer = !self.is_incoming_ringing && matches!(state, "calling" | "ringing");
            self.state_label = match state {
                "calling" | "ringing" => "Đang đổ chuông…".to_owned(),
                "incoming_ringing" => RINGS.to_owned(),
                "connecting" => "Đang kết nối luồng âm thanh/video…".to_owned(),
                "incall" | "connected" => IN_CALL.to_owned(),
                _ => format!("Đang kết nối ({state})…"),
            };
        }
        joined && !was_in_call && self.is_video && !self.cam_enabled
    }

    pub fn refused(&mut self, code: i64, reason: String) {
        self.is_waiting_for_answer = false;
        self.state_label = "Không thể thực hiện cuộc gọi".into();
        self.error_code = Some(code);
        self.error_reason = Some(reason);
    }

    /// The call was answered, with the camera on or off.
    pub fn answered(&mut self, cam_enabled: bool) {
        self.is_incoming_ringing = false;
        self.quick_reply_popover_open = false;
        self.cam_enabled = cam_enabled;
        self.state_label = ANSWERING.into();
    }

    /// Try a call again that failed.
    pub fn retry(&mut self, cam_enabled: bool, now: Instant) {
        self.error_code = None;
        self.error_reason = None;
        self.started_at = now;
        self.cam_enabled = cam_enabled;
        self.state_label = connecting_label(self.is_video).into();
    }

    /// Turn the camera on or off. Returns whether that worked.
    pub fn turn_camera(&mut self, readiness: impl FnOnce() -> CameraReadiness) -> bool {
        if !self.cam_enabled {
            if readiness() != CameraReadiness::Ready {
                return false;
            }
            self.is_video = true;
        }
        self.cam_enabled = !self.cam_enabled;
        true
    }

    /// Somebody was asked to join: they are shown at once.
    pub fn invited(&mut self, name: &str) -> String {
        if !self.partner_name.contains(name) {
            self.partner_name = format!("{}, {name}", self.partner_name);
        }
        format!("Đã gửi lời mời gọi nhóm tới {name}")
    }

    pub fn dial(&self, origin: AccountStamp) -> WorkerCmd {
        WorkerCmd::StartCall {
            origin,
            partner_id: self.partner_id.clone(),
            partner_name: self.partner_name.clone(),
            partner_avatar: None,
            is_video: self.is_video,
            is_group: self.is_group,
        }
    }

    /// Tell the engine which of microphone and camera are on.
    pub fn media_state(&self, origin: AccountStamp) -> WorkerCmd {
        WorkerCmd::SetCallMediaState { origin, is_on_mic: !self.mic_muted, is_on_cam: self.cam_enabled }
    }

    pub fn title(&self) -> String {
        let kind = match (self.is_group, self.is_video) {
            (true, _) => "Video Call nhóm",
            (false, true) => "Zalo Video Call",
            (false, false) => "Zalo Voice Call",
        };
        format!("{kind} — {}", self.partner_name)
    }

    /// Whether the window has a stage for pictures. Otherwise it shows the other person alone.
    pub fn has_stage(&self) -> bool {
        self.is_live() && (self.is_video || self.is_group)
    }

    /// How long the call takes, or rings, as minutes and seconds.
    pub fn timer(&self, now: Instant) -> String {
        let seconds = now.saturating_duration_since(self.started_at).as_secs();
        format!("{:02}:{:02}", seconds / 60, seconds % 60)
    }

    /// The kind of the call, below the name of the other person.
    pub fn subtitle(&self) -> &'static str {
        match (self.is_incoming_ringing, self.is_video || self.is_group) {
            (true, true) => "Cuộc gọi video đến",
            (true, false) => "Cuộc gọi thoại đến",
            (false, true) => "Đang gọi video…",
            (false, false) => "Đang gọi thoại…",
        }
    }

    /// Why there is no call, as short as the banner for it.
    pub fn error(&self) -> Option<&str> {
        let reason = self.error_reason.as_deref()?;
        Some(reason.strip_prefix("Lỗi khởi tạo cuộc gọi (401): ").unwrap_or(reason))
    }

    /// Picture of the other person or the group.
    pub fn picture(&self, threads: &[Thread]) -> Option<String> {
        let same_id = |thread: &&Thread| !self.partner_id.is_empty() && thread.id == self.partner_id;
        let thread = threads.iter().find(same_id);
        thread.or_else(|| threads.iter().find(|thread| thread.name == self.partner_name))?.avatar.clone()
    }

    /// Whether the person at `place` in [`Self::people`] speaks now.
    pub fn speaks(&self, place: usize, microphone: u32, remote: bool) -> bool {
        match place {
            0 => !self.mic_muted && microphone > SPEAKS,
            1 => remote,
            _ => false,
        }
    }

    /// Name and picture of everybody in a call of several people, the user first.
    pub fn people(&self, me: &Me, threads: &[Thread], members: Option<&[SidebarMember]>) -> Vec<Person> {
        let shown = if me.name.trim().is_empty() { "Tôi" } else { me.name.trim() };
        let mut people = vec![(format!("{shown} (Bạn)"), me.avatar.map(str::to_owned))];
        for name in self.partner_name.split(',').map(str::trim).filter(|name| !name.is_empty() && !me.is_named(name)) {
            let wanted = name.to_lowercase();
            let known = threads.iter().find(|thread| !thread.is_group && thread.name.to_lowercase().contains(&wanted));
            people.push((name.to_owned(), known.and_then(|thread| thread.avatar.clone())));
        }
        let add = |people: &mut Vec<Person>, name: &str, avatar: Option<String>| {
            if !me.is_named(name) && !people.iter().any(|(known, _)| known == name) {
                people.push((name.to_owned(), avatar));
            }
        };
        if people.len() < 3 {
            for member in members.unwrap_or_default().iter().filter(|member| member.id != me.uin) {
                add(&mut people, &member.name, member.avatar.clone());
            }
        }
        let group_picture = if people.len() < 3 { self.picture(threads) } else { None };
        if let Some(rest) = group_picture.as_deref().and_then(|picture| picture.strip_prefix("multi:")) {
            for (name, url) in rest.split(';').filter_map(|part| part.split_once('|')) {
                let (name, url) = (name.trim(), url.trim());
                if !name.is_empty() {
                    add(&mut people, name, (!url.is_empty()).then(|| url.to_owned()));
                }
            }
        }
        if people.len() < 2 {
            people.push(("Thành viên 1".to_owned(), None));
        }
        people
    }

    /// The members of the group who can still be asked to join.
    pub fn invitable<'a>(&self, uin: &str, people: &[Person], members: &'a [SidebarMember]) -> Vec<&'a SidebarMember> {
        let query = crate::vn_search::NameQuery::new(&self.invite_search_query);
        let is_free = |member: &&SidebarMember| {
            member.id != uin && !people.iter().any(|(name, _)| *name == member.name) && query.matches(&member.name)
        };
        members.iter().filter(is_free).collect()
    }
}

/// Name and picture of somebody in a call.
pub type Person = (String, Option<String>);

/// The user, as the others see them.
pub struct Me<'a> {
    pub uin: &'a str,
    pub name: &'a str,
    pub avatar: Option<&'a str>,
}

impl Me<'_> {
    /// Whether `name` is the user: the whole name, or at least two words of it.
    fn is_named(&self, name: &str) -> bool {
        let (name, mine) = (name.trim().to_lowercase(), self.name.trim().to_lowercase());
        if name.is_empty() || mine.is_empty() {
            return false;
        }
        let words: Vec<&str> = mine.split_whitespace().collect();
        name == mine
            || (name.split_whitespace().count() >= 2 && name.split_whitespace().all(|word| words.contains(&word)))
    }
}

/// Size of the ring around a picture that beats while a call is connected, from 0 to 1.
pub fn beat(since_start: Duration, place: usize) -> f32 {
    ((since_start.as_secs_f32() * 2.6 + place as f32).sin() * 0.5 + 0.5).clamp(0.0, 1.0)
}

/// Answer the call with this id, or refuse it.
pub fn answer(origin: AccountStamp, call_id: Option<i64>, accept: bool, cam_start_off: bool) -> WorkerCmd {
    WorkerCmd::AnswerCall { origin, call_id, accept, cam_start_off }
}
