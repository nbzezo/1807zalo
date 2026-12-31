//! Cards in a conversation that load more after they are first shown: polls and official accounts.

use super::threads::ThreadDataState;
use crate::account_manager::AccountStamp;
use crate::app_core::worker::WorkerCmd;
use crate::chat::OaRichCard;
use crate::poll::{toggle_choice, PollDetail, PollOption};
use crate::ui_core::poll_card::{PollCardAction, PollPlace};

impl ThreadDataState {
    /// Command that loads the poll at `place`, when it is not known or a newer event came.
    pub fn poll_wanted(&mut self, place: &PollPlace, account: &AccountStamp) -> Option<WorkerCmd> {
        if self.polls.get(&place.poll_id).is_some_and(|state| !state.needs_fetch(place.ts)) {
            return None;
        }
        let state = self.polls.entry(place.poll_id.clone()).or_default();
        state.loading = true;
        state.seen_event_ts = state.seen_event_ts.max(place.ts);
        Some(WorkerCmd::FetchPoll { origin: account.clone(), poll_id: place.poll_id.clone() })
    }

    /// Take over what the user did on the card of a poll. Returns the command that carries it out.
    pub fn poll_action(
        &mut self,
        poll_id: String,
        action: PollCardAction,
        account: &AccountStamp,
    ) -> Option<WorkerCmd> {
        let origin = account.clone();
        let state = self.polls.entry(poll_id.clone()).or_default();
        match action {
            PollCardAction::Fetch => {
                state.loading = true;
                state.error = None;
                return Some(WorkerCmd::FetchPoll { origin, poll_id });
            }
            PollCardAction::Toggle(id) => {
                let detail = state.detail.as_ref()?;
                let current = detail.my_choices(&account.uin);
                toggle_choice(state.draft.get_or_insert(current), id, detail.allow_multi_choices);
            }
            PollCardAction::Submit(option_ids) => {
                state.voting = true;
                return Some(WorkerCmd::VotePoll { origin, poll_id, option_ids });
            }
            PollCardAction::CancelDraft => state.draft = None,
            PollCardAction::End => {}
        }
        None
    }

    pub fn poll_loaded(&mut self, poll_id: String, result: Result<PollDetail, String>) {
        let state = self.polls.entry(poll_id).or_default();
        state.loading = false;
        match result {
            Ok(detail) => {
                state.detail = Some(detail);
                state.error = None;
            }
            // A failed refresh keeps the last good detail on screen.
            Err(e) if state.detail.is_none() => state.error = Some(e),
            Err(_) => {}
        }
    }

    /// A vote was answered. Returns what to tell the user.
    pub fn poll_voted(&mut self, poll_id: String, result: Result<Vec<PollOption>, String>) -> String {
        let state = self.polls.entry(poll_id).or_default();
        state.voting = false;
        match result {
            Ok(options) => {
                state.draft = None;
                if let Some(detail) = state.detail.as_mut() {
                    detail.apply_vote_reply(options);
                }
                // The worker re-reads the poll right after a vote.
                state.loading = true;
                "Đã lưu bình chọn".to_owned()
            }
            Err(e) => format!("Có lỗi xảy ra trong quá trình bình chọn: {e}"),
        }
    }

    /// The full card of an official account came for the message `msg_id`. Other messages with the
    /// same card get it too. Returns the ids of the messages that changed.
    pub fn oa_card_loaded(&mut self, msg_id: &str, card: &OaRichCard) -> Vec<String> {
        let address = |card: &OaRichCard| {
            card.zinstant_html_url.as_deref().map(str::trim).filter(|url| !url.is_empty()).map(str::to_owned)
        };
        let (richness, source) = (card.richness(), address(card));
        let mut changed = Vec::new();
        for message in self.threads.iter_mut().flat_map(|thread| &mut thread.messages) {
            let known = message.oa_card.as_ref().map_or(0, OaRichCard::richness);
            let meant = message.id == msg_id || message.storage_message_id() == msg_id;
            let same = source.is_some() && message.oa_card.as_ref().and_then(address) == source;
            if (meant && richness >= known) || (same && richness > known) {
                message.oa_card = Some(card.clone());
                changed.push(message.id.clone());
            }
        }
        changed
    }
}
