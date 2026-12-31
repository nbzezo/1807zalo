//! What a contact card ("danh thiếp") offers, and the search for the account behind its number.

use std::collections::{HashMap, HashSet};

use super::profile_sheet::{ProfileSheet, SheetAction};
use crate::account_manager::AccountStamp;
use crate::app_core::worker::WorkerCmd;
use crate::chat::{FriendshipStatus, PhoneLookupResult};
use crate::ui_core::avatar::photo_url;
use crate::ui_core::message_text::ContactCard;

/// Under the name when there is no number to show: of an account that is known, and of one that is not.
const HIDDEN_NUMBER: &str = "Số điện thoại đang ẩn";
const NO_NUMBER: &str = "Không có số điện thoại";
/// In the place of the buttons on the card of the signed-in account.
pub const OWN: &str = "Danh thiếp của bạn";

/// A button of a card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CardButton {
    Act(SheetAction),
    /// The account is being looked for.
    Searching,
    /// Look for it once more, to do the same.
    Again(SheetAction),
    /// The person was asked to be friends.
    Invited,
}

impl CardButton {
    pub fn label(self) -> &'static str {
        match self {
            Self::Act(SheetAction::Call) => "Gọi",
            Self::Act(SheetAction::Accept) => "Đồng ý",
            Self::Act(action) => action.label(),
            Self::Searching => "Đang tìm…",
            Self::Again(_) => "Tìm lại",
            Self::Invited => "Đã mời",
        }
    }

    /// What a press does. `None` when the button only tells something.
    pub fn action(self) -> Option<SheetAction> {
        match self {
            Self::Act(action) | Self::Again(action) => Some(action),
            Self::Searching | Self::Invited => None,
        }
    }
}

/// What a card shows besides the name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offer {
    pub buttons: Vec<CardButton>,
    /// Why nobody was found.
    pub failed: Option<String>,
    /// The picture and the name open the profile.
    pub opens: bool,
    /// It is the card of the signed-in account.
    pub own: bool,
}

/// What was asked of the person on a card whose account is looked for, and in which conversation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asked {
    pub action: SheetAction,
    pub card: ContactCard,
    pub thread_id: String,
}

#[derive(Debug)]
enum Search {
    UnderWay(Asked),
    Found(Box<PhoneLookupResult>),
    /// What was asked, and why nobody was found.
    Failed(SheetAction, String),
}

/// The accounts behind the cards, as far as they are known.
#[derive(Debug, Default)]
pub struct ContactCards {
    by_phone: HashMap<String, Search>,
    /// Accounts that the server was asked about, so that none is asked about twice.
    checked: HashSet<String>,
}

impl ContactCards {
    /// The account `card` is about.
    pub fn account<'a>(&'a self, card: &'a ContactCard) -> Option<&'a str> {
        let found = || match self.by_phone.get(card.phone()?) {
            Some(Search::Found(found)) => Some(found.user_id.as_str()),
            _ => None,
        };
        card.uid.as_deref().or_else(found)
    }

    /// Whether `uid` has not been asked about yet. It counts as asked from now on.
    pub fn is_new(&mut self, uid: &str) -> bool {
        !self.checked.contains(uid) && self.checked.insert(uid.to_owned())
    }

    /// Look for the account behind `phone`, to do what was `asked` once it is found. `None` while
    /// it is looked for: then only what was asked last is done.
    pub fn search(&mut self, phone: &str, asked: Asked, origin: AccountStamp) -> Option<WorkerCmd> {
        if let Some(Search::UnderWay(earlier)) = self.by_phone.get_mut(phone) {
            *earlier = asked;
            return None;
        }
        self.by_phone.insert(phone.to_owned(), Search::UnderWay(asked));
        Some(WorkerCmd::LookupPhone { origin, phone: phone.to_owned() })
    }

    /// Take the answer for `phone`. Returns what was asked of the person found, `None` when no card
    /// waits for the answer or nobody was found.
    pub fn answered(&mut self, phone: &str, result: &Result<PhoneLookupResult, String>) -> Option<Asked> {
        let search = self.by_phone.get_mut(phone)?;
        let Search::UnderWay(asked) = search else { return None };
        let asked = asked.clone();
        match result {
            Ok(found) => {
                *search = Search::Found(Box::new(found.clone()));
                Some(asked)
            }
            Err(error) => {
                *search = Search::Failed(asked.action, error.clone());
                None
            }
        }
    }

    /// What `card` offers the account `me`. `friendship` is how the two stand to each other.
    pub fn offer(&self, card: &ContactCard, me: &str, friendship: FriendshipStatus) -> Offer {
        let mut offer = Offer { buttons: Vec::new(), failed: None, opens: true, own: false };
        if let Some(uid) = self.account(card) {
            offer.own = uid == me;
            if !offer.own {
                offer.buttons.push(CardButton::Act(SheetAction::Chat));
                offer.buttons.extend(match friendship {
                    FriendshipStatus::Friend => Some(CardButton::Act(SheetAction::Call)),
                    FriendshipStatus::Stranger => Some(CardButton::Act(SheetAction::Befriend)),
                    FriendshipStatus::IncomingPending => Some(CardButton::Act(SheetAction::Accept)),
                    FriendshipStatus::OutgoingPending => Some(CardButton::Invited),
                    FriendshipStatus::Unknown => None,
                });
            }
            return offer;
        }
        let Some(phone) = card.phone() else { return Offer { opens: false, ..offer } };
        match self.by_phone.get(phone) {
            Some(Search::UnderWay(_)) => offer.buttons.push(CardButton::Searching),
            Some(Search::Failed(action, why)) => {
                offer.buttons.push(CardButton::Again(*action));
                offer.failed = Some(why.clone());
            }
            _ => offer.buttons.push(CardButton::Act(SheetAction::Chat)),
        }
        offer
    }

    /// Who `card` is about, for what can be done with a person met in the conversation `thread_id`.
    pub fn person(&self, card: &ContactCard, thread_id: &str) -> Option<ProfileSheet> {
        let uid = self.account(card)?.to_owned();
        let found = card.phone().and_then(|phone| match self.by_phone.get(phone) {
            Some(Search::Found(found)) if found.user_id == uid => Some(found),
            _ => None,
        });
        let avatar = found.map(|found| found.avatar.clone()).filter(|url| !url.is_empty());
        let picture = photo_url(card.picture.as_deref()).map(str::to_owned);
        // A card without a name shows the number in its place.
        let is_named = card.phone() != Some(card.name.as_str());
        let name = found.filter(|_| !is_named).map_or(&card.name, |found| &found.display_name);
        Some(ProfileSheet {
            uid,
            name: name.clone(),
            saved_name: None,
            avatar: picture.or(avatar),
            role_label: "Người dùng Zalo",
            badge: None,
            thread_id: thread_id.to_owned(),
            in_group: false,
        })
    }
}

/// The name on `card`, which is about `person` when that is known. The number does not stand for a
/// missing one, as it has a line of its own.
pub fn shown_name<'a>(card: &'a ContactCard, person: Option<&'a ProfileSheet>) -> &'a str {
    let name = person.map_or(&card.name, |person| &person.name);
    if card.phone() == Some(name.as_str()) {
        ContactCard::NAMELESS
    } else {
        name
    }
}

/// What stands under the name of `card` when it has no number.
pub fn without_number(card: &ContactCard) -> &str {
    card.line().unwrap_or(if card.uid.is_some() { HIDDEN_NUMBER } else { NO_NUMBER })
}
