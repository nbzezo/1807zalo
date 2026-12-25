//! Photos loaded by the worker, kept on the graphics card while they are in use.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use gpui::{App, Global, RenderImage};

use crate::app_core::textures::{avatar_key, fetch_avatar};
use crate::app_core::worker::WORKER_TX;
use crate::media_resources::ResourceLru;

/// Most memory the photos take, in bytes.
const BUDGET: u64 = 24 * 1024 * 1024;
/// Pause before a photo that did not load is asked for again, and how often that happens.
const RETRY_AFTER: Duration = Duration::from_secs(30);
const TRIES: u8 = 3;

enum Picture {
    /// Asked for this many times.
    Waiting(u8),
    Ready(Arc<RenderImage>),
    /// Failed this many times and is due again.
    Due(u8),
    Missing,
}

struct Pictures {
    kept: HashMap<String, Picture>,
    used: ResourceLru,
}

impl Global for Pictures {}

fn pictures(cx: &mut App) -> &mut Pictures {
    if !cx.has_global::<Pictures>() {
        cx.set_global(Pictures { kept: HashMap::new(), used: ResourceLru::new(BUDGET) });
    }
    cx.global_mut::<Pictures>()
}

/// The avatar photo at `url`. The first call asks for it; the windows are drawn again when it comes.
pub(super) fn avatar(url: &str, cx: &mut App) -> Option<Arc<RenderImage>> {
    let key = avatar_key(url);
    let Pictures { kept, used } = pictures(cx);
    let tried = match kept.get(&key) {
        Some(Picture::Ready(image)) => {
            used.touch(&key);
            return Some(image.clone());
        }
        Some(Picture::Waiting(_) | Picture::Missing) => return None,
        Some(Picture::Due(tried)) => *tried,
        None => 0,
    };
    if WORKER_TX.get().is_some_and(|tx| tx.send(fetch_avatar(url)).is_ok()) {
        kept.insert(key, Picture::Waiting(tried + 1));
    }
    None
}

pub(super) fn loaded(key: String, mut pixels: image::RgbaImage, cx: &mut App) {
    let bytes = pixels.as_raw().len() as u64;
    // GPUI reads blue first.
    pixels.pixels_mut().for_each(|pixel| pixel.0.swap(0, 2));
    let image = Arc::new(RenderImage::new(vec![image::Frame::new(pixels)]));
    let Pictures { kept, used } = pictures(cx);
    let mut dropped = vec![kept.insert(key.clone(), Picture::Ready(image))];
    dropped.extend(used.insert(key, bytes).iter().map(|old| kept.remove(old)));
    for old in dropped.into_iter().flatten() {
        if let Picture::Ready(image) = old {
            cx.drop_image(image, None);
        }
    }
    cx.refresh_windows();
}

/// Ask again for what did not load: the worker drops requests made for another account.
pub(super) fn forget_requests(cx: &mut App) {
    pictures(cx).kept.retain(|_, picture| matches!(picture, Picture::Ready(_)));
}

/// `permanent` means that asking again cannot help.
pub(super) fn failed(key: &str, permanent: bool, cx: &mut App) {
    let kept = &mut pictures(cx).kept;
    let Some(Picture::Waiting(tried)) = kept.get(key) else { return };
    let (tried, key) = (*tried, key.to_owned());
    if permanent || tried >= TRIES {
        kept.insert(key, Picture::Missing);
        return;
    }
    cx.spawn(async move |cx| {
        cx.background_executor().timer(RETRY_AFTER).await;
        cx.update(|cx| {
            let kept = &mut pictures(cx).kept;
            if matches!(kept.get(&key), Some(Picture::Waiting(now)) if *now == tried) {
                kept.insert(key, Picture::Due(tried));
                cx.refresh_windows();
            }
        });
    })
    .detach();
}
