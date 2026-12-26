//! Rules of the large map of a shared place: what it shows, how the wheel and the pointer move it.

use super::photo_viewer::WHEEL_NOTCH;
use crate::app_core::worker::WorkerCmd;
use crate::chat::ChatMessage;
use crate::location::{
    format_coords, google_directions_url, google_maps_url, lat_lon_to_world_px, map_preview_cache_key,
    world_px_to_lat_lon, LocationData, MAP_PREVIEW_MAX_SIDE, TILE_SIZE,
};

const LEAST_ZOOM: u8 = 3;
const MOST_ZOOM: u8 = 18;
const FIRST_ZOOM: u8 = 16;

/// Starts the keys of the large maps, which only the open one is kept of.
const LARGE: &str = "large-";

/// Width of the card about the place, and of the room around it.
pub const CARD_WIDTH: f32 = 348.0;
const CARD_LEAST_WIDTH: f32 = 200.0;
pub const CARD_MARGIN: f32 = 16.0;
pub const CARD_PADDING: f32 = 16.0;
/// Side of the round button that closes the map, and of the buttons that zoom it.
pub const CLOSE_SIDE: f32 = 36.0;
pub const TOOL_SIDE: f32 = 38.0;
/// Room between these buttons and the edges of the map.
pub const TOOL_MARGIN: f32 = 14.0;
/// The buttons that zoom stay above the words about the source.
pub const TOOLS_BOTTOM: f32 = 42.0;

pub const LOADING: &str = "Đang tải bản đồ chi tiết…";
pub const SOURCE: &str = "© OpenStreetMap contributors";
pub const COPIED: &str = "Đã sao chép tọa độ";
/// Said when the map cannot be asked for.
pub const NO_WORKER: &str = "Kết nối nền không khả dụng";

/// A picture of the map that is here, which is shown until the next one comes.
#[derive(Debug, Clone, PartialEq)]
struct Drawn {
    key: String,
    center: (f64, f64),
    zoom: u8,
    size: [u32; 2],
}

/// Where a picture of the map is drawn.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placed<'a> {
    pub key: &'a str,
    /// How far its middle is from the middle of the map.
    pub offset: (f32, f32),
    pub size: (f32, f32),
}

/// A shared place on a map that can be moved and zoomed.
#[derive(Debug, Clone, PartialEq)]
pub struct MapView {
    /// Conversation it was opened from. The map closes with it.
    thread_id: String,
    place: LocationData,
    sender: String,
    time: String,
    /// Latitude and longitude of the middle of the map.
    center: (f64, f64),
    zoom: u8,
    /// How far the map is dragged, until the pointer lets go of it.
    drag: (f32, f32),
    /// How far the wheel moved since the last step of the zoom.
    wheel: f32,
    /// Key of the picture that belongs here now.
    wanted: String,
    drawn: Option<Drawn>,
}

impl MapView {
    pub fn new(place: &LocationData, sender: &str, time: &str) -> Self {
        Self {
            center: (place.lat, place.lon),
            place: place.clone(),
            sender: sender.to_owned(),
            time: time.to_owned(),
            zoom: FIRST_ZOOM,
            drag: (0.0, 0.0),
            wheel: 0.0,
            thread_id: String::new(),
            wanted: String::new(),
            drawn: None,
        }
    }

    /// Tie the map to the conversation it was opened from.
    pub fn of_thread(self, thread_id: &str) -> Self {
        Self { thread_id: thread_id.to_owned(), ..self }
    }

    pub fn thread_id(&self) -> &str {
        &self.thread_id
    }

    pub fn place(&self) -> &LocationData {
        &self.place
    }

    pub fn zoom(&self) -> u8 {
        self.zoom
    }

    pub fn center(&self) -> (f64, f64) {
        self.center
    }

    pub fn dragged(&self) -> (f32, f32) {
        self.drag
    }

    pub fn coords(&self) -> String {
        format_coords(self.place.lat, self.place.lon)
    }

    pub fn heading(&self) -> &str {
        filled(self.place.label.as_deref()).unwrap_or("Bản đồ vị trí")
    }

    pub fn address(&self) -> Option<&str> {
        filled(self.place.address.as_deref())
    }

    /// Who shared the place, and when.
    pub fn sent(&self) -> Option<String> {
        match (filled(Some(&self.sender)), filled(Some(&self.time))) {
            (Some(sender), Some(time)) => Some(format!("{sender} gửi lúc {time}")),
            (Some(sender), None) => Some(format!("{sender} gửi")),
            (None, time) => time.map(|time| format!("Gửi lúc {time}")),
        }
    }

    pub fn google_url(&self) -> String {
        google_maps_url(self.place.lat, self.place.lon)
    }

    /// Address that shows the way to the place.
    pub fn directions_url(&self) -> String {
        google_directions_url(self.place.lat, self.place.lon)
    }

    /// Key of the picture of a map of this size, and what asks the worker for it.
    pub fn picture(&mut self, [width, height]: [u32; 2]) -> (String, WorkerCmd) {
        let ((lat, lon), zoom) = (self.center, self.zoom);
        let key = format!("{LARGE}{}", map_preview_cache_key(lat, lon, zoom, width, height));
        self.wanted.clone_from(&key);
        (key.clone(), WorkerCmd::FetchMapPreview { key, lat, lon, zoom, width, height })
    }

