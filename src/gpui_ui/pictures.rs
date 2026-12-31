//! Photos loaded by the worker, kept on the graphics card while they are in use.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use gpui::{App, Global, RenderImage, Window};

use crate::app_core::textures::{avatar_key, backup_media_scope, fetch_avatar};
use crate::app_core::worker::{WorkerCmd, WORKER_TX};
use crate::chat::OaRichCard;
use crate::gpui_ui::theme::pt_px;
use crate::location::LocationData;
use crate::media_resources::{ResourceLru, TEXTURE_BUDGET};
use crate::ui_core::location_card::{inline_map_key, INLINE_MAP_SIZE, INLINE_MAP_ZOOM};
use crate::ui_core::reaction_pictures::{emoji_to_tex_key, PICTURES};

/// Pause before a photo that did not load is asked for again, and how often that happens.
const RETRY_AFTER: Duration = Duration::from_secs(30);
const TRIES: u8 = 3;
/// Pictures this many times larger than their place are drawn from a smaller copy.
const MUCH_LARGER: f32 = 1.25;

enum Picture {
    /// Asked for this many times.
    Waiting(u8),
    Ready(Arc<RenderImage>),
    /// Failed this many times and is due again.
    Due(u8),
    /// Failed this many times; it is asked for again after a pause.
    Resting(u8),
    Missing,
}

struct Pictures {
    kept: HashMap<String, Picture>,
    used: ResourceLru,
    /// Drawn in the last frame; dropping these would load them again at once.
    drawn: HashSet<String>,
    /// Decoded pictures of [`reaction`].
    reactions: HashMap<&'static str, Arc<RenderImage>>,
}

impl Global for Pictures {}

fn pictures(cx: &mut App) -> &mut Pictures {
    if !cx.has_global::<Pictures>() {
        cx.set_global(Pictures {
            kept: HashMap::new(),
            used: ResourceLru::new(TEXTURE_BUDGET),
            drawn: HashSet::new(),
            reactions: HashMap::new(),
        });
    }
    cx.global_mut::<Pictures>()
}

/// Call before the pictures of a frame are asked for.
pub(super) fn start_frame(cx: &mut App) {
    pictures(cx).drawn.clear();
}

/// What can be shown of a picture now.
pub(super) enum Shown {
    Ready(Arc<RenderImage>),
    Waiting,
    /// It did not load, though it may still come.
    Missing,
}

/// The avatar photo at `url`.
pub(super) fn avatar(url: &str, cx: &mut App) -> Option<Arc<RenderImage>> {
    match request(avatar_key(url), || fetch_avatar(url), cx) {
        Shown::Ready(image) => Some(image),
        Shown::Waiting | Shown::Missing => None,
    }
}

/// The picture at `url`, kept as `key`. It comes from the restored backup when the address says so.
pub(super) fn picture(key: String, url: &str, cx: &mut App) -> Shown {
    let (name, scope) = (key.clone(), backup_media_scope());
    let command = || match url.strip_prefix("backup-media:") {
        Some(id) => WorkerCmd::FetchBackupImage { scope, key: name, media_id: id.to_owned() },
        None => WorkerCmd::FetchStickerImage { scope, key: name, url: url.to_owned() },
    };
    request(key, command, cx)
}

/// The same for a picture shown `side` points large at most. GPUI has no smaller copies of a
/// texture to draw from, so a much larger picture would get jagged edges.
pub(super) fn fitted(key: String, url: &str, side: f32, window: &mut Window, cx: &mut App) -> Shown {
    match picture(key.clone(), url, cx) {
        Shown::Ready(image) => Shown::Ready(fit(key, image, side, window, cx)),
        shown => shown,
    }
}

