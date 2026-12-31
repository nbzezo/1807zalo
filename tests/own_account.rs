//! What the signed-in account tells about itself, its pictures, its devices, and the people who
//! could become its friends.

use chrono::NaiveDate;
use image::{DynamicImage, Rgb, RgbImage};
use serde_json::{json, Value};
use zalo_rust::app_core::model::acquaintances::{Asked, People, PeopleGroup, PeopleNote};
use zalo_rust::app_core::model::fetched::Fetched;
use zalo_rust::app_core::model::friendship::FriendStep;
use zalo_rust::app_core::model::own_details::DetailsForm;
use zalo_rust::chat::FriendshipStatus;
use zalo_rust::friend_suggestions::Acquaintances;
use zalo_rust::linked_devices::LinkedDevices;
use zalo_rust::own_profile::{cut_picture, qr_url, upload_body, used_pictures, Crop, Gender, OwnDetails, PICTURE_SIDE};

fn day(year: i32, month: u32, day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(year, month, day).expect("day")
}

fn answer() -> Value {
    json!({ "data": { "profile": {
        "displayName": "An", "zaloName": "Nguyễn An", "status": "Xin chào", "sdob": "25/12/1990", "gender": 1,
        "avatar": "https://a/1.jpg", "phoneNumber": "84901234567",
    } } })
}

#[test]
fn the_profile_is_read_and_written_back() {
    let own = OwnDetails::of(&answer()).expect("profile");
    assert_eq!((own.name.as_str(), own.bio.as_str()), ("Nguyễn An", "Xin chào"));
    assert_eq!((own.birthday, own.gender, own.is_business), (Some(day(1990, 12, 25)), Some(Gender::Female), false));
    assert!(own.phone.starts_with('0'), "{}", own.phone);
    let body = own.profile_body();
    let profile: Value = serde_json::from_str(body["profile"].as_str().expect("text")).expect("json");
    assert_eq!(profile, json!({ "name": "Nguyễn An", "dob": "1990-12-25", "gender": 1 }));
    assert_eq!(own.bio_body(), json!({ "status": "Xin chào" }));
    assert_eq!(OwnDetails::of(&json!({ "data": {} })), None);
    let shop = json!({ "displayName": "Tiệm", "bizPkg": { "pkgId": 3 } });
    assert!(OwnDetails::of(&shop).is_some_and(|own| own.is_business));
}

#[test]
fn the_form_knows_what_changed_and_what_is_wrong() {
    let mut form = DetailsForm::of(OwnDetails::of(&answer()).expect("profile"));
    let today = day(2027, 1, 4);
    assert!(!form.is_changed() && !form.renames());
    form.now.bio = "Đi vắng".into();
    assert!(form.is_changed() && !form.renames());
    let saved = form.changes(today).expect("details");
    assert!(saved.changes_bio(&form.before) && !saved.changes_profile(&form.before));
    form.birthday = "1.2.1991".into();
    assert_eq!(form.changes(today).map(|own| own.birthday), Ok(Some(day(1991, 2, 1))));
    for wrong in ["", "31/02/1990", "1/2/91", "01/01/2030"] {
        form.birthday = wrong.into();
        assert!(form.changes(today).is_err(), "{wrong}");
    }
    form.birthday = "25/12/1990".into();
    form.now.name = "A".into();
    assert!(form.renames() && form.changes(today).is_err());
}

/// A picture whose left half is red and whose right half is blue.
fn halves(width: u32, height: u32) -> DynamicImage {
    let color = |x, _| if x < width / 2 { Rgb([255, 0, 0]) } else { Rgb([0, 0, 255]) };
    DynamicImage::ImageRgb8(RgbImage::from_fn(width, height, color))
}

#[test]
fn a_picture_is_cut_where_the_circle_is() {
    let whole = halves(1200, 600);
    let cut = |crop| {
        let jpeg = cut_picture(&whole, crop).expect("jpeg");
        image::load_from_memory(&jpeg).expect("picture").to_rgb8()
    };
    let is_red = |picture: &RgbImage, x| {
        let pixel = picture.get_pixel(x, PICTURE_SIDE / 2).0;
        pixel[0] > 200 && pixel[2] < 60
    };
    let left = cut(Crop { zoom: 1.0, middle: (0.0, 0.5) });
    assert_eq!(left.dimensions(), (PICTURE_SIDE, PICTURE_SIDE));
    assert!(is_red(&left, 10) && is_red(&left, PICTURE_SIDE - 30));
    let middle = cut(Crop::default());
    assert!(is_red(&middle, 10) && !is_red(&middle, PICTURE_SIDE - 10));
    let far = cut(Crop { zoom: 400.0, middle: (9.0, 9.0) });
    assert!(!is_red(&far, 10), "a crop outside the picture is pulled back inside");
}

#[test]
fn the_picture_follows_the_pointer_and_never_leaves_a_gap() {
    let (size, side) = ((1200, 600), 300.0);
    let start = Crop::default();
    let ((left, top), (width, height)) = start.placed(size, side);
    assert_eq!(((left, top), (width, height)), ((-150.0, 0.0), (600.0, 300.0)));
    let pulled = start.pulled(size, side, (50.0, 80.0));
    let ((left, top), _) = pulled.placed(size, side);
    assert!((left + 100.0).abs() < 0.1 && top.abs() < 0.1, "{left} {top}");
    let ((left, _), _) = start.pulled(size, side, (9000.0, 0.0)).placed(size, side);
    assert!(left.abs() < 0.1);
}

