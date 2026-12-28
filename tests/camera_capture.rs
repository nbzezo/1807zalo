//! The camera of a call, with cameras made up here: no device and no helper process is used.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ctdozlite_native_video_capture::{CameraDevice, RawFrame};
use ctdozlite_native_video_codec::VideoDecoder;
use zalo_rust::camera_capture::{named, run, sent_size, Cameras, Frames, Output, Wishes};

/// Counts how many are open.
struct Fake {
    size: (u32, u32),
    frames: usize,
    shade: u8,
    open: Arc<AtomicUsize>,
}

impl Frames for Fake {
    fn next(&mut self, _: Duration) -> anyhow::Result<Option<RawFrame>> {
        std::thread::sleep(Duration::from_millis(3));
        anyhow::ensure!(self.frames > 0, "unplugged");
        self.frames -= 1;
        self.shade ^= 1;
        let (width, height) = self.size;
        Ok(Some(RawFrame { width, height, rgb: vec![self.shade; (width * height * 3) as usize] }))
    }
}

impl Drop for Fake {
    fn drop(&mut self) {
        self.open.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Each `(name, frames)` can be opened once; a camera without frames cannot be opened.
#[derive(Default)]
struct Set {
    names: Vec<&'static str>,
    plan: Arc<Mutex<VecDeque<(&'static str, usize)>>>,
    open: Arc<AtomicUsize>,
    looked_again: Arc<AtomicUsize>,
}

impl Cameras for Set {
    fn names(&mut self, again: bool) -> Vec<String> {
        self.looked_again.fetch_add(usize::from(again), Ordering::SeqCst);
        self.names.iter().map(|name| name.to_string()).collect()
    }

    fn open(&mut self, name: &str) -> anyhow::Result<Box<dyn Frames>> {
        let mut plan = self.plan.lock().unwrap();
        let next = plan.iter().position(|(planned, _)| *planned == name).and_then(|at| plan.remove(at));
        let Some((_, frames)) = next.filter(|(_, frames)| *frames > 0) else { anyhow::bail!("busy") };
        assert_eq!(self.open.fetch_add(1, Ordering::SeqCst), 0, "one camera at a time");
        Ok(Box::new(Fake { size: (320, 240), frames, shade: 100, open: self.open.clone() }))
    }
}

struct Call {
    stop: Arc<AtomicBool>,
    on: Arc<AtomicBool>,
    whole_picture: Arc<AtomicBool>,
    chosen: Arc<Mutex<String>>,
    out: Arc<Mutex<Vec<Output>>>,
    open: Arc<AtomicUsize>,
    looked_again: Arc<AtomicUsize>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Call {
    fn new(on: bool, names: &[&'static str], plan: &[(&'static str, usize)]) -> Self {
        let mut set = Set { names: names.to_vec(), ..Set::default() };
        set.plan.lock().unwrap().extend(plan);
        let flag = |value| Arc::new(AtomicBool::new(value));
        let (stop, on, whole_picture) = (flag(false), flag(on), flag(false));
        let wishes = Wishes { stop: stop.clone(), on: on.clone(), whole_picture: whole_picture.clone() };
        let (chosen, out) = (Arc::new(Mutex::new(String::new())), Arc::new(Mutex::new(Vec::new())));
        let (open, looked_again) = (set.open.clone(), set.looked_again.clone());
        let (pick, sink) = (chosen.clone(), out.clone());
        let thread = std::thread::spawn(move || {
            run(&wishes, &mut set, &|| pick.lock().unwrap().clone(), &mut |output| sink.lock().unwrap().push(output));
        });
        Self { stop, on, whole_picture, chosen, out, open, looked_again, thread: Some(thread) }
    }

    fn until(&self, what: &str, mut done: impl FnMut(&[Output]) -> bool) {
        let start = Instant::now();
        while !done(&self.out.lock().unwrap()) {
            assert!(start.elapsed() < Duration::from_secs(30), "never: {what}");
            std::thread::sleep(Duration::from_millis(2));
        }
    }
}

impl Drop for Call {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let ended = self.thread.take().map(|thread| thread.join().is_ok());
        if !std::thread::panicking() {
            assert_eq!(ended, Some(true));
            assert_eq!(self.open.load(Ordering::SeqCst), 0, "the camera is closed after the call");
        }
    }
}

fn opened(out: &[Output]) -> Vec<String> {
    out.iter().filter_map(|o| if let Output::Opened(name) = o { Some(name.clone()) } else { None }).collect()
}

fn units(out: &[Output]) -> Vec<(&[u8], bool)> {
    out.iter()
        .filter_map(|o| if let Output::Unit { au, whole } = o { Some((au.as_slice(), *whole)) } else { None })
        .collect()
}

fn none_left(out: &[Output]) -> Option<bool> {
    out.iter().find_map(|o| if let Output::NoCamera { any } = o { Some(*any) } else { None })
}

#[test]
fn the_other_end_can_decode_from_every_whole_picture() {
    let call = Call::new(true, &["Cam"], &[("Cam", usize::MAX)]);
    call.until("two whole pictures", |out| units(out).iter().filter(|unit| unit.1).count() >= 2);
    let out = call.out.lock().unwrap();
    let units = units(&out);
    assert!(units[0].1, "the first can be decoded on its own");
    let second = units.iter().skip(1).position(|unit| unit.1).unwrap() + 1;
    assert_eq!(second, 24, "once a second");
    let mut decoder = VideoDecoder::new().unwrap();
    let frame = units[second..].iter().find_map(|(au, _)| decoder.decode(au).unwrap()).unwrap();
    assert_eq!((frame.width, frame.height), (320, 240));
    let preview = out.iter().find_map(|o| if let Output::Preview(p) = o { Some(p.dimensions()) } else { None });
    assert_eq!(preview, Some((320, 240)));
}

#[test]
fn a_whole_picture_is_sent_when_the_other_end_asks() {
    let call = Call::new(true, &["Cam"], &[("Cam", usize::MAX)]);
    call.until("a few pictures", |out| units(out).len() > 3);
    // Asked right after a whole one, it cannot be the one that is due anyway.
    call.until("a scheduled one", |out| units(out).last().is_some_and(|unit| unit.1));
    let before = units(&call.out.lock().unwrap()).len();
    call.whole_picture.store(true, Ordering::SeqCst);
    call.until("the asked one", |out| units(out)[before..].iter().any(|unit| unit.1));
    let at = units(&call.out.lock().unwrap())[before..].iter().position(|unit| unit.1).unwrap();
    assert!(at < 20, "{at}");
    assert!(!call.whole_picture.load(Ordering::SeqCst));
}

#[test]
fn switching_off_closes_the_camera_and_on_opens_it_again() {
    let call = Call::new(false, &["Cam"], &[("Cam", usize::MAX), ("Cam", usize::MAX)]);
    std::thread::sleep(Duration::from_millis(120));
    assert!(call.out.lock().unwrap().is_empty(), "it stays closed until it is switched on");
    call.on.store(true, Ordering::SeqCst);
    call.until("a picture", |out| !units(out).is_empty());
    call.on.store(false, Ordering::SeqCst);
    call.until("closed", |_| call.open.load(Ordering::SeqCst) == 0);
    let seen = call.out.lock().unwrap().len();
    std::thread::sleep(Duration::from_millis(60));
    assert_eq!(call.out.lock().unwrap().len(), seen, "nothing is sent while it is off");
    call.on.store(true, Ordering::SeqCst);
    call.until("a new picture", |out| out.len() > seen + 2);
    assert!(units(&call.out.lock().unwrap()[seen..])[0].1, "and starts with a whole picture");
}

#[test]
fn another_camera_is_used_when_the_first_is_busy_and_picking_one_changes_it() {
    let call = Call::new(true, &["A", "B"], &[("A", usize::MAX), ("B", usize::MAX)]);
    call.until("the first camera", |out| !units(out).is_empty());
    *call.chosen.lock().unwrap() = "B".to_owned();
    call.until("the picked one", |out| opened(out) == ["A", "B"]);

    let call = Call::new(true, &["Busy", "B"], &[("Busy", 0), ("B", usize::MAX)]);
    call.until("the second camera", |out| !units(out).is_empty());
    assert_eq!(opened(&call.out.lock().unwrap()), ["B"]);
}

#[test]
fn an_unplugged_camera_is_tried_once_more_and_then_the_user_is_told_once() {
    let call = Call::new(true, &["Cam"], &[("Cam", 5)]);
    call.until("told", |out| none_left(out).is_some());
    std::thread::sleep(Duration::from_millis(450));
    let out = call.out.lock().unwrap();
    assert_eq!(none_left(&out), Some(true), "there is a camera, but it does not work");
    assert_eq!(out.iter().filter(|o| matches!(o, Output::NoCamera { .. })).count(), 1);
    assert_eq!(out.iter().filter(|o| matches!(o, Output::Failed(..))).count(), 2);
    drop(out);
    let none = Call::new(true, &[], &[]);
    none.until("told", |out| none_left(out) == Some(false));
    assert_eq!(none.looked_again.load(Ordering::SeqCst), 1, "looked for once more, not again and again");
}

#[test]
fn a_camera_that_stops_at_once_is_not_opened_for_ever() {
    let plan = [("Cam", 2); 50];
    let call = Call::new(true, &["Cam"], &plan);
    call.until("told", |out| none_left(out).is_some());
    assert_eq!(opened(&call.out.lock().unwrap()).len(), 2);
}

#[test]
fn the_picture_keeps_its_shape_and_is_never_larger_than_needed() {
    assert_eq!(sent_size((640, 480)), (640, 480));
    assert_eq!(sent_size((1280, 720)), (640, 360));
    assert_eq!(sent_size((1920, 1088)), (640, 362));
    assert_eq!(sent_size((480, 640)), (360, 480));
    assert_eq!(sent_size((320, 240)), (320, 240));
    assert_eq!(sent_size((1, 1)), (16, 16));
}

#[test]
fn cameras_of_one_name_can_be_told_apart() {
    let device = |label: &str, id: &str| CameraDevice { id: id.into(), label: label.into() };
    let found = vec![
        device("HD Webcam ", "1"),
        device("IR Camera", "2"),
        device("HD Webcam", "3"),
        device("", "4"),
        device("HD Webcam", "5"),
    ];
    let pairs = named(found);
    let pairs: Vec<_> = pairs.iter().map(|(name, id)| (name.as_str(), id.as_str())).collect();
    assert_eq!(pairs, [("HD Webcam", "1"), ("HD Webcam (2)", "3"), ("Camera", "4"), ("HD Webcam (3)", "5")]);
}
