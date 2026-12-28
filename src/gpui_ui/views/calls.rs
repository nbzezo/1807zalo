//! The call of the signed-in account: follows the engine and owns the window it is shown in.

use gpui::{
    size, AnyWindowHandle, App, AppContext, Context, Entity, EventEmitter, WeakEntity, WindowBounds, WindowOptions,
};
use gpui_component::Root;

use super::call_window::CallWindow;
use super::chat::send;
use super::workspace::Workspace;
use crate::account_bind;
use crate::account_manager::AccountStamp;
use crate::app_core::events::GuiEvent;
use crate::app_core::model::calls::{
    self, camera_at_ring, ActiveCall, Callee, CameraReadiness, Me, Person, LOCAL_VIDEO, REMOTE_VIDEOS,
    SECOND_REMOTE_VIDEO,
};
use crate::app_core::settings::AppSettings;
use crate::app_core::worker::WorkerCmd;
use crate::chat::SidebarMember;
use crate::gpui_ui::main_window::has_desktop;
use crate::gpui_ui::pictures;
use crate::media;
use crate::ringback::Ringback;
use crate::ui_core::call_layout;

pub enum CallsEvent {
    Told(String),
    /// Somebody calls: the main window has to be seen.
    Rings,
}

pub struct Calls {
    pub(super) settings: Entity<AppSettings>,
    /// The main screen, whose account the calls belong to.
    page: Option<WeakEntity<Workspace>>,
    active: Option<ActiveCall>,
    /// Id the engine gave the call that rings.
    ringing: Option<i64>,
    /// A call for the account that is being opened.
    early: Option<GuiEvent>,
    window: Option<AnyWindowHandle>,
    /// The window is being opened or closed.
    turning: bool,
    /// The app is locked.
    locked: bool,
    /// What the user hears until the call is answered.
    ringback: Option<Ringback>,
}

impl EventEmitter<CallsEvent> for Calls {}

impl Calls {
    pub fn new(settings: Entity<AppSettings>, locked: bool) -> Self {
        Self {
            settings,
            page: None,
            active: None,
            ringing: None,
            early: None,
            window: None,
            turning: false,
            locked,
            ringback: None,
        }
    }

    pub fn active(&self) -> Option<&ActiveCall> {
        self.active.as_ref()
    }

    /// Whether there is a call, not only the reason why there is none.
    pub fn is_live(&self) -> bool {
        self.active.as_ref().is_some_and(ActiveCall::is_live)
    }

    /// The window of the call, for tests.
    pub fn window(&self) -> Option<AnyWindowHandle> {
        self.window
    }

    /// Another main screen is shown, which may be that of the same account.
    pub fn follow(&mut self, page: &Entity<Workspace>) {
        self.page = Some(page.downgrade());
    }

    /// Nobody is signed in any more: a call cannot go on without a window to end it in.
    pub fn leave(&mut self, cx: &mut Context<Self>) {
        self.hang_up(cx);
        self.page = None;
    }

    fn page(&self) -> Option<Entity<Workspace>> {
        self.page.as_ref()?.upgrade()
    }

    fn origin(&self, cx: &App) -> Option<AccountStamp> {
        Some(self.page()?.read(cx).stamp())
    }

    /// Show no call any more, without telling the engine.
    pub fn drop_call(&mut self, cx: &mut Context<Self>) {
        self.active = None;
        self.ringing = None;
        forget_pictures(true, cx);
        self.changed(cx);
    }

    /// The call that came for an account while it was being opened, once that is done.
    pub fn take_early(&mut self) -> Option<GuiEvent> {
        self.early.take()
    }

