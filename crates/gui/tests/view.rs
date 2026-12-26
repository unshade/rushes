//! Drives the real window content without a screen: finds buttons by their label and clicks them.
#![allow(
    clippy::indexing_slicing,
    clippy::unwrap_used,
    reason = "test helpers: clippy only exempts #[test] functions by itself"
)]

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        mpsc::{Sender, channel},
    },
};

use eframe::egui::{DroppedFile, accesskit::Role, vec2};
use egui_kittest::{Harness, kittest::Queryable};
use rushes_domain::{
    Clip, FORMAT, FrameRate, Look, LutId, Media, MediaId, Project, ProjectData, Shot, ShotId,
    Timeline, TimelineId,
};
use rushes_engine::{Edit, Incoming, LutLibrary, Reply, Request};
use rushes_gui::{EditorView, Player, PlayerPicture, PlayerStatus, Services};

fn project() -> Project {
    let rate = FrameRate::new(60, 1).unwrap();
    let names = ["lake", "ridge", "peak"];
    let timeline = |width, height| Timeline {
        width,
        height,
        rate,
        clips: names
            .iter()
            .map(|name| Clip {
                shot: ShotId((*name).into()),
                frames: 100,
                dissolve: 0,
            })
            .collect(),
    };
    Project::try_from(ProjectData {
        format: FORMAT,
        media: ["a", "b"]
            .map(|name| {
                let media = Media {
                    path: format!("{name}.mp4").into(),
                    rate,
                    frames: 1000,
                    lut: Some("../LUT/Camera D-Log.cube".into()),
                };
                (MediaId(name.into()), media)
            })
            .into(),
        luts: BTreeMap::new(),
        music: None,
        shots: names
            .iter()
            .map(|name| {
                let shot = Shot {
                    media: MediaId("a".into()),
                    start: 90,
                    end: 190,
                    look: Look::default(),
                };
                (ShotId((*name).into()), shot)
            })
            .collect(),
        timelines: BTreeMap::from([
            (TimelineId("classic".into()), timeline(1920, 1080)),
            (TimelineId("short".into()), timeline(1080, 1920)),
        ]),
    })
    .unwrap()
}

/// Plays ten pictures, one per redraw, as if the clip after them was not ready.
#[derive(Default)]
struct TenPictures {
    next: Option<u64>,
    left: u8,
}

impl Player for TenPictures {
    fn prepare(&mut self, _: &Project, _: &TimelineId) {
        self.next = None;
    }

    fn status(&mut self) -> PlayerStatus {
        PlayerStatus::Ready
    }

    fn look_at(&mut self, _: u64) {}

    fn can_play(&mut self, _: u64) -> bool {
        true
    }

    fn play(&mut self, from: u64) -> Result<(), String> {
        (self.next, self.left) = (Some(from), 10);
        Ok(())
    }

    fn pause(&mut self) {
        self.next = None;
    }

    fn is_playing(&self) -> bool {
        self.next.is_some()
    }

    fn next_picture(&mut self) -> Option<PlayerPicture> {
        let frame = self.next?;
        self.left = self.left.saturating_sub(1);
        self.next = (self.left > 0).then_some(frame.saturating_add(1));
        Some(PlayerPicture {
            frame,
            size: (2, 2),
            pixels: vec![128; 12],
        })
    }
}

#[derive(Debug)]
struct BadLut;

impl DroppedFile for BadLut {
    fn path(&self) -> &Path {
        Path::new("bad.cube")
    }

    fn bytes(&self) -> Result<Vec<u8>, String> {
        Ok(Vec::new())
    }
}

/// A library holding `teal`, where any file but `bad.cube` can be installed.
struct Luts(Mutex<Vec<String>>);

impl LutLibrary for Luts {
    fn list(&self) -> Result<Vec<String>, String> {
        Ok(self.0.lock().unwrap().clone())
    }

    fn install(&self, file: &Path) -> Result<String, String> {
        if file == Path::new("bad.cube") {
            return Err("not a LUT".to_owned());
        }
        let name = file.file_stem().unwrap().to_str().unwrap().to_owned();
        self.0.lock().unwrap().push(name.clone());
        Ok(name)
    }

    fn copy_to_project(&self, name: &str, _: &Path) -> Result<PathBuf, String> {
        Ok(format!("luts/{name}.cube").into())
    }
}

type Window = Harness<'static, Option<EditorView>>;
type Saved = Arc<Mutex<Vec<Project>>>;

/// The window, and the projects it has saved. Saving fails once `saved` holds two projects.
fn window() -> (Window, Saved) {
    let (harness, saved, _) = connected_window();
    (harness, saved)
}