/// `image`, or a smaller copy of it, to be shown `side` points large at most. The copy goes with
/// [`drop_picture`] of `key`.
pub(super) fn fit(
    key: String,
    image: Arc<RenderImage>,
    side: f32,
    window: &mut Window,
    cx: &mut App,
) -> Arc<RenderImage> {
    let side = (pt_px(side, window).as_f32() * window.scale_factor()).ceil() as u32;
    if !pixels(&image).iter().any(|edge| *edge as f32 > side as f32 * MUCH_LARGER) {
        return image;
    }
    let name = format!("{key}@{side}");
    let all = pictures(cx);
    if let Some(Picture::Ready(image)) = all.kept.get(&name) {
        all.used.touch(&name);
        all.drawn.insert(name);
        return image.clone();
    }
    let Some(small) = shrunk(&image, side) else { return image };
    let bytes = small.as_raw().len() as u64;
    let small = Arc::new(RenderImage::new(vec![image::Frame::new(small)]));
    for old in keep(name, small.clone(), bytes, cx) {
        cx.drop_image(old, Some(window));
    }
    small
}

/// The same for a picture that fills a square `side` points large, cut at its longer edge.
pub(super) fn filling(key: String, url: &str, side: f32, window: &mut Window, cx: &mut App) -> Shown {
    let longer = match picture(key.clone(), url, cx) {
        Shown::Ready(image) => {
            let [width, height] = pixels(&image).map(|edge| edge.max(1) as f32);
            side * width.max(height) / width.min(height)
        }
        shown => return shown,
    };
    fitted(key, url, longer, window, cx)
}

/// `image` with its longer edge `side` pixels long, in the byte order of the graphics card.
fn shrunk(image: &RenderImage, side: u32) -> Option<image::RgbaImage> {
    let [width, height] = pixels(image).map(|edge| edge as u32);
    let mut copy = image::RgbaImage::from_raw(width, height, image.as_bytes(0)?.to_vec())?;
    // Clear pixels have a color too, which must not mix into the edges.
    let weigh = |pixel: &mut image::Rgba<u8>, by: fn(u32, u32) -> u32| {
        let alpha = u32::from(pixel.0[3]);
        pixel.0[..3].iter_mut().for_each(|part| *part = by(u32::from(*part), alpha).min(255) as u8);
    };
    copy.pixels_mut().for_each(|pixel| weigh(pixel, |part, alpha| part * alpha / 255));
    let scale = side as f32 / width.max(height) as f32;
    let [width, height] = [width, height].map(|edge| ((edge as f32 * scale).round() as u32).max(1));
    let mut small = image::imageops::resize(&copy, width, height, image::imageops::FilterType::Triangle);
    small.pixels_mut().for_each(|pixel| weigh(pixel, |part, alpha| part * 255 / alpha.max(1)));
    Some(small)
}

/// A frame of the video at `url`, kept as `key`. It costs a part of the video, so it is asked for
/// only once.
pub(super) fn video_frame(key: String, url: &str, cx: &mut App) -> Shown {
    if matches!(pictures(cx).kept.get(&key), Some(Picture::Due(_))) {
        return Shown::Missing;
    }
    let (name, url) = (key.clone(), url.to_owned());
    request(key, || WorkerCmd::FetchVideoThumbnail { scope: backup_media_scope(), key: name, url }, cx)
}

/// A picture that is here already.
pub(super) fn kept(key: &str, cx: &mut App) -> Option<Arc<RenderImage>> {
    let Pictures { kept, used, drawn, .. } = pictures(cx);
    let Some(Picture::Ready(image)) = kept.get(key) else { return None };
    used.touch(key);
    drawn.insert(key.to_owned());
    Some(image.clone())
}

/// Another map, which `command` asks for.
pub(super) fn large_map(key: String, command: WorkerCmd, cx: &mut App) -> Shown {
    request(key, || command, cx)
}

/// The map around a shared place.
pub(super) fn map(place: &LocationData, cx: &mut App) -> Shown {
    let (key, [width, height]) = (inline_map_key(place), INLINE_MAP_SIZE);
    let command = WorkerCmd::FetchMapPreview {
        key: key.clone(),
        lat: place.lat,
        lon: place.lon,
        zoom: INLINE_MAP_ZOOM,
        width,
        height,
    };
    request(key, || command, cx)
}

fn oa_key(msg_id: &str) -> String {
    format!("zinst_{msg_id}")
}

