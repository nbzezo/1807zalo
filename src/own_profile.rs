//! What the signed-in account tells about itself ("thông tin cá nhân"), its pictures and its QR
//! code: the requests and how the answers are read. Pure logic; where the shapes come from is in
//! `docs/re-notes/56_own_account.md`.

use chrono::NaiveDate;
use serde_json::{json, Value};

use crate::group_events::{object_or_json, str_field};

/// Letters a name can have.
pub const NAME_LIMIT: usize = 40;
/// Letters an introduction can have.
pub const BIO_LIMIT: usize = 100;
/// Side of the picture that is uploaded.
pub const PICTURE_SIDE: u32 = 640;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gender {
    Male,
    Female,
}

impl Gender {
    pub const ALL: [Self; 2] = [Self::Male, Self::Female];

    pub fn label(self) -> &'static str {
        match self {
            Self::Male => "Nam",
            Self::Female => "Nữ",
        }
    }

    fn code(self) -> i64 {
        i64::from(self == Self::Female)
    }
}

/// What people see of the account.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OwnDetails {
    pub name: String,
    pub bio: String,
    pub birthday: Option<NaiveDate>,
    pub gender: Option<Gender>,
    pub avatar: String,
    /// The number the account belongs to, as it is read. Empty when it is not told.
    pub phone: String,
    /// A business account. Zalo drops its trade when the name is changed from here.
    pub is_business: bool,
}

fn first(from: &Value, keys: &[&str]) -> String {
    keys.iter().map(|key| str_field(from, key)).find(|text| !text.trim().is_empty()).unwrap_or_default()
}

fn birthday(profile: &Value) -> Option<NaiveDate> {
    let written = str_field(profile, "sdob");
    let read = |form| NaiveDate::parse_from_str(written.trim(), form).ok();
    read("%d/%m/%Y").or_else(|| read("%Y-%m-%d")).or_else(|| {
        let seconds = profile.get("dob").and_then(Value::as_i64).filter(|seconds| *seconds != 0)?;
        crate::clock::local_datetime(seconds.saturating_mul(1000)).map(|at| at.date_naive())
    })
}

impl OwnDetails {
    /// Read an answer to `/api/social/profile/me-v2`.
    pub fn of(answer: &Value) -> Option<Self> {
        let data = answer.get("data").and_then(object_or_json);
        let data = data.as_deref().unwrap_or(answer);
        let profile = data.get("profile").and_then(object_or_json);
        let profile = profile.as_deref().unwrap_or(data);
        let name = first(profile, &["zaloName", "zalo_name", "displayName", "display_name"]);
        if name.is_empty() {
            return None;
        }
        let package = profile.get("bizPkg").and_then(object_or_json);
        Some(Self {
            name,
            bio: str_field(profile, "status"),
            birthday: birthday(profile),
            gender: match profile.get("gender").and_then(Value::as_i64) {
                Some(0) => Some(Gender::Male),
                Some(1) => Some(Gender::Female),
                _ => None,
            },
            avatar: str_field(profile, "avatar"),
            phone: crate::session::display_phone(&first(profile, &["phoneNumber", "phone_number", "phone", "phoneNum"])),
            is_business: package.is_some_and(|package| !matches!(str_field(&package, "pkgId").as_str(), "" | "0")),
        })
    }

    /// What is wrong with these details, in words.
    pub fn fault(&self, today: NaiveDate) -> Option<&'static str> {
        let name = self.name.trim().chars().count();
        if !(2..=NAME_LIMIT).contains(&name) {
            return Some("Tên cần từ 2 đến 40 chữ.");
        }
        if self.bio.trim().chars().count() > BIO_LIMIT {
            return Some("Giới thiệu dài tối đa 100 chữ.");
        }
        match self.birthday {
            Some(day) if day >= today => Some("Ngày sinh phải trước hôm nay."),
            _ => None,
        }
    }

    /// Whether what Zalo keeps in the profile, all but the introduction, differs from `before`.
    pub fn changes_profile(&self, before: &Self) -> bool {
        self.name.trim() != before.name.trim() || self.birthday != before.birthday || self.gender != before.gender
    }

    pub fn changes_bio(&self, before: &Self) -> bool {
        self.bio.trim() != before.bio.trim()
    }

    /// Parameters of `/api/social/profile/update`.
    pub fn profile_body(&self) -> Value {
        let mut profile = json!({ "name": self.name.trim() });
        if let Some(day) = self.birthday {
            profile["dob"] = json!(day.format("%Y-%m-%d").to_string());
        }
        if let Some(gender) = self.gender {
            profile["gender"] = json!(gender.code());
        }
        json!({ "profile": profile.to_string(), "biz": "{}", "language": "vi" })
    }

    /// Parameters of `/api/social/profile/status`.
    pub fn bio_body(&self) -> Value {
        json!({ "status": self.bio.trim() })
    }
}

/// Parameters of `/api/social/avatar-list`.
pub fn pictures_body(imei: &str) -> Value {
    json!({ "page": 1, "albumId": "0", "count": 50, "imei": imei })
}

/// Parameters of `/api/social/reuse-avatar`.
pub fn reuse_body(picture: &str, imei: &str) -> Value {
    json!({ "photoId": picture, "isPostSocial": 0, "imei": imei })
}

