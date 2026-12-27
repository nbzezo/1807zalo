//! "Tự động hóa & Script" of the conversation info panel: the scripts of a conversation, their
//! editor and log. Also runs the scripts that new messages start.

use std::ops::Not;

use gpui::prelude::FluentBuilder;
use gpui::{
    div, AnyElement, App, AppContext, Context, Div, Entity, Focusable, IntoElement, ParentElement, Styled,
    Subscription, Window,
};
use gpui_component::input::{InputEvent, InputState, Textarea, TextareaState};
use gpui_component::ActiveTheme;
use gpui_component::Sizable;

use super::group_workspace::{ends, icon_press, text_press};
use super::workspace::{Workspace, WorkspaceEvent};
use crate::account_bind::result_applies;
use crate::account_manager::account_epoch;
use crate::account_reset::BEING_WIPED;
use crate::app_core::model::thread_scripts::{self as model, ScriptNews, ThreadScripts, Tried, TryOut};
use crate::chat::ChatMessage;
use crate::gpui_ui::components::check_box::check_box;
use crate::gpui_ui::components::field::TextField;
use crate::gpui_ui::components::form_button::FormButton;
use crate::gpui_ui::components::paint::{spinner, SPINNER};
use crate::gpui_ui::components::select::Select;
use crate::gpui_ui::text::{icon, sign, written, TextRoleExt};
use crate::gpui_ui::theme::{palette, pt, transparent};
use crate::script_panel::ScriptPanel;
use crate::store::{db_path_for_account, MessageStore};
use crate::store_reads::{self, StoreRead, StoreReadKind};
use crate::store_writes::{self, StoreWriteKind};
use crate::thread_script::{builtin_templates, ThreadScript};
use crate::ui_core::lucide;
use crate::ui_core::type_scale::TextRole;

/// Lines of the code at first, and before it scrolls.
const CODE_LINES: (usize, usize) = (12, 400);
const GAP: f32 = 6.0;
const TRIGGER_WIDTH: f32 = 130.0;
const ARG_WIDTH: f32 = 90.0;
/// Told when a script wants to send but the login ended.
const NO_LOGIN: &str = "Phiên đăng nhập đã hết hạn. Hãy đăng nhập lại để gửi tin.";

/// The fields of the editor of one conversation. Another one gets its own, so undo never brings its
/// code back here.
struct Fields {
    thread_id: String,
    name: Entity<InputState>,
    arg: Entity<InputState>,
    code: Entity<TextareaState>,
    arg_hint: &'static str,
    /// Name, argument and code as the fields show them.
    shown: [String; 3],
    _subscriptions: [Subscription; 3],
}

#[derive(Default)]
pub(super) struct ScriptWork {
    pub model: ThreadScripts,
    fields: Option<Fields>,
}

fn texts(panel: &mut ScriptPanel) -> [&mut String; 3] {
    [&mut panel.name, &mut panel.arg, &mut panel.code]
}

impl Workspace {
    /// The scripts of the conversations.
    pub fn thread_scripts(&self) -> &ThreadScripts {
        &self.script_work.model
    }

    /// The field of the code of the conversation that was drawn last.
    pub fn script_code_field(&self) -> Option<&Entity<TextareaState>> {
        self.script_work.fields.as_ref().map(|fields| &fields.code)
    }

    /// The field of the name of its script.
    pub fn script_name_field(&self) -> Option<&Entity<InputState>> {
        self.script_work.fields.as_ref().map(|fields| &fields.name)
    }

    fn read_scripts(&mut self, thread_id: &str, cx: &mut Context<Self>) {
        if self.wiping {
            return;
        }
        let Some(asked) = self.script_work.model.read_due(thread_id) else { return };
        let StoreReadKind::ThreadScripts { ticket, .. } = asked else { return };
        let id = thread_id.to_owned();
        let read = move |store: &mut MessageStore| store_reads::run(asked, store, "");
        self.on_store("gpui::thread_scripts", read, cx, move |view, read, cx| {
            let read = match read {
                Ok(StoreRead::ThreadScripts { scripts, logs, .. }) => Ok((scripts, logs)),
                Ok(_) => return,
                Err(error) => Err(error),
            };
            view.script_work.model.came(&id, ticket, read);
            cx.notify();
        });
    }