/// Ask for the full card of an official account when `card` is only a part of it. Returns whether
/// it may still come.
pub(super) fn wants_oa_card(msg_id: &str, card: &OaRichCard, cx: &mut App) -> bool {
    let Some(url) = card.zinstant_html_url.clone().filter(|_| card.needs_zinstant_hydrate() && !msg_id.is_empty())
    else {
        return false;
    };
    let command = || WorkerCmd::FetchZInstantCard { msg_id: msg_id.to_owned(), url, base_card: card.clone() };
    request(oa_key(msg_id), command, cx);
    matches!(pictures(cx).kept.get(&oa_key(msg_id)), Some(Picture::Waiting(_)))
}

/// The full card came. It is not asked for again, even when it shows no more than before.
pub(super) fn oa_card_came(msg_id: &str, cx: &mut App) {
    pictures(cx).kept.insert(oa_key(msg_id), Picture::Missing);
}

/// Whether the picture kept as `key` is not asked for any more.
pub(super) fn gave_up(key: &str, cx: &App) -> bool {
    cx.try_global::<Pictures>().is_some_and(|all| matches!(all.kept.get(key), Some(Picture::Missing)))
}

/// Ask again for a picture that did not load.
pub(super) fn ask_again(key: &str, cx: &mut App) {
    let kept = &mut pictures(cx).kept;
    if matches!(kept.get(key), Some(Picture::Ready(image)) if has_content(image)) {
        return;
    }
    if let Some(Picture::Ready(blank)) = kept.remove(key) {
        cx.drop_image(blank, None);
    }
    cx.refresh_windows();
}

/// Drop a picture that is not shown any more, with its smaller copies.
pub(super) fn drop_picture(key: &str, cx: &mut App) {
    let Pictures { kept, used, .. } = pictures(cx);
    let names = kept.keys().filter(|name| name.split('@').next() == Some(key));
    let names: Vec<_> = names.cloned().collect();
    let mut dropped = Vec::new();
    for name in names {
        used.remove(&name);
        if let Some(Picture::Ready(image)) = kept.remove(&name) {
            dropped.push(image);
        }
    }
    dropped.into_iter().for_each(|image| cx.drop_image(image, None));
}

/// Width and height of a picture in pixels.
pub(super) fn pixels(image: &RenderImage) -> [usize; 2] {
    let size = RenderImage::size(image, 0);
    [size.width.0, size.height.0].map(|side| usize::try_from(side).unwrap_or(0))
}

/// Servers answer with a tiny picture when they have none.
pub(super) fn has_content(image: &RenderImage) -> bool {
    pixels(image).iter().all(|side| *side > 2)
}

/// The first call asks for the picture; the windows are drawn again when it comes.
fn request(key: String, command: impl FnOnce() -> WorkerCmd, cx: &mut App) -> Shown {
    let Pictures { kept, used, drawn, .. } = pictures(cx);
    drawn.insert(key.clone());
    let tried = match kept.get(&key) {
        Some(Picture::Ready(image)) => {
            used.touch(&key);
            return Shown::Ready(image.clone());
        }
        Some(Picture::Waiting(tried)) if *tried <= 1 => return Shown::Waiting,
        Some(Picture::Waiting(_) | Picture::Resting(_) | Picture::Missing) => return Shown::Missing,
        Some(Picture::Due(tried)) => *tried,
        None => 0,
    };
    if WORKER_TX.get().is_some_and(|tx| tx.send(command()).is_ok()) {
        kept.insert(key, Picture::Waiting(tried + 1));
    }
    if tried == 0 {
        Shown::Waiting
    } else {
        Shown::Missing
    }
}

/// Bundled picture of a reaction.
pub(super) fn reaction(emoji: &str, cx: &mut App) -> Option<Arc<RenderImage>> {
    let name = emoji_to_tex_key(emoji);
    let (name, bytes) = PICTURES.into_iter().find(|(known, _)| *known == name)?;
    let kept = &mut pictures(cx).reactions;
    if let Some(image) = kept.get(name) {
        return Some(image.clone());
    }
    let image = drawable(image::load_from_memory(bytes).ok()?.to_rgba8());
    kept.insert(name, image.clone());
    Some(image)
}