    /// Follow the engine. The reason why a call failed stays to be read.
    pub fn came(&mut self, event: GuiEvent, switching: bool, cx: &mut Context<Self>) {
        match event {
            GuiEvent::CallStateChanged(state) if state == "free" => {
                self.early = None;
                forget_pictures(true, cx);
                if self.is_live() {
                    self.active = None;
                }
            }
            GuiEvent::CallStateChanged(state) => {
                if self.active.as_mut().is_some_and(|call| call.follow(&state)) {
                    self.send_media_state(cx);
                }
            }
            GuiEvent::IncomingCall { ref origin, .. } if self.origin(cx).as_ref() != Some(origin) => {
                let shown = self.page().map(|page| page.read(cx).account().uin.clone());
                if switching && shown.as_ref() != Some(&origin.uin) {
                    self.early = Some(event);
                }
                return;
            }
            GuiEvent::IncomingCall { call_id, caller_id, caller_name, is_video, is_group, .. } => {
                let known = self.page().and_then(|page| page.read(cx).name_of(&caller_id));
                let camera = is_video && {
                    let (_, cameras, looking) = media::list_media_devices_nonblocking(false);
                    camera_at_ring(true, media::is_ffmpeg_available(), &cameras, looking)
                };
                let caller = Callee { id: caller_id, name: known.unwrap_or(caller_name), is_video, is_group };
                self.active = Some(ActiveCall::ringing(caller, camera, cx.background_executor().now()));
                self.ringing = Some(call_id);
                cx.emit(CallsEvent::Rings);
            }
            GuiEvent::CallRejected { code, reason } => {
                if let Some(call) = &mut self.active {
                    call.refused(code, reason);
                }
            }
            _ => return,
        }
        self.changed(cx);
    }

    /// Call somebody. `label` is what the window says at first.
    pub fn start(&mut self, callee: Callee, label: &str, cx: &mut Context<Self>) {
        let Some(origin) = self.origin(cx).filter(|_| self.may_send(cx)) else { return };
        let camera = callee.is_video && self.camera(true, cx) == CameraReadiness::Ready;
        let call = ActiveCall::dialing(callee, label, camera, cx.background_executor().now());
        send(call.dial(origin));
        self.active = Some(call);
        self.changed(cx);
    }

    fn may_send(&mut self, cx: &mut Context<Self>) -> bool {
        let may = account_bind::send_allowed(self.is_switching(cx));
        if !may {
            cx.emit(CallsEvent::Told("Đang chuyển tài khoản…".to_owned()));
        }
        may
    }

    fn is_switching(&self, cx: &App) -> bool {
        self.page().is_some_and(|page| page.read(cx).switching)
    }

    /// Whether the camera can be used. The user is told when it cannot.
    fn camera(&self, starting: bool, cx: &mut Context<Self>) -> CameraReadiness {
        let has_ffmpeg = media::is_ffmpeg_available();
        let cameras = if has_ffmpeg { media::list_media_devices(false).1 } else { Vec::new() };
        let readiness = CameraReadiness::of(has_ffmpeg, &cameras);
        if readiness == CameraReadiness::NoCameraDevice {
            let _ = media::list_media_devices_nonblocking(true);
        }
        if let Some(problem) = readiness.problem(starting) {
            cx.emit(CallsEvent::Told(problem.to_owned()));
        }
        readiness
    }

    fn send_media_state(&self, cx: &App) {
        if let (Some(call), Some(origin)) = (&self.active, self.origin(cx)) {
            send(call.media_state(origin));
        }
    }