    fn write_script(&mut self, kind: StoreWriteKind, cx: &mut Context<Self>) {
        if self.wiping {
            return cx.emit(WorkspaceEvent::Told(BEING_WIPED.to_owned()));
        }
        let StoreWriteKind::Script(change) = kind.clone() else { return };
        let write = move |store: &mut MessageStore| store_writes::run(&kind, store).map(drop);
        self.on_store("gpui::thread_script", write, cx, move |view, stored, cx| {
            if let Err(error) = &stored {
                crate::logger::log_error("gpui::thread_script", error);
            }
            match view.script_work.model.written(&change, stored.is_ok()) {
                Some((told, true)) => cx.emit(WorkspaceEvent::Failed(told)),
                Some((told, false)) => cx.emit(WorkspaceEvent::Told(told)),
                None => {}
            }
            cx.notify();
        });
    }

    /// Take the word an input method is still putting together: the fields do not report it before
    /// it is done.
    fn take_marked_script(&mut self, cx: &App) {
        let work = &mut self.script_work;
        let Some(fields) = &mut work.fields else { return };
        let Some(panel) = work.model.panel_mut(&fields.thread_id) else { return };
        let (name, arg, code) = (fields.name.read(cx), fields.arg.read(cx), fields.code.read(cx));
        let marked = [
            name.is_composing().then(|| name.value()),
            arg.is_composing().then(|| arg.value()),
            code.is_composing().then(|| code.value()),
        ];
        for ((text, shown), marked) in texts(panel).into_iter().zip(&mut fields.shown).zip(marked) {
            if let Some(marked) = marked.filter(|_| text == shown) {
                *text = marked.to_string();
                shown.clone_from(text);
            }
        }
    }

    fn script_typed(&mut self, thread_id: &str, place: usize, text: String, cx: &mut Context<Self>) {
        let work = &mut self.script_work;
        let Some(fields) = work.fields.as_mut().filter(|fields| fields.thread_id == thread_id) else { return };
        let Some(panel) = work.model.panel_mut(thread_id) else { return };
        fields.shown[place].clone_from(&text);
        *texts(panel)[place] = text;
        cx.notify();
    }

    /// Show the panel of `thread_id`, with fields that hold what it holds.
    fn sync_script_fields(&mut self, thread_id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.take_marked_script(cx);
        self.script_work.model.show(thread_id);
        if self.script_work.fields.as_ref().is_none_or(|fields| fields.thread_id != thread_id) {
            let name = cx.new(|cx| InputState::new(window, cx).placeholder(model::NAME_HINT));
            let arg = cx.new(|cx| InputState::new(window, cx));
            let code = cx.new(|cx| {
                let field = TextareaState::new(window, cx).auto_grow(CODE_LINES.0, CODE_LINES.1);
                field.placeholder(model::CODE_HINT)
            });
            let typed = |place: usize| {
                let id = thread_id.to_owned();
                move |view: &mut Self, field: Entity<InputState>, event: &InputEvent, cx: &mut Context<Self>| {
                    if matches!(event, InputEvent::Change) {
                        let text = field.read(cx).value().to_string();
                        view.script_typed(&id, place, text, cx);
                    }
                }
            };
            let id = thread_id.to_owned();
            let coded = cx.subscribe(&code, move |view, field, event, cx| {
                if matches!(event, InputEvent::Change) {
                    let text = field.read(cx).value().to_string();
                    view.script_typed(&id, 2, text, cx);
                }
            });
            let subscriptions = [cx.subscribe(&name, typed(0)), cx.subscribe(&arg, typed(1)), coded];
            self.script_work.fields = Some(Fields {
                thread_id: thread_id.to_owned(),
                name,
                arg,
                code,
                arg_hint: "",
                shown: Default::default(),
                _subscriptions: subscriptions,
            });
        }
        let work = &mut self.script_work;
        let (Some(fields), Some(panel)) = (&mut work.fields, work.model.panel_mut(thread_id)) else { return };
        let hint = model::trigger_arg_hint(&panel.trigger).unwrap_or_default();
        if fields.arg_hint != hint {
            fields.arg_hint = hint;
            fields.arg.update(cx, |field, cx| field.set_placeholder(hint, window, cx));
        }
        let [name, arg, code] = texts(panel).map(|text| text.clone());
        if fields.shown[0] != name {
            fields.name.update(cx, |field, cx| field.set_value(name.clone(), window, cx));
        }
        if fields.shown[1] != arg {
            fields.arg.update(cx, |field, cx| field.set_value(arg.clone(), window, cx));
        }
        if fields.shown[2] != code {
            fields.code.update(cx, |field, cx| field.set_value(code.clone(), window, cx));
        }
        fields.shown = [name, arg, code];
    }