/// The QR code of `text`. `None` when the text does not fit in one.
pub(super) fn code(text: &str, cx: &mut App) -> Option<Arc<RenderImage>> {
    /// Pixels to a square of the code.
    const SCALE: u32 = 8;
    let key = format!("qr-code:{text}");
    let all = pictures(cx);
    if let Some(Picture::Ready(image)) = all.kept.get(&key) {
        all.used.touch(&key);
        all.drawn.insert(key);
        return Some(image.clone());
    }
    let pixels = crate::app_core::model::chat_tools::code_picture(text, SCALE)?;
    let bytes = pixels.as_raw().len() as u64;
    let image = drawable(pixels);
    for old in keep(key, image.clone(), bytes, cx) {
        cx.drop_image(old, None);
    }
    Some(image)
}

/// A picture for the graphics card.
pub(super) fn drawable(mut pixels: image::RgbaImage) -> Arc<RenderImage> {
    // GPUI reads blue first.
    pixels.pixels_mut().for_each(|pixel| pixel.0.swap(0, 2));
    Arc::new(RenderImage::new(vec![image::Frame::new(pixels)]))
}

pub(super) fn loaded(key: String, pixels: image::RgbaImage, cx: &mut App) {
    replace(key, pixels, cx);
    cx.refresh_windows();
}

/// The same for a picture of a video: the caller has only the window drawn that shows it.
pub(super) fn replace(key: String, pixels: image::RgbaImage, cx: &mut App) {
    let bytes = pixels.as_raw().len() as u64;
    for old in keep(key, drawable(pixels), bytes, cx) {
        cx.drop_image(old, None);
    }
}

/// Keep `image` as `key`. Returns the pictures that had to go for it.
fn keep(key: String, image: Arc<RenderImage>, bytes: u64, cx: &mut App) -> Vec<Arc<RenderImage>> {
    let Pictures { kept, used, drawn, .. } = pictures(cx);
    let mut dropped = vec![kept.insert(key.clone(), Picture::Ready(image))];
    dropped.extend(used.insert_until_painted(key, bytes, drawn).iter().map(|old| kept.remove(old)));
    let pictures = dropped.into_iter().flatten().filter_map(|old| match old {
        Picture::Ready(image) => Some(image),
        _ => None,
    });
    pictures.collect()
}

/// Let the pictures go that were used longest ago, down to `budget` bytes. What is on screen stays.
pub(super) fn shrink_to(budget: u64, cx: &mut App) {
    let Pictures { kept, used, drawn, .. } = pictures(cx);
    let dropped: Vec<_> = used.shrink_to_budget(budget, drawn).iter().filter_map(|key| kept.remove(key)).collect();
    for picture in dropped {
        if let Picture::Ready(image) = picture {
            cx.drop_image(image, None);
        }
    }
}

/// Ask again for what did not load: the worker drops requests made for another account.
pub(super) fn forget_requests(cx: &mut App) {
    pictures(cx).kept.retain(|_, picture| matches!(picture, Picture::Ready(_)));
}

/// Ask again for the pictures that were refused.
pub(super) fn retry_refused(cx: &mut App) {
    pictures(cx).kept.retain(|_, picture| !matches!(picture, Picture::Missing));
    cx.refresh_windows();
}

/// `permanent` means that asking again cannot help.
pub(super) fn failed(key: &str, permanent: bool, cx: &mut App) {
    let kept = &mut pictures(cx).kept;
    let Some(Picture::Waiting(tried)) = kept.get(key) else { return };
    let (tried, key) = (*tried, key.to_owned());
    if permanent || tried >= TRIES {
        kept.insert(key, Picture::Missing);
        cx.refresh_windows();
        return;
    }
    kept.insert(key.clone(), Picture::Resting(tried));
    cx.refresh_windows();
    cx.spawn(async move |cx| {
        cx.background_executor().timer(RETRY_AFTER).await;
        cx.update(|cx| {
            let kept = &mut pictures(cx).kept;
            if matches!(kept.get(&key), Some(Picture::Resting(now)) if *now == tried) {
                kept.insert(key, Picture::Due(tried));
                cx.refresh_windows();
            }
        });
    })
    .detach();
}