    /// Change what the window shows of the call.
    pub(super) fn change(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut ActiveCall)) {
        if let Some(call) = &mut self.active {
            change(call);
            cx.notify();
        }
    }

    /// Take the call that rings, with the camera if it is a video call and `camera` says so.
    pub fn accept(&mut self, camera: bool, cx: &mut Context<Self>) {
        let Some(is_video) = self.ringing_call().map(|call| call.is_video) else { return };
        let camera_on = is_video && camera && self.camera(true, cx) == CameraReadiness::Ready;
        if let Some(origin) = self.origin(cx) {
            send(calls::answer(origin, self.ringing, true, is_video && !camera_on));
        }
        self.change(cx, |call| call.answered(camera_on));
    }

    /// Refuse the call that rings.
    pub fn decline(&mut self, cx: &mut Context<Self>) {
        if self.ringing_call().is_none() {
            return;
        }
        if let Some(origin) = self.origin(cx) {
            send(calls::answer(origin, self.ringing, false, false));
        }
        self.drop_call(cx);
    }

    /// Refuse the call that rings, and write `text` to the caller.
    pub fn reply(&mut self, text: String, cx: &mut Context<Self>) {
        let Some(to_id) = self.ringing_call().map(|call| call.partner_id.clone()) else { return };
        let sends = account_bind::send_allowed(self.is_switching(cx));
        if let Some(origin) = self.origin(cx) {
            send(calls::answer(origin.clone(), self.ringing, false, false));
            if sends {
                let mentions = Vec::new();
                send(WorkerCmd::SendMessage { origin, client_id: None, to_id, text, is_group: false, mentions });
            }
        }
        cx.emit(CallsEvent::Told(calls::replied(sends).to_owned()));
        self.drop_call(cx);
    }

    fn ringing_call(&self) -> Option<&ActiveCall> {
        self.active.as_ref().filter(|call| call.is_incoming_ringing && call.is_live())
    }

    /// End the call, or put away why there is none.
    pub fn hang_up(&mut self, cx: &mut Context<Self>) {
        if self.active.is_some() {
            send(WorkerCmd::EndCall);
            self.drop_call(cx);
        }
    }

    /// The button on the lock screen: refuse the call that rings, or end the one that goes on.
    pub fn stop(&mut self, cx: &mut Context<Self>) {
        if self.ringing_call().is_some() {
            self.decline(cx);
        } else {
            self.hang_up(cx);
        }
    }

    /// Call again after it failed.
    pub fn retry(&mut self, cx: &mut Context<Self>) {
        let Some(is_video) = self.active.as_ref().filter(|call| !call.is_live()).map(|call| call.is_video) else {
            return;
        };
        let Some(origin) = self.origin(cx).filter(|_| self.may_send(cx)) else { return };
        forget_pictures(false, cx);
        let camera = is_video && self.camera(true, cx) == CameraReadiness::Ready;
        let now = cx.background_executor().now();
        self.change(cx, |call| {
            call.retry(camera, now);
            send(call.dial(origin));
        });
    }

    /// Whether the call goes on, so that its microphone and camera can be switched.
    fn goes_on(&self) -> bool {
        self.active.as_ref().is_some_and(|call| call.is_live() && !call.is_incoming_ringing)
    }

    pub fn toggle_microphone(&mut self, cx: &mut Context<Self>) {
        if self.goes_on() {
            self.change(cx, |call| call.mic_muted = !call.mic_muted);
            self.send_media_state(cx);
        }
    }

    pub fn toggle_camera(&mut self, cx: &mut Context<Self>) {
        let Some(turns_on) = self.active.as_ref().filter(|_| self.goes_on()).map(|call| !call.cam_enabled) else {
            return;
        };
        let readiness = if turns_on { self.camera(false, cx) } else { CameraReadiness::Ready };
        if self.active.as_mut().is_some_and(|call| call.turn_camera(|| readiness)) {
            if !turns_on {
                pictures::drop_picture(LOCAL_VIDEO, cx);
            }
            self.send_media_state(cx);
            cx.notify();
        }
    }

    pub(super) fn invite(&mut self, id: String, name: &str, cx: &mut Context<Self>) {
        let Some(origin) = self.origin(cx) else { return };
        send(WorkerCmd::InviteGroupCallMembers { origin, user_ids: vec![id] });
        let told = self.active.as_mut().map(|call| call.invited(name));
        if let Some(told) = told {
            cx.emit(CallsEvent::Told(told));
        }
        cx.notify();
    }

    pub(super) fn set_gain(&self, percent: u32, cx: &mut Context<Self>) {
        self.settings.update(cx, |settings, cx| {
            settings.mic_gain_percent = percent;
            media::set_mic_gain_percent(percent);
            settings.save();
            cx.notify();
        });
        cx.notify();
    }

    /// Name and picture of the user.
    pub(super) fn me(&self, cx: &App) -> (String, Option<String>) {
        let Some(page) = self.page() else { return Default::default() };
        let account = page.read(cx).account();
        (account.name.clone(), account.avatar.clone())
    }

    /// Picture of the other person or the group.
    pub(super) fn picture(&self, call: &ActiveCall, cx: &App) -> Option<String> {
        call.picture(&self.page()?.read(cx).data.threads)
    }

    /// The members of the group who can still be asked to join.
    pub(super) fn invitable(&self, call: &ActiveCall, people: &[Person], cx: &App) -> Vec<SidebarMember> {
        let Some(page) = self.page() else { return Vec::new() };
        let page = page.read(cx);
        let members = page.data.group_members_map.get(&call.partner_id).map_or(&[][..], Vec::as_slice);
        call.invitable(&page.account().uin, people, members).into_iter().cloned().collect()
    }

    /// The app was locked or opened again: the window of the call is not shown over the lock.
    pub fn set_locked(&mut self, locked: bool, cx: &mut Context<Self>) {
        self.locked = locked;
        self.changed(cx);
    }

    /// Everybody in the call, if there may be more than two.
    pub(super) fn people(&self, cx: &mut App) -> Vec<Person> {
        let Some(call) = &self.active else { return Vec::new() };
        if !call.is_group && pictures::kept(SECOND_REMOTE_VIDEO, cx).is_none() {
            return Vec::new();
        }
        let Some(page) = self.page() else { return Vec::new() };
        let page = page.read(cx);
        let account = page.account();
        let me = Me { uin: &account.uin, name: &account.name, avatar: account.avatar.as_deref() };
        let members = page.data.group_members_map.get(&call.partner_id);
        call.people(&me, &page.data.threads, members.map(Vec::as_slice))
    }

    fn changed(&mut self, cx: &mut Context<Self>) {
        let group = self.active.as_ref().filter(|call| call.is_group).map(|call| call.partner_id.clone());
        if let (Some(group), Some(page)) = (group, self.page()) {
            page.update(cx, |page, _| page.know_members(&group));
        }
        let waits = self.active.as_ref().is_some_and(|call| call.is_waiting_for_answer);
        if !waits {
            self.ringback = None;
        } else if self.ringback.is_none() && has_desktop(cx) {
            self.ringback = Some(Ringback::start());
        }
        self.follow_window(cx);
        cx.notify();
    }

    /// Open the window for a call, or close it when there is none.
    fn follow_window(&mut self, cx: &mut Context<Self>) {
        let wanted = self.active.is_some() && !self.locked;
        if self.turning || wanted == self.window.is_some() {
            return;
        }
        self.turning = true;
        let calls = cx.weak_entity();
        let before = self.window.take();
        cx.defer(move |cx| {
            if let Some(window) = before {
                let _ = window.update(cx, |_, window, _| window.remove_window());
                let _ = calls.update(cx, |calls, cx| calls.turned(None, cx));
            } else {
                open_window(calls, cx);
            }
        });
    }

    fn turned(&mut self, window: Option<AnyWindowHandle>, cx: &mut Context<Self>) {
        self.window = window;
        self.turning = false;
        self.follow_window(cx);
    }
}

