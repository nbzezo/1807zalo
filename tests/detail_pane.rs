//! Where the detail window of a note or a task goes, and what dragging it does.

use zalo_rust::ui_core::detail_pane::{dragged, Grip, PanePlace, PaneSize, PaneState, PinHint, MIN_FLOATING, PAD};
use zalo_rust::ui_core::hover_bar::Area;

const SIZE: PaneSize = PaneSize { width: 600.0, max_content: 760.0 };
const WIDE: (f32, f32) = (1340.0, 860.0);

fn page(screen: (f32, f32)) -> Area {
    Area { left: 212.0, top: 0.0, right: screen.0, bottom: screen.1 }
}

fn floating(state: &PaneState) -> Area {
    match state.place(WIDE, page(WIDE), SIZE) {
        PanePlace::Floating(area) => area,
        other => panic!("not floating: {other:?}"),
    }
}

#[test]
fn a_narrow_window_shows_a_sheet_or_only_its_bar() {
    let mut state = PaneState { pinned: true, minimized: false, maximized: true, normal: None };
    let place = |state: &PaneState| state.place((700.0, 600.0), page((700.0, 600.0)), SIZE);
    assert_eq!(place(&state), PanePlace::Sheet(Area::sized(12.0, 12.0, 676.0, 576.0)));
    state.minimized = true;
    assert_eq!(place(&state), PanePlace::Bar);
}

#[test]
fn on_another_page_the_window_leaves_room_to_work() {
    let mut full = PaneState { maximized: true, ..PaneState::default() };
    full.carry(WIDE.0);
    assert_eq!(full, PaneState::default(), "it no longer fills the page");
    full.carry(700.0);
    assert!(full.minimized, "a sheet would cover the page that was asked for");
}

#[test]
fn beside_a_conversation_it_opens_at_the_right_until_it_is_moved() {
    let area = floating(&PaneState::default().beside(page(WIDE), 0.0, SIZE, 0.0));
    assert_eq!((area.right, area.width()), (WIDE.0 - PAD, 420.0));
    assert!(area.top >= 60.0 && area.bottom <= WIDE.1 - 120.0, "header and message box stay free: {area:?}");
    let next = floating(&PaneState::default().beside(page(WIDE), 0.0, SIZE, 36.0));
    assert_eq!((next.left, next.top), (area.left - 36.0, area.top + 36.0));
    let kept = Area::sized(300.0, 100.0, 640.0, 500.0);
    let moved = PaneState { normal: Some(kept), ..PaneState::default() };
    assert_eq!(floating(&moved.beside(page(WIDE), 0.0, SIZE, 36.0)), kept);

    let (screen, list) = ((1020.0, 668.0), 300.0);
    let state = PaneState::default().beside(page(screen), list, SIZE, 0.0);
    let PanePlace::Floating(area) = state.place(screen, page(screen), SIZE) else { panic!("it floats") };
    assert_eq!((area.left, area.width()), (212.0 + PAD, 380.0), "over the list");
    assert!(screen.0 - area.right > 400.0, "most of the narrow conversation is in view");
}

#[test]
fn a_pinned_window_is_a_column_only_where_there_is_room() {
    let mut state = PaneState::default();
    state.toggle_pin();
    assert_eq!(state.place(WIDE, page(WIDE), SIZE), PanePlace::Column);
    let small = (1020.0, 700.0);
    assert!(matches!(state.place(small, page(small), SIZE), PanePlace::Floating(_)));
    assert_eq!(PinHint::of(&state, small.0), PinHint::Unpin);
    assert_eq!(PinHint::of(&PaneState::default(), small.0), PinHint::TooNarrow);
}

#[test]
fn a_full_page_gives_way_to_the_bar_and_comes_back_to_its_old_place() {
    let kept = Area::sized(300.0, 100.0, 640.0, 500.0);
    let mut state = PaneState { normal: Some(kept), pinned: true, ..PaneState::default() };
    state.expand();
    assert!(state.fills_page());
    assert_eq!(state.place(WIDE, page(WIDE), SIZE), PanePlace::Maximized(page(WIDE).grown(-PAD)));
    state.minimized = true;
    assert!(!state.fills_page());
    assert_eq!(state.place(WIDE, page(WIDE), SIZE), PanePlace::Bar);
    state.minimized = false;
    state.float();
    assert_eq!(floating(&state), kept);
}

#[test]
fn the_window_opens_in_the_middle_of_its_page() {
    let area = floating(&PaneState::default());
    assert_eq!((area.width(), area.height()), (600.0, 860.0 * 0.85));
    assert_eq!(0.5 * (area.left + area.right), 0.5 * (212.0 + 1340.0));
}

#[test]
fn dragging_keeps_the_window_on_its_page() {
    let from = floating(&PaneState::default());
    let moved = dragged(from, Grip::Move, (30.0, -20.0), page(WIDE), SIZE);
    assert_eq!((moved.left, moved.top), (from.left + 30.0, from.top - 20.0));
    let far = dragged(from, Grip::Move, (-5000.0, 5000.0), page(WIDE), SIZE);
    assert_eq!((far.left, far.bottom), (212.0, 860.0));
    assert_eq!((far.width(), far.height()), (from.width(), from.height()));
}

#[test]
fn an_edge_follows_the_pointer_within_the_sizes_allowed() {
    let from = floating(&PaneState::default());
    let wider = dragged(from, Grip::Resize { x: 1, y: 0 }, (40.0, 900.0), page(WIDE), SIZE);
    assert_eq!((wider.left, wider.right), (from.left, from.right + 40.0));
    assert_eq!((wider.top, wider.bottom), (from.top, from.bottom));
    let widest = dragged(from, Grip::Resize { x: -1, y: 0 }, (-5000.0, 0.0), page(WIDE), SIZE);
    assert!(widest.width() <= SIZE.max_content + 2.0 * PAD);
    assert!(widest.left >= page(WIDE).left);
    let least = dragged(from, Grip::Resize { x: -1, y: -1 }, (5000.0, 5000.0), page(WIDE), SIZE);
    assert_eq!((least.width(), least.height()), MIN_FLOATING);
    assert_eq!((least.right, least.bottom), (from.right, from.bottom));
}
