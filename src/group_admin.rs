//! Managing a group (roles, removing, blocking, approval, join link, settings, disbanding) and the
//! groups two people share: requests and reading the answers. Pure logic; where the shapes come from
//! is in `docs/re-notes/54_group_admin.md`.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use image::codecs::jpeg::JpegEncoder;
use image::{DynamicImage, ImageDecoder};
use serde_json::{json, Map, Value};

use crate::chat::{canonical_group_id, group_wire_id};
use crate::group_events::{object_or_json, str_field};
use crate::group_invite::{member_ids, rejected_members};

/// What somebody may do in a group.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Rank {
    #[default]
    Member,
    Deputy,
    Owner,
}

/// A setting that the leaders turn on or off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Switch {
    Approval,
    LeadersWrite,
    LeadersRename,
    HideMembers,
    NewSeeHistory,
}

impl Switch {
    pub const ALL: [Self; 5] =
        [Self::Approval, Self::LeadersWrite, Self::LeadersRename, Self::HideMembers, Self::NewSeeHistory];

    fn key(self) -> &'static str {
        match self {
            Self::Approval => "joinAppr",
            Self::LeadersWrite => "lockSendMsg",
            Self::LeadersRename => "blockName",
            Self::HideMembers => "lockViewMember",
            Self::NewSeeHistory => "enableMsgHistory",
        }
    }
}

/// Settings as the server sent them. An update names every setting, so the others go back as they are.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Settings(Map<String, Value>);

/// Every setting an update names.
const SETTING_KEYS: [&str; 12] = [
    "blockName",
    "signAdminMsg",
    "setTopicOnly",
    "enableMsgHistory",
    "joinAppr",
    "lockCreatePost",
    "lockCreatePoll",
    "lockSendMsg",
    "lockViewMember",
    "bannFeature",
    "dirtyMedia",
    "banDuration",
];

impl Settings {
    pub fn is_on(&self, switch: Switch) -> bool {
        self.number(switch.key()) != 0
    }

    pub fn with(&self, switch: Switch, on: bool) -> Self {
        let mut changed = self.clone();
        changed.0.insert(switch.key().to_owned(), json!(i64::from(on)));
        changed
    }

    /// Whether only the owner and the deputies make polls.
    pub fn leaders_make_polls(&self) -> bool {
        self.number("lockCreatePoll") != 0
    }

    fn number(&self, key: &str) -> i64 {
        self.0.get(key).and_then(|value| value.as_i64().or_else(|| value.as_bool().map(i64::from))).unwrap_or(0)
    }
}

/// Somebody who waits for approval or is blocked.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Person {
    pub id: String,
    pub name: String,
    pub avatar: Option<String>,
}

/// The state of a group that its page shows. `None` where the server did not tell.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct GroupAdmin {
    pub owner: String,
    pub avatar: Option<String>,
    pub deputies: Vec<String>,
    pub settings: Option<Settings>,
    /// The join link, empty while it is off.
    pub link: Option<String>,
    pub waiting: Option<Vec<Person>>,
    pub blocked: Option<Vec<Person>>,
}

impl GroupAdmin {
    /// Read a group of a `getmg-v2` answer.
    pub fn of(info: &Value) -> Self {
        let deputies = info.get("adminIds").and_then(Value::as_array).into_iter().flatten();
        Self {
            owner: str_field(info, "creatorId"),
            deputies: deputies.filter_map(Value::as_str).map(str::to_owned).collect(),
            avatar: picture_url(info),
            settings: info
                .get("setting")
                .and_then(object_or_json)
                .and_then(|all| all.as_object().cloned())
                .map(Settings),
            ..Self::default()
        }
    }

    pub fn rank(&self, id: &str) -> Rank {
        if id.is_empty() {
            Rank::Member
        } else if self.owner == id {
            Rank::Owner
        } else if self.deputies.iter().any(|deputy| deputy == id) {
            Rank::Deputy
        } else {
            Rank::Member
        }
    }
}

/// A change to a group.
#[derive(Debug, Clone, PartialEq)]
pub enum GroupAct {
    Promote(String),
    Demote(String),
    GiveOwner(String),
    Remove(String),
    /// Remove and keep out.
    Block(String),
    Unblock(String),
    Review {
        id: String,
        approve: bool,
    },
    /// Turn the link on, or make another one.
    NewLink,
    EndLink,
    /// Turn a setting on or off, and send the others back as they were.
    Set {
        switch: Switch,
        on: bool,
        now: Settings,
    },
    Picture(PathBuf),
    Disband,
}

/// A request to the group service.
#[derive(Debug, PartialEq)]
pub struct Request {
    pub path: &'static str,
    /// The body goes in a form rather than in the address.
    pub is_post: bool,
    pub body: Value,
}