/// The same, with a way to send requests as another program would.
fn connected_window() -> (Window, Saved, Sender<Incoming>) {
    let (requests, incoming) = channel();
    let mut incoming = Some(incoming);
    let saved = Arc::new(Mutex::new(Vec::new()));
    let log = Arc::clone(&saved);
    let mut harness = Harness::builder()
        .with_size([1200.0, 880.0])
        .build_ui_state(
            move |ui, view: &mut Option<EditorView>| {
                let log = Arc::clone(&log);
                let view = view.get_or_insert_with(|| {
                    let incoming = incoming.take();
                    EditorView::new(
                        ui.ctx(),
                        "Holiday",
                        project(),
                        Services {
                            luts: Box::new(Luts(Mutex::new(vec![
                                "Camera D-Log".to_owned(),
                                "teal".to_owned(),
                            ]))),
                            choose_lut: Box::new(|| Some("/downloads/sunset.cube".into())),
                            folder: "/videos".into(),
                            listen: Box::new(|_| incoming.ok_or("already open".to_owned())),
                            player: Box::new(TenPictures::default()),
                            load: Box::new(|_| Err("no pictures in tests".to_owned())),
                            save: Box::new(move |project| {
                                let mut log = log.lock().unwrap();
                                if log.len() == 2 {
                                    return Err("the disk is full".to_owned());
                                }
                                log.push(project.clone());
                                Ok(())
                            }),
                        },
                    )
                });
                view.answer_requests(ui.ctx());
                view.show(ui);
            },
            None,
        );
    harness.run_steps(3);
    (harness, saved, requests)
}

fn click(harness: &mut Harness<'_, Option<EditorView>>, label: &str) {
    harness.get_by_role_and_label(Role::Button, label).click();
    harness.run_steps(3);
}

fn data<'a>(harness: &'a Harness<'_, Option<EditorView>>) -> &'a ProjectData {
    harness.state().as_ref().unwrap().project().data()
}

fn order(harness: &Harness<'_, Option<EditorView>>, timeline: &str) -> Vec<String> {
    data(harness).timelines[&TimelineId(timeline.into())]
        .clips
        .iter()
        .map(|clip| clip.shot.0.clone())
        .collect()
}

#[test]
fn starting_a_shot_later_can_be_undone_and_redone() {
    let (mut window, _) = window();
    let start = |window: &Harness<'_, _>| data(window).shots[&ShotId("ridge".into())].start;
    click(&mut window, "ridge");

    click(&mut window, "+1 s");
    assert_eq!(start(&window), 150);

    click(&mut window, "Undo");
    assert_eq!(start(&window), 90);

    click(&mut window, "Redo");
    assert_eq!(start(&window), 150);
}

#[test]
fn a_shot_cannot_start_before_its_source() {
    let (mut window, _) = window();
    click(&mut window, "ridge");

    click(&mut window, "-1 s");
    click(&mut window, "-1 s");

    let shot = &data(&window).shots[&ShotId("ridge".into())];
    assert_eq!((shot.start, shot.end), (0, 100));
}

#[test]
fn a_moved_clip_stays_selected_and_other_timelines_do_not_change() {
    let (mut window, _) = window();
    click(&mut window, "lake");

    click(&mut window, "Move right");
    click(&mut window, "Move right");

    assert_eq!(order(&window, "classic"), ["ridge", "peak", "lake"]);
    assert_eq!(order(&window, "short"), ["lake", "ridge", "peak"]);
}

#[test]
fn a_clip_can_be_removed_from_the_shown_timeline() {
    let (mut window, _) = window();
    click(&mut window, "short");
    click(&mut window, "peak");

    click(&mut window, "Remove clip");

    assert_eq!(order(&window, "classic"), ["lake", "ridge", "peak"]);
    assert_eq!(order(&window, "short"), ["lake", "ridge"]);
    assert!(window.query_by_label("Remove clip").is_none());
}

#[test]
fn saving_stores_the_project_and_a_failure_is_shown() {
    let (mut window, saved) = window();
    click(&mut window, "lake");
    for _ in 0..2 {
        click(&mut window, "+1 s");
        assert!(window.query_by_label("Not saved").is_some());
        click(&mut window, "Save");
        assert!(window.query_by_label("Not saved").is_none());
    }
    assert_eq!(saved.lock().unwrap()[1].data(), data(&window));

    click(&mut window, "+1 s");
    click(&mut window, "Save");

    assert!(window.query_by_label("the disk is full").is_some());
    assert!(window.query_by_label("Not saved").is_some());
}

#[test]
fn playback_goes_on_through_interruptions_and_stops_at_the_end() {
    let (mut window, _) = window();
    let playhead =
        |window: &Harness<'_, Option<EditorView>>| window.state().as_ref().unwrap().playhead();
    click(&mut window, "peak");
    assert_eq!(playhead(&window), 200);

    click(&mut window, "Play");
    window.run_steps(30);
    assert!(playhead(&window) > 215, "{}", playhead(&window));
    assert!(window.query_by_label("Pause").is_some());

    window.run_steps(150);
    assert_eq!(playhead(&window), 299);
    assert!(window.query_by_label("Play").is_some());
}

