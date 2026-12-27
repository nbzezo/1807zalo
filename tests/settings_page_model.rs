//! Rows of the settings window: values, wording and what a change does. No UI, no files.

use zalo_rust::app_core::model::settings_page::{
    add_quick_reply, font_choice, language_code, reset_appearance, reset_quick_replies, sample_inks, Choice,
    CustomColor, Slider, Switch, MAX_QUICK_REPLIES, MAX_QUICK_REPLY_CHARS,
};
use zalo_rust::app_core::settings::AppSettings;
use zalo_rust::ui_core::appearance::ThemeStyle;
use zalo_rust::ui_core::palette::ThemePalette;

fn changed(before: &AppSettings, after: &AppSettings) -> Vec<String> {
    let map = |settings| match serde_json::to_value(settings).unwrap() {
        serde_json::Value::Object(map) => map,
        _ => unreachable!(),
    };
    let (before, after) = (map(before), map(after));
    after.into_iter().filter(|(key, value)| before.get(key) != Some(value)).map(|(key, _)| key).collect()
}

#[test]
fn each_switch_changes_its_own_setting() {
    let mut seen = Vec::new();
    for switch in Switch::ALL {
        let before = AppSettings::default();
        let mut after = before.clone();
        let on = !switch.is_on(&before);
        switch.set(on, &mut after);
        assert_eq!(switch.is_on(&after), on, "{switch:?}");
        let mut keys = changed(&before, &after);
        if switch == Switch::HideSeen {
            assert!(!Switch::SeenStatus.is_on(&after), "hiding the seen status turns its display off");
            keys.retain(|key| key != "show_seen_status");
        }
        assert_eq!(keys.len(), 1, "{switch:?} changed {keys:?}");
        assert!(!seen.contains(&keys[0]), "{switch:?} shares {keys:?}");
        seen.push(keys.remove(0));
        switch.set(!on, &mut after);
        assert_eq!(switch.is_on(&after), !on);
    }
}

#[test]
fn every_option_can_be_picked() {
    let choices = [
        Choice::Contacts,
        Choice::Language,
        Choice::Birthday,
        Choice::MessagesFrom,
        Choice::CallsFrom,
        Choice::TrayBubble,
        Choice::ExcelPaste,
        Choice::SendKey,
    ];
    for choice in choices {
        let mut settings = AppSettings::default();
        assert!(choice.chosen(&settings).is_some(), "{choice:?} has no default");
        for option in 0..choice.options().len() {
            choice.pick(option, &mut settings);
            assert_eq!(choice.chosen(&settings), Some(option), "{choice:?}");
        }
        let last = choice.chosen(&settings);
        if choice != Choice::Contacts {
            choice.pick(99, &mut settings);
            assert_eq!(choice.chosen(&settings), last, "{choice:?} takes an option it does not have");
        }
    }
    assert!(Choice::TrayBubble.option_detail(0).is_some());
    assert!(Choice::ExcelPaste.option_detail(0).is_none());
}

#[test]
fn sliders_snap_and_stay_in_range() {
    let sliders =
        [Slider::MicGain, Slider::TextSize, Slider::AnimationSpeed, Slider::WheelSpeed, Slider::TrackpadSpeed];
    for slider in sliders {
        let (min, max, _) = slider.range();
        assert_eq!((slider.value_at(-1.0), slider.value_at(2.0)), (min, max), "{slider:?}");
        let mut settings = AppSettings::default();
        for part in [0.0, 0.33, 0.5, 1.0] {
            let value = slider.value_at(part);
            slider.set(value, &mut settings);
            assert!((slider.value(&settings) - value).abs() < 1e-3, "{slider:?} at {part}");
        }
        slider.set(slider.value(&AppSettings::default()), &mut settings);
    }
    let settings = AppSettings::default();
    assert_eq!(Slider::TextSize.text(&settings), "100%");
    assert_eq!(Slider::AnimationSpeed.text(&settings), "1.00x");
    assert_eq!(Slider::WheelSpeed.text(&settings), format!("{:.1}x", Slider::WheelSpeed.value(&settings)));
}

#[test]
fn colors_are_kept_as_hex_and_reset_with_the_typeface() {
    let mut settings = AppSettings::default();
    CustomColor::Primary.set(Some([5, 150, 105, 255]), &mut settings);
    CustomColor::BubbleIn.set(Some([1, 2, 3, 255]), &mut settings);
    assert_eq!(CustomColor::Primary.stored(&settings), Some("#059669"));
    assert_eq!(CustomColor::Primary.custom(&settings), Some([5, 150, 105, 255]));
    Slider::TextSize.set(125.0, &mut settings);
    reset_appearance(&mut settings);
    assert!(CustomColor::ALL.iter().all(|color| color.stored(&settings).is_none()));
    assert!(changed(&AppSettings::default(), &settings).is_empty());
    assert_eq!(font_choice(&settings), "system");
    assert_ne!(sample_inks([255, 255, 255, 255], true), sample_inks([0, 0, 0, 255], true));
}

#[test]
fn the_style_is_kept_apart_from_the_mode() {
    let older = r#"{"theme_mode": "light"}"#;
    let mut settings: AppSettings = serde_json::from_str(older).unwrap();
    assert_eq!(settings.palette(false), ThemePalette::built_in(false), "settings without a style keep the look");
    let mut stored = serde_json::to_value(&settings).unwrap();
    assert_eq!(stored["theme_style"], "classic");
    stored["theme_style"] = "depth".into();
    settings = serde_json::from_value(stored).unwrap();
    for dark in [true, false] {
        assert_eq!(settings.palette(dark), ThemePalette::built_in_styled(dark, ThemeStyle::Depth));
    }
    CustomColor::Primary.set(Some([5, 150, 105, 255]), &mut settings);
    assert_eq!(settings.palette(true).primary, [5, 150, 105, 255], "own colors work in every style");
}

#[test]
fn ready_answers_are_trimmed_and_limited() {
    let mut settings = AppSettings::default();
    assert!(!add_quick_reply("   ", &mut settings));
    assert!(add_quick_reply(&format!("  {}", "ă".repeat(200)), &mut settings));
    let count = |settings: &AppSettings| serde_json::to_value(settings).unwrap()["quick_reply_items"].clone();
    let items = count(&settings);
    assert_eq!(items.as_array().unwrap().len(), MAX_QUICK_REPLIES);
    assert_eq!(items[4].as_str().unwrap().chars().count(), MAX_QUICK_REPLY_CHARS);
    assert!(!add_quick_reply("một mẫu nữa", &mut settings), "the list is full");
    reset_quick_replies(&mut settings);
    assert_eq!(count(&settings), count(&AppSettings::default()));
}

#[test]
fn an_empty_language_means_vietnamese() {
    assert_eq!(language_code("  "), "vi");
    assert_eq!(language_code(" EN "), "en");
}