impl GroupAct {
    /// The request that makes the change, or `None` without a group or person. A picture is an
    /// upload and has none.
    pub fn request(&self, group_id: &str, imei: &str) -> Option<Request> {
        let grid = canonical_group_id(group_id);
        if grid.is_empty() || self.person().is_some_and(|id| id.trim().is_empty()) {
            return None;
        }
        let of = |id: &String| json!({ "grid": grid, "members": [id], "imei": imei });
        let get = |path, body| Request { path, is_post: false, body };
        let post = |path, body| Request { path, is_post: true, body };
        Some(match self {
            Self::Promote(id) => get("/api/group/admins/add", of(id)),
            Self::Demote(id) => get("/api/group/admins/remove", of(id)),
            Self::GiveOwner(id) => get(
                "/api/group/change-owner",
                json!({ "grid": grid, "newAdminId": id, "imei": imei, "language": "vi" }),
            ),
            Self::Remove(id) => post("/api/group/kickout", of(id)),
            Self::Block(id) => get("/api/group/blockedmems/add", json!({ "grid": grid, "members": [id] })),
            Self::Unblock(id) => get("/api/group/blockedmems/remove", json!({ "grid": grid, "members": [id] })),
            Self::Review { id, approve } => get(
                "/api/group/pending-mems/review",
                json!({ "grid": grid, "members": [id], "isApprove": i64::from(*approve) }),
            ),
            Self::NewLink => get("/api/group/link/new", json!({ "grid": grid, "imei": imei })),
            Self::EndLink => get("/api/group/link/disable", json!({ "grid": grid })),
            Self::Set { switch, on, now } => {
                let settings = now.with(*switch, *on);
                let mut body = Map::new();
                for key in SETTING_KEYS {
                    body.insert(key.to_owned(), json!(settings.number(key)));
                }
                body.insert("blocked_members".to_owned(), json!([]));
                body.insert("grid".to_owned(), json!(grid));
                body.insert("imei".to_owned(), json!(imei));
                get("/api/group/setting/update", Value::Object(body))
            }
            Self::Disband => post("/api/group/disperse", json!({ "grid": grid, "imei": imei })),
            Self::Picture(_) => return None,
        })
    }

    /// Whom it is about.
    pub fn person(&self) -> Option<&str> {
        match self {
            Self::Promote(id)
            | Self::Demote(id)
            | Self::GiveOwner(id)
            | Self::Remove(id)
            | Self::Block(id)
            | Self::Unblock(id)
            | Self::Review { id, .. } => Some(id),
            _ => None,
        }
    }

    /// Whether the answer to the request says that the person was refused all the same.
    pub fn is_refused(&self, resp: &Value) -> bool {
        let Some(id) = self.person() else { return false };
        match self {
            // 178: in the group already, as asked.
            Self::Review { approve, .. } => data_of(resp)
                .get(id)
                .and_then(Value::as_i64)
                .is_some_and(|code| code != 0 && !(*approve && code == 178)),
            _ => rejected_members(resp).iter().any(|(refused, _)| refused == id),
        }
    }
}

/// The address and body of a new picture; the file goes along as `fileContent`.
pub fn picture_body(group_id: &str, imei: &str, (width, height): (u32, u32), clock: &str) -> Option<Value> {
    let grid = canonical_group_id(group_id);
    (!grid.is_empty()).then(|| {
        json!({
            "grid": grid,
            "avatarSize": 120,
            "clientId": format!("{}{clock}", group_wire_id(&grid)),
            "imei": imei,
            "originWidth": width,
            "originHeight": height,
        })
    })
}

/// Longest side of a picture that is sent.
const PICTURE_SIDE: u32 = 960;

/// The picture at `path` as it is sent: upright, not too large, as JPEG. With its size.
///
/// # Errors
/// When the file is not a picture that can be read.
pub fn picture_file(path: &Path) -> anyhow::Result<(Vec<u8>, (u32, u32))> {
    let mut decoder = image::ImageReader::open(path)?.with_guessed_format()?.into_decoder()?;
    let turned = decoder.orientation()?;
    let mut picture = DynamicImage::from_decoder(decoder)?;
    picture.apply_orientation(turned);
    if picture.width().max(picture.height()) > PICTURE_SIDE {
        picture = picture.resize(PICTURE_SIDE, PICTURE_SIDE, image::imageops::FilterType::Triangle);
    }
    let picture = picture.to_rgb8();
    let mut jpeg = Vec::new();
    JpegEncoder::new_with_quality(&mut jpeg, 90).encode_image(&picture)?;
    Ok((jpeg, picture.dimensions()))
}

fn picture_url(info: &Value) -> Option<String> {
    Some(str_field(info, "avt")).filter(|url| !url.is_empty())
}

fn data_of(resp: &Value) -> &Value {
    resp.get("data").filter(|data| data.is_object()).unwrap_or(resp)
}

/// The join link of an answer, empty while it is off.
pub fn read_link(resp: &Value) -> String {
    let data = data_of(resp);
    let is_off = data.get("enabled").and_then(Value::as_i64) == Some(0);
    if is_off {
        String::new()
    } else {
        str_field(data, "link")
    }
}

/// People listed under `key`: `users` who wait, or `blocked_members`.
pub fn read_people(resp: &Value, key: &str) -> Vec<Person> {
    let list = data_of(resp).get(key).and_then(Value::as_array).into_iter().flatten();
    let first =
        |person: &Value, keys: &[&str]| keys.iter().map(|key| str_field(person, key)).find(|text| !text.is_empty());
    list.filter_map(|person| {
        let id = first(person, &["uid", "id"])?;
        let name = first(person, &["dpn", "dName", "zaloName"]).unwrap_or_else(|| id.clone());
        Some(Person { id, name, avatar: first(person, &["avatar", "avatar_25"]) })
    })
    .collect()
}

/// Who is in a group.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Roster {
    pub id: String,
    pub name: String,
    pub avatar: Option<String>,
    pub members: usize,
    member_ids: HashSet<String>,
}

impl Roster {
    /// Read the group `id` of a `getmg-v2` answer.
    pub fn of(id: &str, info: &Value) -> Self {
        let total = info.get("totalMember").and_then(Value::as_u64).and_then(|total| usize::try_from(total).ok());
        let mut ids = member_ids(info);
        ids.insert(str_field(info, "creatorId"));
        Self {
            id: id.to_owned(),
            name: str_field(info, "name"),
            avatar: picture_url(info),
            members: total.unwrap_or(ids.len()),
            member_ids: ids,
        }
    }

    pub fn has(&self, user_id: &str) -> bool {
        !user_id.is_empty() && self.member_ids.contains(user_id)
    }
}