#[test]
fn pause_and_edits_stop_playback() {
    for label in ["Pause", "+1 s"] {
        let (mut window, _) = window();
        click(&mut window, "ridge");
        click(&mut window, "Play");

        click(&mut window, label);
        let stopped = window.state().as_ref().unwrap().playhead();
        window.run_steps(5);

        assert_eq!(window.state().as_ref().unwrap().playhead(), stopped);
        assert!(window.query_by_label("Play").is_some());
    }
}

fn ask(
    window: &mut Harness<'_, Option<EditorView>>,
    requests: &Sender<Incoming>,
    request: Request,
) -> Reply {
    let (reply, answer) = channel();
    requests.send(Incoming { request, reply }).unwrap();
    window.run_steps(3);
    answer.try_recv().unwrap()
}

fn shift_peak(revision: u64) -> Request {
    Request::Edit {
        revision,
        edits: vec![Edit::ShiftShot {
            id: ShotId("peak".into()),
            nanos: 1_000_000_000,
        }],
        note: "Peak starts 1 s later".to_owned(),
    }
}

#[test]
fn an_edit_from_another_program_is_shown_and_the_user_can_undo_it() {
    let (mut window, _, requests) = connected_window();
    let before = ask(&mut window, &requests, Request::Read).unwrap();

    let after = ask(&mut window, &requests, shift_peak(before.revision)).unwrap();

    assert_eq!(
        after.project.data().shots[&ShotId("peak".into())].start,
        150
    );
    assert!(before.is_saved && !after.is_saved);
    assert_eq!((after.playhead, after.selected), (200, Some(2)));
    assert!(window.query_by_label("Peak starts 1 s later").is_some());

    click(&mut window, "Undo");
    assert_eq!(data(&window), before.project.data());
}

#[test]
fn an_edit_based_on_an_old_state_is_refused() {
    let (mut window, _, requests) = connected_window();
    let read = ask(&mut window, &requests, Request::Read).unwrap();
    click(&mut window, "ridge");
    click(&mut window, "Remove clip");

    for request in [
        shift_peak(read.revision),
        Request::Undo {
            revision: read.revision,
        },
    ] {
        let error = ask(&mut window, &requests, request).unwrap_err();
        assert!(error.contains("read it again"), "{error}");
    }

    assert_eq!(order(&window, "classic"), ["lake", "peak"]);
}

#[test]
fn a_refused_request_is_explained_to_the_other_program_only() {
    let (mut window, _, requests) = connected_window();
    let read = ask(&mut window, &requests, Request::Read).unwrap();
    let edit = Request::Edit {
        revision: read.revision,
        edits: vec![Edit::RemoveClip {
            timeline: TimelineId("classic".into()),
            at: 9,
        }],
        note: "Shorter".to_owned(),
    };
    let show = Request::Show {
        timeline: TimelineId("nope".into()),
        frame: 0,
        play: false,
    };

    assert!(ask(&mut window, &requests, edit).unwrap_err().contains('9'));
    assert!(
        ask(&mut window, &requests, show)
            .unwrap_err()
            .contains("nope")
    );

    assert_eq!(data(&window), read.project.data());
    assert!(window.query_by_label("Shorter").is_none());
}

#[test]
fn another_program_can_show_and_play_a_passage() {
    let (mut window, _, requests) = connected_window();
    let show = |frame, play| Request::Show {
        timeline: TimelineId("short".into()),
        frame,
        play,
    };

    let shown = ask(&mut window, &requests, show(120, false)).unwrap();
    assert_eq!((shown.timeline.0.as_str(), shown.playhead), ("short", 120));

    ask(&mut window, &requests, show(50, true)).unwrap();
    assert!(window.query_by_label("Pause").is_some());
}

fn look(harness: &Window, shot: &str) -> Look {
    data(harness).shots[&ShotId(shot.into())].look.clone()
}

fn open_lut_menu(window: &mut Window) {
    open_menu(window, 1);
}

/// Opens the menu of the camera's table (0) or of the style (1).
fn open_menu(window: &mut Window, index: usize) {
    window
        .get_all_by_role(Role::ComboBox)
        .nth(index)
        .unwrap()
        .click();
    window.run_steps(3);
}

#[test]
fn choosing_a_lut_adds_it_to_the_project_and_is_undone_at_once() {
    let (mut window, _) = window();
    click(&mut window, "ridge");
    click(&mut window, "Look");

    open_lut_menu(&mut window);
    click(&mut window, "teal");

    let teal = LutId("teal".into());
    assert_eq!(look(&window, "ridge").lut, Some(teal.clone()));
    assert_eq!(data(&window).luts[&teal], Path::new("luts/teal.cube"));

    click(&mut window, "Undo");
    assert!(data(&window).luts.is_empty() && look(&window, "ridge").is_neutral());
}