    /// Whether a script may run now, which the user is told if not.
    fn may_run_script(&self, cx: &mut Context<Self>) -> bool {
        if self.wiping {
            cx.emit(WorkspaceEvent::Told(BEING_WIPED.to_owned()));
        }
        !self.wiping && !self.is_switching(cx)
    }

    fn try_script(&mut self, script: Option<TryOut>, cx: &mut Context<Self>) {
        let Some(script) = script else { return };
        let (origin, threads) = (self.stamp(), self.data.threads.clone());
        let uin = origin.uin.clone();
        let tried = cx.background_executor().spawn(async move { model::run_try_out(script, &uin, &threads) });
        cx.spawn(async move |view, cx| {
            let tried = tried.await;
            let _ = view.update(cx, |view, cx| {
                if result_applies(&origin, &view.account.uin, account_epoch()) {
                    view.script_tried(tried, cx);
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn script_tried(&mut self, tried: Tried, cx: &mut Context<Self>) {
        let Tried { thread_id, output, outbox, toasts, logs } = tried;
        if !outbox.is_empty() && self.stored_only {
            cx.emit(WorkspaceEvent::Warned(NO_LOGIN.to_owned()));
        } else if !outbox.is_empty() && self.may_run_script(cx) {
            for send in model::sends(outbox, &self.stamp(), &self.data.threads) {
                super::chat::send(send);
            }
        }
        toasts.into_iter().for_each(|text| cx.emit(WorkspaceEvent::Told(text)));
        self.script_work.model.ran(&thread_id, output, logs, &self.data.threads);
        self.group_work.model.may_have_changed(&thread_id);
        cx.notify();
    }

    /// Run the scripts that new messages start.
    pub(super) fn run_message_scripts(&mut self, came: Vec<(String, Vec<ChatMessage>)>, cx: &mut Context<Self>) {
        if came.is_empty() || self.wiping {
            return;
        }
        let gate = move |store: &mut MessageStore| {
            let with_scripts = came.into_iter().filter(|(id, _)| store.thread_has_message_scripts(id));
            Ok(with_scripts.collect::<Vec<_>>())
        };
        let origin = self.stamp();
        self.on_store("gpui::script_gate", gate, cx, move |view, came, cx| {
            let Ok(came) = came else { return };
            let current = result_applies(&origin, &view.account.uin, account_epoch());
            if came.is_empty() || !current || view.switching || view.wiping {
                return;
            }
            let threads = std::sync::Arc::new(view.data.threads.clone());
            cx.spawn(async move |view, cx| {
                for (id, fresh) in came {
                    let (origin, threads, thread_id) = (origin.clone(), threads.clone(), id.clone());
                    let run = cx.background_executor().spawn(async move {
                        let (mut news, db) = (Vec::new(), db_path_for_account(&origin.uin));
                        model::run_on_messages(&db, &origin, &thread_id, &threads, &fresh, |new| news.push(new));
                        news
                    });
                    let news = run.await;
                    let told = view.update(cx, |view, cx| {
                        for new in news {
                            match new {
                                ScriptNews::Toast(text) => cx.emit(WorkspaceEvent::Told(text)),
                                ScriptNews::Logged => view.script_logged(&id, cx),
                            }
                        }
                    });
                    if told.is_err() {
                        return;
                    }
                }
            })
            .detach();
        });
    }

    /// A script ran in a conversation: its log changed, and it may have written the note.
    pub(super) fn script_logged(&mut self, thread_id: &str, cx: &mut Context<Self>) {
        self.script_work.model.may_have_changed(thread_id);
        self.group_work.model.may_have_changed(thread_id);
        cx.notify();
    }

    fn script_row(&self, script: &ThreadScript, thread_id: &str, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let (script_id, on, id) = (script.id, script.enabled, thread_id.to_owned());
        let key = |part: &'static str| (part, script_id as u64);
        let name = crate::text_norm::nfc(&script.name).into_owned();
        let flip =
            Self::on_click(cx, move |view, _, cx| view.write_script(model::enable(&id, script_id, on.not()), cx));
        let flip = check_box(key("script-on"), name.clone(), on, None, flip, window, cx);
        let (role, ink) = if on { (TextRole::Label, pal.text_primary) } else { (TextRole::Caption, pal.text_muted) };
        let trigger = div().flex_none().role_text(TextRole::Caption).text_color(pal.text_muted);
        let trigger = trigger.child(format!("· {}", script.trigger));
        let left = div().flex().items_center().gap(pt(8.0)).child(flip.role_text(role).text_color(ink).min_w_0());
        let id = thread_id.to_owned();
        let edit = cx.listener(move |view, _, _, cx| {
            view.take_marked_script(cx);
            view.script_work.model.edit(&id, script_id);
            cx.notify();
        });
        let edit = text_press(key("script-edit"), model::EDIT, pal.primary_hover, None, edit, window, cx);
        let id = thread_id.to_owned();
        let run = cx.listener(move |view, _, _, cx| {
            if view.may_run_script(cx) {
                let script = view.script_work.model.try_out(&id, script_id);
                view.try_script(script, cx);
            }
        });
        let hint = Some(model::TRY_OUT_HINT);
        let run = text_press(key("script-run"), model::TRY_OUT, pal.primary_hover, hint, run, window, cx);
        let id = thread_id.to_owned();
        let delete = cx.listener(move |view, _, _, cx| view.write_script(model::delete(&id, script_id), cx));
        let delete =
            icon_press(key("script-delete"), lucide::X, pal.text_muted, model::DELETE_HINT, delete, window, cx);
        ends(left.child(trigger), div().flex().items_center().gap(pt(8.0)).child(edit).child(run).child(delete))
    }

    fn script_list(&mut self, thread_id: &str, window: &mut Window, cx: &mut Context<Self>) -> Div {
        self.read_scripts(thread_id, cx);
        let pal = palette(cx);
        let small = || div().role_text(TextRole::Caption).text_color(pal.text_muted);
        let scripts = self.script_work.model.scripts(thread_id).to_vec();
        let templates = builtin_templates().into_iter().map(|(template, name, _, _)| {
            let id = thread_id.to_owned();
            let make = FormButton::accent(template, name).role(TextRole::Caption).ink(pal.primary_hover).radius(6.0);
            make.tooltip(format!("Tạo script từ mẫu {template}")).on_click(cx.listener(move |view, _, _, cx| {
                if let Some(write) = model::add_template(&id, template, name) {
                    view.write_script(write, cx);
                }
            }))
        });
        let templates: Vec<_> = templates.collect();
        let top = div().flex().flex_wrap().items_center().gap_x(pt(8.0)).gap_y(pt(GAP));
        let top = top.child(small().child(format!("{} script", scripts.len()))).children(templates);
        let empty = if self.script_work.model.is_loading(thread_id) {
            let wait = div().flex().items_center().gap(pt(8.0));
            Some(wait.child(spinner("script-wait", SPINNER, pal.text_primary)).child(small().child(model::LOADING)))
        } else {
            scripts.is_empty().then(|| small().child(model::NO_SCRIPTS))
        };
        let rows: Vec<_> = scripts.iter().map(|script| self.script_row(script, thread_id, window, cx)).collect();
        div().flex().flex_col().gap(pt(GAP)).child(top).children(empty).children(rows)
    }

    fn script_log(&self, thread_id: &str, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let id = thread_id.to_owned();
        let clear = cx.listener(move |view, _, _, cx| view.write_script(model::clear_log(&id), cx));
        let clear = text_press("script-log-clear", model::CLEAR_LOG, pal.text_muted, None, clear, window, cx);
        let title = div().role_text(TextRole::Label).text_color(pal.text_primary).child(model::LOG);
        let logs = self.script_work.model.logs(thread_id);
        let small = || div().role_text(TextRole::Caption).text_color(pal.text_muted);
        let lines = logs
            .iter()
            .map(model::log_line)
            .map(|(line, failed)| small().when(failed, |el| el.text_color(pal.danger_text)).child(written(line)));
        let log = div().flex().flex_col().gap(pt(GAP)).pt(pt(6.0)).child(ends(title, clear)).children(lines);
        log.children(logs.is_empty().then(|| small().child(model::NO_LOG)))
    }

    fn script_result(&self, thread_id: &str, cx: &App) -> Option<Div> {
        let output = &self.script_work.model.panel(thread_id)?.output;
        let text = || div().role_text(TextRole::Label);
        output.trim().is_empty().not().then(|| {
            let pal = palette(cx);
            let title = text().text_color(pal.text_primary).child(model::RESULT);
            let output = text().text_color(pal.text_secondary).child(written(output.clone()));
            div().flex().flex_col().gap(pt(GAP)).pt(pt(6.0)).child(title).child(output)
        })
    }

    fn save_script(&mut self, thread_id: &str, cx: &mut Context<Self>) {
        self.take_marked_script(cx);
        match self.script_work.model.save(thread_id) {
            Ok(write) => self.write_script(write, cx),
            Err(why) => cx.emit(WorkspaceEvent::Warned(why.to_owned())),
        }
    }

    fn script_editor(&self, thread_id: &str, window: &mut Window, cx: &mut Context<Self>) -> Option<Div> {
        let (pal, fields) = (palette(cx), self.script_work.fields.as_ref()?);
        let panel = self.script_work.model.panel(thread_id)?;
        let stored = panel.editing_id.is_some();
        let label = |text: &'static str| {
            div().flex_none().role_text(TextRole::Label).text_color(pal.text_secondary).child(text)
        };
        let title = if stored { model::EDITING } else { model::WRITING };
        let title = div().role_text(TextRole::Label).text_color(pal.text_primary).child(title);
        let row = || div().flex().items_center().gap(pt(8.0));
        let name = div().flex_1().min_w_0().child(TextField::new(&fields.name, model::NAME).tight());

        let mut triggers = model::TRIGGERS.map(str::to_owned).to_vec();
        if !triggers.contains(&panel.trigger) {
            triggers.push(panel.trigger.clone());
        }
        let chosen = triggers.iter().position(|trigger| *trigger == panel.trigger).unwrap_or_default();
        let (view, id, options) = (cx.weak_entity(), thread_id.to_owned(), triggers.clone());
        let pick = move |at: usize, _: &mut Window, cx: &mut App| {
            let _ = view.update(cx, |view, cx| {
                if let (Some(panel), Some(trigger)) = (view.script_work.model.panel_mut(&id), options.get(at)) {
                    panel.trigger.clone_from(trigger);
                }
                cx.notify();
            });
        };
        let trigger = Select::new("script-trigger", model::TRIGGER, triggers, chosen, TRIGGER_WIDTH, pick);
        let arg = model::trigger_arg_hint(&panel.trigger)
            .map(|hint| div().flex_none().w(pt(ARG_WIDTH)).child(TextField::new(&fields.arg, hint).tight()));
        let old = model::is_old_trigger(&panel.trigger)
            .then(|| div().role_text(TextRole::Caption).text_color(pal.text_muted).child(model::OLD_TRIGGER));

        let focused = fields.code.focus_handle(cx).is_focused(window);
        let code = Textarea::new(&fields.code).xsmall().appearance(false).aria_label("Mã script");
        let code = code.role_text(TextRole::Body).text_color(pal.text_primary);
        let code = code.font_family(cx.theme().mono_font_family.clone());
        let code = div()
            .w_full()
            .px(pt(3.0))
            .py(pt(4.0))
            .bg(pal.bg_input)
            .border(pt(if focused { 1.4 } else { 1.0 }))
            .border_color(if focused { pal.primary } else { pal.border })
            .rounded(pt(8.0))
            .child(code);

        let id = thread_id.to_owned();
        let save = FormButton::accent("script-save", model::SAVE).letter(lucide::SAVE).role(TextRole::Label);
        let save = save.ink(pal.primary_hover).radius(6.0);
        let save = save.on_click(cx.listener(move |view, _, _, cx| view.save_script(&id, cx)));
        let id = thread_id.to_owned();
        let run = FormButton::bare("script-try", model::TRY_OUT).role(TextRole::Label).ink(pal.primary_hover);
        let run = run.edge(pal.border).radius(6.0).on_click(cx.listener(move |view, _, _, cx| {
            if view.may_run_script(cx) {
                view.take_marked_script(cx);
                let script = view.script_work.model.try_draft(&id);
                view.try_script(script, cx);
            }
        }));
        let id = thread_id.to_owned();
        let delete = stored.then(|| {
            let delete = FormButton::bare("script-remove", model::DELETE).letter(lucide::TRASH_2).small();
            delete.role(TextRole::Caption).ink(pal.text_muted).edge(transparent()).on_click(cx.listener(
                move |view, _, _, cx| {
                    if let Some(write) = view.script_work.model.delete_edited(&id) {
                        view.write_script(write, cx);
                    }
                },
            ))
        });
        let id = thread_id.to_owned();
        let back = cx.listener(move |view, _, _, cx| {
            view.take_marked_script(cx);
            view.script_work.model.list(&id);
            cx.notify();
        });
        let back = text_press("script-back", model::BACK, pal.text_muted, None, back, window, cx);
        let buttons = row().flex_wrap().child(save).child(run).children(delete).child(back);
        let editor =
            div().flex().flex_col().gap(pt(GAP)).child(title).child(row().child(label(model::NAME)).child(name));
        let editor = editor.child(row().child(label(model::TRIGGER)).child(trigger).children(arg)).children(old);
        Some(editor.child(code).child(buttons))
    }

    /// Asks whether the script in the editor, which is not stored, is dropped.
    fn script_question(&self, thread_id: &str, cx: &mut Context<Self>) -> Option<Div> {
        if !self.script_work.model.is_asking(thread_id) {
            return None;
        }
        let pal = palette(cx);
        let id = thread_id.to_owned();
        let on_keep = cx.listener(move |view, _, _, cx| {
            view.script_work.model.answer(&id, false);
            cx.notify();
        });
        let id = thread_id.to_owned();
        let on_drop = cx.listener(move |view, _, _, cx| {
            view.script_work.model.answer(&id, true);
            cx.notify();
        });
        let keep = FormButton::plain("script-keep-writing", model::KEEP_WRITING).role(TextRole::Label).radius(6.0);
        let discard = FormButton::danger("script-drop", model::DROP).role(TextRole::Label).radius(6.0);
        let buttons = div().flex().flex_wrap().gap(pt(8.0)).pt(pt(6.0));
        let buttons = buttons.child(keep.on_click(on_keep)).child(discard.on_click(on_drop));
        let question = div().role_text(TextRole::Label).text_color(pal.text_primary).child(model::DROP_QUESTION);
        let about = div().role_text(TextRole::Caption).text_color(pal.text_secondary).child(model::DROP_ABOUT);
        let frame = div().flex().flex_col().p(pt(10.0)).bg(pal.bg_input).rounded(pt(8.0));
        let frame = frame.border(pt(1.0)).border_color(pal.border);
        Some(frame.child(question).child(about).child(buttons))
    }

    /// "Tự động hóa & Script" in the info panel, without the header of the section. `width`: usable
    /// points.
    pub fn scripts_section(
        &mut self,
        thread_id: &str,
        width: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.sync_script_fields(thread_id, window, cx);
        let pal = palette(cx);
        let editing = self.script_work.model.panel(thread_id).is_some_and(|panel| panel.tab == 1);
        let ink = |active: bool| if active { pal.primary_hover } else { pal.text_muted };
        let id = thread_id.to_owned();
        let list = cx.listener(move |view, _, _, cx| {
            view.take_marked_script(cx);
            view.script_work.model.list(&id);
            cx.notify();
        });
        let list = text_press("script-list", model::LIST, ink(!editing), None, list, window, cx);
        let id = thread_id.to_owned();
        let new = cx.listener(move |view, _, _, cx| {
            view.take_marked_script(cx);
            view.script_work.model.write_new(&id);
            cx.notify();
        });
        let new = text_press("script-new", model::NEW, ink(editing), Some(model::NEW_HINT), new, window, cx);
        let title = div().flex().items_center().gap(pt(4.0)).child(icon(lucide::SETTINGS, 12.0)).child(model::TITLE);
        let title = title.role_text(TextRole::Label).text_color(pal.text_primary);
        let dot = sign("·", 10.5).text_color(pal.text_muted);
        let tabs = div().flex().items_center().gap(pt(8.0)).child(new).child(dot).child(list);
        let body = div().flex().flex_col().w(pt(width)).gap(pt(GAP)).child(ends(title, tabs));
        let body = body.children(self.script_question(thread_id, cx));
        let result = self.script_result(thread_id, cx);
        if editing {
            return body.children(self.script_editor(thread_id, window, cx)).children(result).into_any_element();
        }
        let list = self.script_list(thread_id, window, cx);
        body.child(list).children(result).child(self.script_log(thread_id, window, cx)).into_any_element()
    }
}