#[test]
fn pictures_codes_and_uploads_have_the_shape_zalo_knows() {
    let photos = json!({ "data": { "photos": [
        { "photoId": "9", "thumbnail": "https://a/9.jpg" }, { "photoId": "8", "thumbnail": "http://a/8.jpg" }, {},
    ] } });
    assert_eq!(used_pictures(&photos).iter().map(|one| one.id.as_str()).collect::<Vec<_>>(), ["9"]);
    assert_eq!(qr_url(&json!({ "data": { "5": "https://qr/5" } }), "5").as_deref(), Some("https://qr/5"));
    assert_eq!(qr_url(&json!({ "data": { "5": "file:///etc" } }), "5"), None);
    let body = upload_body("1", 640, 1234, "07:30 04/01/2027");
    assert_eq!((&body["avatarSize"], &body["clientId"]), (&json!(120), &json!("107:30 04/01/2027")));
    let meta: Value = serde_json::from_str(body["metaData"].as_str().expect("text")).expect("json");
    assert_eq!(meta["processed"], json!({ "width": 640, "height": 640, "size": 1234 }));
}

#[test]
fn devices_without_a_name_are_only_counted() {
    let devices = json!({ "data": { "devices": { "masterId": 5, "companions": [
        { "platform": "Windows", "expireTs": 1_799_000_000 }, { "platform": 24 }, {}, { "platform": "Máy in" },
    ] } } });
    let read = LinkedDevices::of(&devices).expect("devices");
    assert!(read.has_phone);
    let (named, unnamed) = read.named();
    assert_eq!(named.iter().map(|one| one.name.as_str()).collect::<Vec<_>>(), ["Máy tính Windows", "Máy in"]);
    assert_eq!((unnamed, named[0].until_ms), (2, 1_799_000_000_000));
    let none = LinkedDevices::of(&json!({ "devices": { "masterId": 0 } })).expect("devices");
    assert_eq!((none.has_phone, none.others.len()), (false, 0));
    assert_eq!(LinkedDevices::of(&json!({ "data": {} })), None);
}

fn found() -> Acquaintances {
    let item = |id: &str, name: &str, kind: i64, about: &str| {
        json!({ "recommItemType": 1, "dataInfo": {
            "userId": id, "displayName": name, "recommType": kind, "recommInfo": { "message": about },
        } })
    };
    let items = [item("1", "Hoàng Vy", 2, "Vy đây"), item("2", "Minh", 1, ""), item("3", "Đức", 1, "Từ danh bạ"), item("2", "Minh", 1, ""), item("4", "?", 9, "")];
    Acquaintances::of(&json!({ "data": { "recommItems": items } })).expect("people")
}

#[test]
fn requests_and_suggestions_are_told_apart() {
    let found = found();
    assert_eq!(found.invites.iter().map(|one| one.id.as_str()).collect::<Vec<_>>(), ["1"]);
    assert_eq!(found.suggestions.iter().map(|one| one.id.as_str()).collect::<Vec<_>>(), ["2", "3"], "nobody twice");
    assert_eq!(PeopleGroup::Invites.about(&found.invites[0]), "Vy đây");
    assert_eq!(PeopleGroup::Suggestions.about(&found.suggestions[0]), "Gợi ý từ Zalo");
}

#[test]
fn the_page_says_why_it_lists_nobody() {
    let mut people = People::default();
    assert_eq!(people.note(0, ""), Some(PeopleNote::Reading));
    people.found.start();
    people.found.answered(Err("hỏng".into()));
    assert_eq!(people.note(0, ""), Some(PeopleNote::Failed));
    people.found.answered(Ok(Acquaintances::default()));
    assert_eq!((people.note(0, ""), people.note(0, "x")), (Some(PeopleNote::Nobody), Some(PeopleNote::NoMatch)));
    people.found.answered(Ok(found()));
    assert_eq!(people.note(3, ""), None);
    people.found.start();
    assert_eq!(people.note(3, ""), None, "the old list stays while a new one is on its way");
    people.found.answered(Err("mất mạng".into()));
    assert_eq!((people.note(3, ""), people.invites(|_| false)), (Some(PeopleNote::Failed), 1), "and when it does not come");
}

fn known() -> People {
    let mut people = People::default();
    people.found = Fetched::Known(found());
    people
}

#[test]
fn hidden_suggestions_come_back_when_asked() {
    let mut people = known();
    let names = |people: &People, query: &str| {
        people.listed(PeopleGroup::Suggestions, query, |id| id == "9").iter().map(|one| one.name.clone()).collect::<Vec<_>>()
    };
    assert_eq!(names(&people, ""), ["Minh", "Đức"]);
    assert_eq!(names(&people, "duc"), ["Đức"], "without accents");
    people.hide("2");
    assert_eq!((names(&people, ""), people.hidden()), (vec!["Đức".to_owned()], 1));
    people.show_hidden();
    assert_eq!(people.hidden(), 0);
}

#[test]
fn a_person_leaves_the_list_once_they_are_answered() {
    let mut people = known();
    assert!(people.ask("2", FriendStep::Ask));
    assert!(!people.ask("2", FriendStep::Ask), "one at a time");
    people.changed("2", FriendshipStatus::OutgoingPending);
    assert_eq!(people.asked("2"), Some(Asked::Done));
    assert!(people.get("2").is_some(), "\"Đã mời\" stays to be seen");

    assert!(people.ask("1", FriendStep::Accept));
    people.failed("1");
    assert_eq!((people.asked("1"), people.invites(|_| false)), (None, 1), "it can be tried again");
    assert!(people.ask("1", FriendStep::Accept));
    people.changed("1", FriendshipStatus::Friend);
    assert_eq!((people.get("1"), people.invites(|_| false)), (None, 0));
}
