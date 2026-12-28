//! Small windows that are moved and resized stay whole and inside the main window.

use zalo_rust::ui_core::window_place::{with_borders, Area, Edge};

const ROOM: (f32, f32) = (800.0, 600.0);
const LEAST: (f32, f32) = (200.0, 150.0);
const START: Area = Area { x: 100.0, y: 50.0, width: 400.0, height: 300.0 };

fn pull(across: i8, down: i8, at: (f32, f32)) -> Area {
    START.pulled_to(Edge { across, down }, at, LEAST, ROOM)
}

#[test]
fn a_moved_window_stays_inside() {
    assert_eq!(START.moved_to((30.0, 40.0), ROOM), Area { x: 30.0, y: 40.0, ..START });
    assert_eq!(START.moved_to((-50.0, 900.0), ROOM), Area { x: 0.0, y: 300.0, ..START });
}

#[test]
fn it_shrinks_with_the_main_window() {
    let small = START.inside((300.0, 200.0));
    assert_eq!(small, Area { x: 0.0, y: 0.0, width: 300.0, height: 200.0 });
}

#[test]
fn the_side_across_from_the_pulled_one_stays() {
    assert_eq!(pull(1, 1, (600.0, 500.0)), Area { width: 500.0, height: 450.0, ..START });
    assert_eq!(pull(-1, 0, (20.0, 999.0)), Area { x: 20.0, width: 480.0, ..START });
    assert_eq!(pull(0, -1, (999.0, 10.0)), Area { y: 10.0, height: 340.0, ..START });
}

#[test]
fn it_does_not_get_smaller_than_it_may_or_leave_the_main_window() {
    assert_eq!(pull(1, 1, (0.0, 0.0)), Area { width: 200.0, height: 150.0, ..START });
    assert_eq!(pull(-1, -1, (700.0, 700.0)), Area { x: 300.0, y: 200.0, width: 200.0, height: 150.0 });
    assert_eq!(pull(1, 0, (5000.0, 0.0)), Area { width: 700.0, ..START });
}

#[test]
fn a_window_in_the_middle_grows_and_shrinks_on_both_sides() {
    let middle = Area { x: 200.0, y: 150.0, width: 400.0, height: 300.0 };
    let pull = |across, down, at| middle.pulled_around_middle(Edge { across, down }, at, LEAST, ROOM);
    assert_eq!(pull(1, 0, (650.0, 0.0)), Area { x: 150.0, width: 500.0, ..middle });
    assert_eq!(pull(-1, 0, (150.0, 0.0)), Area { x: 150.0, width: 500.0, ..middle });
    assert_eq!(pull(0, 1, (0.0, 500.0)), Area { y: 100.0, height: 400.0, ..middle });
    assert_eq!(pull(1, 1, (0.0, 0.0)), Area { x: 300.0, y: 225.0, width: 200.0, height: 150.0 });
    assert_eq!(pull(1, 1, (5000.0, 5000.0)), Area { x: 0.0, y: 0.0, width: 800.0, height: 600.0 });
}

/// Windows keeps 8 pixels at the left, the right and below around what the popup draws.
#[test]
fn the_borders_of_the_system_go_around_what_is_drawn() {
    assert_eq!(with_borders([1000, 700, 395, 170], (16, 8)), [992, 696, 411, 178]);
    assert_eq!(with_borders([10, 20, 30, 40], (0, 0)), [10, 20, 30, 40]);
}
