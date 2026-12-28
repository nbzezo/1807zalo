//! Where a small window stands inside the main one, after the user moved it or pulled at its edges.

/// Place inside the main window, in points.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Area {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

/// Outer place of a window whose inner part shall be at `area` (left, top, width and height). `borders`:
/// how much wider and higher the window is than that part, half of it on either side, as GPUI counts.
#[must_use]
pub fn with_borders([x, y, width, height]: [i32; 4], (across, down): (i32, i32)) -> [i32; 4] {
    [x - across / 2, y - down / 2, width + across, height + down]
}

/// The sides that are pulled: `-1` for the left or upper one, `1` for the right or lower one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Edge {
    pub across: i8,
    pub down: i8,
}

impl Edge {
    /// Every side, then every corner, which lies over the sides.
    pub const ALL: [Self; 8] = [
        Self { across: 0, down: -1 },
        Self { across: 0, down: 1 },
        Self { across: -1, down: 0 },
        Self { across: 1, down: 0 },
        Self { across: -1, down: -1 },
        Self { across: 1, down: -1 },
        Self { across: -1, down: 1 },
        Self { across: 1, down: 1 },
    ];
}

/// Length pulled from `start` to `at` on one axis: where it begins and how long it is.
fn pulled((start, length): (f32, f32), side: i8, at: f32, least: f32, room: f32) -> (f32, f32) {
    let end = start + length;
    match side {
        0 => (start, length),
        1.. => (start, at.min(room).max(start + least) - start),
        _ => {
            let start = at.max(0.0).min(end - least);
            (start, end - start)
        }
    }
}

impl Area {
    /// The same window wholly inside `room`, or as much of it as fits.
    pub fn inside(self, room: (f32, f32)) -> Self {
        let (width, height) = (self.width.min(room.0), self.height.min(room.1));
        let x = self.x.min(room.0 - width).max(0.0);
        let y = self.y.min(room.1 - height).max(0.0);
        Self { x, y, width, height }
    }

    /// With its corner at `at`.
    pub fn moved_to(self, at: (f32, f32), room: (f32, f32)) -> Self {
        Self { x: at.0, y: at.1, ..self }.inside(room)
    }

    /// With `edge` pulled to `at`, never smaller than `least`.
    pub fn pulled_to(self, edge: Edge, at: (f32, f32), least: (f32, f32), room: (f32, f32)) -> Self {
        let (x, width) = pulled((self.x, self.width), edge.across, at.0, least.0, room.0);
        let (y, height) = pulled((self.y, self.height), edge.down, at.1, least.1, room.1);
        Self { x, y, width, height }.inside(room)
    }

    /// The same for a window that stays in the middle of `room`: the other side follows.
    pub fn pulled_around_middle(self, edge: Edge, at: (f32, f32), least: (f32, f32), room: (f32, f32)) -> Self {
        let length = |now: f32, side: i8, at: f32, least: f32, room: f32| match side {
            0 => now,
            side => (f32::from(side.signum()) * (2.0 * at - room)).max(least).min(room),
        };
        let width = length(self.width, edge.across, at.0, least.0, room.0);
        let height = length(self.height, edge.down, at.1, least.1, room.1);
        Self { x: 0.5 * (room.0 - width), y: 0.5 * (room.1 - height), width, height }
    }
}
