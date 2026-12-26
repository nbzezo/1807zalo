//! Where the parts of the call window go, in points.

/// Least size of the window.
pub const MIN_SIZE: (f32, f32) = (520.0, 480.0);
/// Shape of a picture whose size is not known yet.
pub const WIDE: f32 = 16.0 / 9.0;
/// Most people shown at once.
pub const MOST_TILES: usize = 6;
/// Room between two tiles.
pub const TILE_GAP: f32 = 10.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tile {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Tile {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    fn is_empty(&self) -> bool {
        self.w <= 0.0 || self.h <= 0.0
    }
}

/// Size the window opens with.
pub fn window_size(has_stage: bool) -> (f32, f32) {
    if has_stage {
        (860.0, 660.0)
    } else {
        (560.0, 520.0)
    }
}

/// Largest size with the shape `aspect` inside `room`.
pub fn fitted((width, height): (f32, f32), aspect: f32) -> (f32, f32) {
    if width / height.max(1.0) > aspect {
        (height * aspect, height)
    } else {
        (width, width / aspect)
    }
}

fn usable(aspect: f32) -> f32 {
    if aspect > 0.05 {
        aspect
    } else {
        WIDE
    }
}

/// Tiles of one shape, as large as `count` of them can be, with the last row in the middle.
pub fn gallery(count: usize, room: Tile, gap: f32, aspect: f32) -> Vec<Tile> {
    if count == 0 || room.is_empty() {
        return Vec::new();
    }
    let aspect = usable(aspect);
    let mut best: Option<(usize, usize, f32, f32, f32, usize)> = None;
    for cols in 1..=count {
        let rows = count.div_ceil(cols);
        let cell_w = (room.w - ((cols - 1) as f32) * gap) / (cols as f32);
        let cell_h = (room.h - ((rows - 1) as f32) * gap) / (rows as f32);
        if cell_w <= 0.0 || cell_h <= 0.0 {
            continue;
        }
        let w = cell_w.min(cell_h * aspect);
        let h = w / aspect;
        let area = w * h;
        let waste = rows * cols - count;
        let take = best.is_none_or(|(.., best_area, best_waste)| {
            area > best_area + 0.5 || ((area - best_area).abs() <= 0.5 && waste < best_waste)
        });
        if take {
            best = Some((cols, rows, w.floor(), h.floor(), area, waste));
        }
    }
    let Some((cols, rows, w, h, ..)) = best else {
        return Vec::new();
    };
    let grid_h = (rows as f32) * h + ((rows - 1) as f32) * gap;
    let top = room.y + ((room.h - grid_h) * 0.5).max(0.0).floor();
    let tiles = (0..count).map(|i| {
        let (row, col) = (i / cols, i % cols);
        let in_row = if row + 1 == rows { count - cols * (rows - 1) } else { cols };
        let row_w = (in_row as f32) * w + ((in_row - 1) as f32) * gap;
        let left = room.x + ((room.w - row_w) * 0.5).max(0.0).floor();
        Tile::new(left + (col as f32) * (w + gap), top + (row as f32) * (h + gap), w, h)
    });
    tiles.collect()
}

/// Tiles that keep the shape of each picture, such as that of a phone next to that of a computer.
pub fn by_shape(aspects: &[f32], room: Tile, gap: f32) -> Vec<Tile> {
    if aspects.is_empty() || room.is_empty() {
        return Vec::new();
    }
    let shapes: Vec<f32> = aspects.iter().copied().map(usable).collect();
    let middle = |free: f32| (free * 0.5).floor();
    match shapes[..] {
        [a] => {
            let w = room.w.min(room.h * a);
            let (w, h) = (w.floor(), (w / a).floor());
            vec![Tile::new(room.x + (room.w - w) * 0.5, room.y + (room.h - h) * 0.5, w, h)]
        }
        [a, b] if room.h * (a + b) + gap <= room.w => {
            let (first, second) = ((room.h * a).floor(), (room.h * b).floor());
            let left = room.x + middle(room.w - first - second - gap);
            vec![Tile::new(left, room.y, first, room.h), Tile::new(left + first + gap, room.y, second, room.h)]
        }
        [a, b] if room.w / a + room.w / b + gap <= room.h => {
            let (first, second) = ((room.w / a).floor(), (room.w / b).floor());
            let top = room.y + middle(room.h - first - second - gap);
            vec![Tile::new(room.x, top, room.w, first), Tile::new(room.x, top + first + gap, room.w, second)]
        }
        [a, b] => {
            let h = ((room.w - gap) / (a + b)).floor();
            let (first, second) = ((h * a).floor(), (h * b).floor());
            let left = room.x + middle((room.w - first - second - gap).max(0.0));
            let top = room.y + middle((room.h - h).max(0.0));
            vec![Tile::new(left, top, first, h), Tile::new(left + first + gap, top, second, h)]
        }
        _ => gallery(shapes.len(), room, gap, shapes.iter().sum::<f32>() / (shapes.len() as f32)),
    }
}

/// One large tile, and a strip of small ones for the `others`, of which some may have no room.
pub fn speaker(others: usize, room: Tile, gap: f32, aspect: f32) -> (Tile, Vec<Tile>) {
    if others == 0 || room.is_empty() {
        return (room, Vec::new());
    }
    let aspect = usable(aspect);
    let shown = |length: f32, tile: f32| others.min((((length + gap) / (tile + gap)).floor() as usize).max(1));
    let start = |length: f32, tile: f32, count: usize| {
        let taken = (count as f32) * tile + ((count - 1) as f32) * gap;
        ((length - taken) * 0.5).max(0.0).floor()
    };
    if room.w >= room.h * 1.15 {
        let w = (room.w * 0.22).floor().clamp(140.0, 210.0);
        let h = (w / aspect).floor();
        let count = shown(room.h, h);
        let top = room.y + start(room.h, h, count);
        let left = room.x + room.w - w;
        let strip = (0..count).map(|i| Tile::new(left, top + (i as f32) * (h + gap), w, h));
        (Tile::new(room.x, room.y, (room.w - w - gap).max(120.0), room.h), strip.collect())
    } else {
        let h = (room.h * 0.20).floor().clamp(84.0, 128.0);
        let w = (h * aspect).floor();
        let count = shown(room.w, w);
        let left = room.x + start(room.w, w, count);
        let top = room.y + room.h - h;
        let strip = (0..count).map(|i| Tile::new(left + (i as f32) * (w + gap), top, w, h));
        (Tile::new(room.x, room.y, room.w, (room.h - h - gap).max(120.0)), strip.collect())
    }
}

/// Where each person of a page is, if there is room. `pinned` has the large tile, unless everybody
/// is shown alike.
pub fn stage(aspects: &[f32], pinned: Option<usize>, room: Tile) -> Vec<Option<Tile>> {
    let count = aspects.len();
    let tiles = match pinned.filter(|_| count >= 2) {
        Some(pinned) => {
            let pinned = pinned.min(count - 1);
            let (main, strip) = speaker(count - 1, room, TILE_GAP, WIDE);
            let mut strip = strip.into_iter();
            return (0..count).map(|i| if i == pinned { Some(main) } else { strip.next() }).collect();
        }
        None if count <= 2 => by_shape(aspects, room, TILE_GAP),
        None => gallery(count, room, TILE_GAP, WIDE),
    };
    let mut tiles = tiles.into_iter();
    (0..count).map(|_| tiles.next().filter(|tile| !tile.is_empty())).collect()
}

/// How many people a page shows, so that nobody gets smaller than can be seen.
pub fn per_page(width: f32) -> usize {
    let cols = (width / 170.0).floor().clamp(1.0, 4.0) as usize;
    (cols * 2).min(MOST_TILES)
}

/// Width of the bar at the top, and of each of its two lists of devices.
pub fn top_bar(window_w: f32, badge_w: f32) -> (f32, f32) {
    const REFRESH: f32 = 28.0;
    const GAP: f32 = 8.0;
    const PAD: f32 = 10.0;
    let widest = (window_w - 32.0).max(320.0);
    let badge = if badge_w.is_finite() { badge_w.clamp(96.0, 172.0) } else { 132.0 };
    let fixed = badge + REFRESH + GAP * 3.0 + PAD * 2.0;
    let list = ((widest - fixed).max(160.0) * 0.5).clamp(80.0, 196.0);
    ((fixed + list * 2.0).min(widest), list)
}

/// Left edge and width of the columns of `count` round buttons around `center_x`.
pub fn dock_columns(count: usize, center_x: f32, max_w: f32) -> Vec<(f32, f32)> {
    const WIDTH: f32 = 82.0;
    const GAP: f32 = 18.0;
    let count = count.clamp(1, 8);
    let n = count as f32;
    let room = max_w.max(64.0 * n);
    let wanted = WIDTH * n + GAP * (n - 1.0);
    let (w, gap) = if wanted <= room {
        (WIDTH, GAP)
    } else {
        let w = (WIDTH * (room / wanted).clamp(0.6, 1.0)).max(64.0);
        let gap = if count > 1 { ((room - w * n) / (n - 1.0)).clamp(10.0, 18.0) } else { 0.0 };
        (w, gap)
    };
    let left = center_x - (w * n + gap * (n - 1.0)) * 0.5;
    (0..count).map(|i| (left + i as f32 * (w + gap), w)).collect()
}

/// Least height of the panel with the controls. It grows with rows that come and go, such as the
/// recording note.
pub fn controls_height(has_error: bool, rings: bool) -> f32 {
    if has_error {
        156.0
    } else if rings {
        152.0
    } else {
        170.0
    }
}