#[test]
fn installing_a_lut_from_the_menu_uses_it_at_once() {
    let (mut window, _) = window();
    click(&mut window, "ridge");
    click(&mut window, "Look");

    open_lut_menu(&mut window);
    click(&mut window, "Install a LUT...");

    assert_eq!(look(&window, "ridge").lut, Some(LutId("sunset".into())));
}

#[test]
fn a_bad_file_dropped_on_the_window_is_refused_and_explained() {
    let (mut window, _) = window();
    window.input_mut().dropped_files.push(Arc::new(BadLut));
    window.run_steps(3);

    assert!(window.query_by_label("not a LUT").is_some());
}

#[test]
fn dragging_a_slider_is_one_edit_and_the_look_can_be_copied_and_reset() {
    let (mut window, _) = window();
    click(&mut window, "ridge");
    click(&mut window, "Look");
    let slider = window.get_by_role_and_label(Role::Slider, "Glow").rect();
    let (from, to) = (slider.left_center() + vec2(8.0, 0.0), slider.center());

    window.drag_at(from);
    window.run_steps(2);
    for share in [0.3, 0.6, 1.0] {
        window.hover_at(from.lerp(to, share));
        window.run_steps(1);
    }
    assert_eq!(look(&window, "ridge").glow, 0, "not yet released");
    window.drop_at(to);
    window.run_steps(3);
    assert!(look(&window, "ridge").glow > 20);

    click(&mut window, "Copy to all clips");
    assert_eq!(look(&window, "peak"), look(&window, "ridge"));
    click(&mut window, "Undo");
    click(&mut window, "Reset");
    assert!(look(&window, "peak").is_neutral() && look(&window, "ridge").is_neutral());
}

#[test]
fn a_preset_loads_settings_that_can_then_be_adjusted() {
    let (mut window, _) = window();
    click(&mut window, "ridge");
    click(&mut window, "Look");
    click(&mut window, "Fantasy");

    let loaded = look(&window, "ridge");
    assert_eq!(loaded.preset().unwrap().name, "Fantasy");
    assert!(loaded.glow > 0 && loaded.contrast > 0 && loaded.split_tone > 0);
    assert!(window.query_by_label("Adjusted").is_none());

    let slider = window.get_by_role_and_label(Role::Slider, "Glow").rect();
    window.drag_at(slider.center());
    window.run_steps(2);
    window.hover_at(slider.left_center());
    window.run_steps(1);
    window.drop_at(slider.left_center());
    window.run_steps(3);
    assert!(look(&window, "ridge").glow < loaded.glow);
    assert!(window.query_by_label("Adjusted").is_some());

    click(&mut window, "Natural");
    assert!(look(&window, "ridge").is_neutral());
}

#[test]
fn choosing_the_lut_of_the_camera_as_a_style_is_explained() {
    let (mut window, _) = window();
    click(&mut window, "ridge");
    click(&mut window, "Look");
    open_lut_menu(&mut window);
    click(&mut window, "Camera D-Log");
    assert!(look(&window, "ridge").lut_on_log, "not converted twice");
    assert!(window.query_by_label_contains("already applied").is_some());

    open_lut_menu(&mut window);
    click(&mut window, "teal");
    assert!(!look(&window, "ridge").lut_on_log);
    assert!(window.query_by_label_contains("already applied").is_none());
}

#[test]
fn the_lut_of_the_camera_can_be_changed_removed_and_used_for_all_videos() {
    let (mut window, _) = window();
    let camera =
        |window: &Window, media: &str| data(window).media[&MediaId(media.into())].lut.clone();
    let everywhere = "Use for all videos";
    click(&mut window, "ridge");
    click(&mut window, "Look");
    assert!(window.query_by_label(everywhere).is_none(), "all the same");

    open_menu(&mut window, 0);
    click(&mut window, "teal");
    assert_eq!(camera(&window, "a"), Some("luts/teal.cube".into()));
    assert_eq!(
        camera(&window, "b"),
        Some("../LUT/Camera D-Log.cube".into())
    );
    assert!(look(&window, "ridge").is_neutral(), "not a style");

    open_menu(&mut window, 0);
    click(&mut window, "None");
    assert_eq!(camera(&window, "a"), None);

    click(&mut window, everywhere);
    assert_eq!(camera(&window, "b"), None);
    click(&mut window, "Undo");
    assert!(camera(&window, "b").is_some());

    open_menu(&mut window, 0);
    click(&mut window, "Install a LUT...");
    assert_eq!(camera(&window, "a"), Some("luts/sunset.cube".into()));
}