/// Parameters of `/api/profile/upavatar` for a picture of `side` pixels that weighs `bytes`.
pub fn upload_body(own_id: &str, side: u32, bytes: usize, clock: &str) -> Value {
    let picture = json!({
        "origin": { "width": side, "height": side },
        "processed": { "width": side, "height": side, "size": bytes },
    });
    json!({
        "avatarSize": 120,
        "clientId": format!("{own_id}{clock}"),
        "language": "vi",
        "metaData": picture.to_string(),
    })
}

/// A picture the account used before.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsedPicture {
    pub id: String,
    pub small: String,
}

/// The pictures in an answer to `/api/social/avatar-list`.
pub fn used_pictures(answer: &Value) -> Vec<UsedPicture> {
    let data = answer.get("data").and_then(object_or_json);
    let photos = data.as_deref().unwrap_or(answer).get("photos").and_then(Value::as_array);
    let read = |photo: &Value| {
        let picture = UsedPicture { id: str_field(photo, "photoId"), small: first(photo, &["thumbnail", "url", "bkUrl"]) };
        (!picture.id.is_empty() && picture.small.starts_with("https://")).then_some(picture)
    };
    photos.into_iter().flatten().filter_map(read).collect()
}

/// Parameters of `/api/friend/mget-qr`.
pub fn qr_body(id: &str) -> Value {
    json!({ "fids": [id] })
}

/// Address of the code of `id` in an answer to `/api/friend/mget-qr`.
pub fn qr_url(answer: &Value, id: &str) -> Option<String> {
    let data = answer.get("data").and_then(object_or_json);
    Some(str_field(data.as_deref().unwrap_or(answer), id)).filter(|url| url.starts_with("https://"))
}

/// Where a round picture is cut out: how large it is shown and which point is in the middle.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Crop {
    /// 1 shows the whole of the shorter side.
    pub zoom: f32,
    /// Middle of what is kept, from 0 to 1 of the width and height of the picture.
    pub middle: (f32, f32),
}

impl Default for Crop {
    fn default() -> Self {
        Self { zoom: 1.0, middle: (0.5, 0.5) }
    }
}

impl Crop {
    pub const MOST: f32 = 4.0;

    /// Side of what is kept, as a part of the width and of the height of a picture.
    fn kept(self, size: (u32, u32)) -> (f32, f32) {
        let (width, height) = (size.0.max(1) as f32, size.1.max(1) as f32);
        let side = width.min(height) / self.zoom.clamp(1.0, Self::MOST);
        (side / width, side / height)
    }

    /// The nearest crop that stays inside a picture of `size`.
    pub fn inside(self, size: (u32, u32)) -> Self {
        let kept = self.kept(size);
        let hold = |at: f32, part: f32| at.max(part / 2.0).min(1.0 - part / 2.0);
        Self {
            zoom: self.zoom.clamp(1.0, Self::MOST),
            middle: (hold(self.middle.0, kept.0), hold(self.middle.1, kept.1)),
        }
    }

    /// Where the picture goes when what is kept fills a square of `side`: its corner and its size.
    pub fn placed(self, size: (u32, u32), side: f32) -> ((f32, f32), (f32, f32)) {
        let crop = self.inside(size);
        let kept = crop.kept(size);
        let (width, height) = (side / kept.0, side / kept.1);
        ((side / 2.0 - crop.middle.0 * width, side / 2.0 - crop.middle.1 * height), (width, height))
    }

    /// The crop after the picture was pulled by `by` inside a square of `side`.
    pub fn pulled(self, size: (u32, u32), side: f32, by: (f32, f32)) -> Self {
        let (_, whole) = self.placed(size, side);
        let from = self.inside(size);
        let middle = (from.middle.0 - by.0 / whole.0, from.middle.1 - by.1 / whole.1);
        Self { middle, ..from }.inside(size)
    }
}

/// Read a picture file the way it is meant to be seen.
///
/// # Errors
/// When the file is not a picture that can be read.
pub fn open_picture(path: &std::path::Path) -> anyhow::Result<image::DynamicImage> {
    use image::ImageDecoder;
    let mut decoder = image::ImageReader::open(path)?.with_guessed_format()?.into_decoder()?;
    let turned = decoder.orientation()?;
    let mut picture = image::DynamicImage::from_decoder(decoder)?;
    picture.apply_orientation(turned);
    Ok(picture)
}

/// The square of `picture` that `crop` keeps, as a JPEG.
///
/// # Errors
/// When the picture cannot be written.
pub fn cut_picture(picture: &image::DynamicImage, crop: Crop) -> anyhow::Result<Vec<u8>> {
    let size = (picture.width(), picture.height());
    let crop = crop.inside(size);
    let kept = crop.kept(size);
    let side = ((kept.0 * size.0 as f32).round() as u32).max(1).min(size.0).min(size.1);
    let from = |middle: f32, part: f32, whole: u32| {
        (((middle - part / 2.0) * whole as f32).round().max(0.0) as u32).min(whole - side)
    };
    let (x, y) = (from(crop.middle.0, kept.0, size.0), from(crop.middle.1, kept.1, size.1));
    let square = picture.crop_imm(x, y, side, side);
    let square = square.resize_exact(PICTURE_SIDE, PICTURE_SIDE, image::imageops::FilterType::Triangle).to_rgb8();
    let mut jpeg = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 90).encode_image(&square)?;
    Ok(jpeg)
}