    /// The picture asked for last, of the given size, is here. Returns the key of the one it
    /// replaces, which is not needed any more.
    pub fn came(&mut self, size: [u32; 2]) -> Option<String> {
        if self.drawn.as_ref().is_some_and(|drawn| drawn.key == self.wanted) {
            return None;
        }
        let drawn = Drawn { key: self.wanted.clone(), center: self.center, zoom: self.zoom, size };
        self.drawn.replace(drawn).map(|old| old.key)
    }

    /// The picture to draw, which may still be the one before the last step.
    pub fn drawn(&self) -> Option<Placed<'_>> {
        let drawn = self.drawn.as_ref()?;
        let scale = 2_f32.powi(i32::from(self.zoom) - i32::from(drawn.zoom));
        let [width, height] = drawn.size.map(|side| side as f32 * scale);
        Some(Placed { key: &drawn.key, offset: self.offset_of(drawn.center), size: (width, height) })
    }

    /// Whether the picture with this key is one of the open map.
    pub fn uses(&self, key: &str) -> bool {
        self.wanted == key || self.drawn.as_ref().is_some_and(|drawn| drawn.key == key)
    }

    /// Show `steps` levels more, or fewer.
    pub fn zoom_by(&mut self, steps: i32) {
        let zoom = (i32::from(self.zoom) + steps).max(i32::from(LEAST_ZOOM)).min(i32::from(MOST_ZOOM));
        self.zoom = u8::try_from(zoom).unwrap_or(FIRST_ZOOM);
        self.drag = (0.0, 0.0);
    }

    /// The wheel moved by `points`. One notch is one level, however many frames it is spread over.
    pub fn wheel(&mut self, points: f32) {
        self.wheel += points;
        let steps = (self.wheel / WHEEL_NOTCH).round();
        if steps != 0.0 {
            self.wheel -= steps * WHEEL_NOTCH;
            self.zoom_by(steps as i32);
        }
    }

    pub fn drag(&mut self, by: (f32, f32)) {
        self.drag = (self.drag.0 + by.0, self.drag.1 + by.1);
    }

    /// The pointer let go: what was dragged to the middle is the middle now.
    pub fn release(&mut self) {
        let (x, y) = std::mem::take(&mut self.drag);
        if x * x + y * y > 1.0 {
            let (across, down) = lat_lon_to_world_px(self.center.0, self.center.1, self.zoom);
            self.center = world_px_to_lat_lon(across - f64::from(x), down - f64::from(y), self.zoom);
        }
    }

    /// Back to the place.
    pub fn recenter(&mut self) {
        self.center = (self.place.lat, self.place.lon);
        self.drag = (0.0, 0.0);
    }

    /// How far the tip of the pin is from the middle of the map.
    pub fn pin(&self) -> (f32, f32) {
        self.offset_of((self.place.lat, self.place.lon))
    }

    /// How far a point is from the middle of the map, which goes around the world.
    fn offset_of(&self, (lat, lon): (f64, f64)) -> (f32, f32) {
        let (x, y) = lat_lon_to_world_px(lat, lon, self.zoom);
        let (middle_x, middle_y) = lat_lon_to_world_px(self.center.0, self.center.1, self.zoom);
        let world = f64::from(TILE_SIZE) * f64::from(1_u32 << self.zoom);
        let mut across = x - middle_x;
        if across.abs() > world * 0.5 {
            across -= world.copysign(across);
        }
        (across as f32 + self.drag.0, (y - middle_y) as f32 + self.drag.1)
    }
}

/// Whether the key is that of a large map.
pub fn is_large(key: &str) -> bool {
    key.starts_with(LARGE)
}

/// Width of the card about the place on a map `width` wide, beside the buttons that zoom.
pub fn card_width(width: f32) -> f32 {
    (width - 2.0 * CARD_MARGIN - TOOL_SIDE - TOOL_MARGIN).clamp(CARD_LEAST_WIDTH, CARD_WIDTH)
}

/// Who shared the place in `msg`, in a conversation named `thread_name`.
pub fn sharer<'a>(msg: &'a ChatMessage, thread_name: &'a str) -> &'a str {
    match msg.sender.trim() {
        _ if msg.is_outgoing => "Tôi",
        "" => thread_name,
        _ => &msg.sender,
    }
}

fn filled(text: Option<&str>) -> Option<&str> {
    text.map(str::trim).filter(|text| !text.is_empty())
}

/// Room below the card. The words about the source stay readable when there is no room beside it.
pub fn card_bottom(width: f32) -> f32 {
    const SOURCE_ROOM: f32 = 200.0;
    if width < CARD_MARGIN + card_width(width) + SOURCE_ROOM {
        CARD_MARGIN + 18.0
    } else {
        CARD_MARGIN
    }
}

/// Size of the picture that covers a map of the given size. It only changes in steps, so that a
/// window being resized does not ask for a map each time.
pub fn map_size((width, height): (f32, f32)) -> [u32; 2] {
    const STEP: u32 = 64;
    [width, height].map(|side| (side.max(1.0).ceil() as u32).div_ceil(STEP).min(MAP_PREVIEW_MAX_SIDE / STEP) * STEP)
}