fn forget_pictures(own_too: bool, cx: &mut App) {
    for key in REMOTE_VIDEOS.into_iter().chain(own_too.then_some(LOCAL_VIDEO)) {
        pictures::drop_picture(key, cx);
    }
}

/// Show the call in a window of its own. Without one nobody could end the call, so it ends here.
fn open_window(calls: WeakEntity<Calls>, cx: &mut App) {
    let shown = calls.upgrade().and_then(|calls| {
        let call = calls.read(cx).active.as_ref()?;
        Some((call.title(), call_layout::window_size(call.is_video || call.is_group)))
    });
    let Some((title, (width, height))) = shown else {
        let _ = calls.update(cx, |calls, cx| calls.turned(None, cx));
        return;
    };
    let zoom = calls.upgrade().map_or(1.0, |calls| calls.read(cx).settings.read(cx).normalized_font_scale());
    let scaled = |(width, height): (f32, f32)| size(gpui::px(width * zoom), gpui::px(height * zoom));
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::centered(None, scaled((width, height)), cx)),
        window_min_size: Some(scaled(call_layout::MIN_SIZE)),
        titlebar: Some(gpui::TitlebarOptions { title: Some(title.into()), ..Default::default() }),
        ..WindowOptions::default()
    };
    let owner = calls.clone();
    let opened = cx.open_window(options, move |window, cx| {
        let view = cx.new(|cx| CallWindow::new(owner, window, cx));
        cx.new(|cx| Root::new(view, window, cx))
    });
    cx.spawn(async move |cx| {
        let window = match opened.await {
            Ok(window) => Some(AnyWindowHandle::from(window)),
            Err(error) => {
                crate::logger::log_error("gpui::call_window", &format!("{error:#}"));
                None
            }
        };
        let failed = window.is_none();
        let taken = calls.update(cx, |calls, cx| {
            if failed {
                calls.stop(cx);
                cx.emit(CallsEvent::Told("Không mở được cửa sổ cuộc gọi.".to_owned()));
            }
            calls.turned(window, cx);
        });
        if let (Err(_), Some(window)) = (taken, window) {
            let _ = window.update(cx, |_, window, _| window.remove_window());
        }
    })
    .detach();
}
