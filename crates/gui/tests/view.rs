//! Drives the real window content without a screen: finds buttons by their label and clicks them.
#![allow(
    clippy::indexing_slicing,
    clippy::unwrap_used,
    reason = "test helpers: clippy only exempts #[test] functions by itself"
)]

use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
};

use egui_kittest::{Harness, kittest::Queryable};
use rushes_domain::{
    Clip, FORMAT, FrameRate, Media, MediaId, Project, ProjectData, Shot, ShotId, Timeline,
    TimelineId,
};
use rushes_gui::EditorView;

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
        media: BTreeMap::from([(
            MediaId("a".into()),
            Media {
                path: "a.mp4".into(),
                rate,
                frames: 1000,
                lut: None,
            },
        )]),
        music: None,
        shots: names
            .iter()
            .map(|name| {
                let shot = Shot {
                    media: MediaId("a".into()),
                    start: 90,
                    end: 190,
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

/// The window, and the projects it has saved. Saving fails once `saved` holds two projects.
fn window() -> (
    Harness<'static, Option<EditorView>>,
    Arc<Mutex<Vec<Project>>>,
) {
    let saved = Arc::new(Mutex::new(Vec::new()));
    let log = Arc::clone(&saved);
    let mut harness = Harness::builder()
        .with_size([1200.0, 800.0])
        .build_ui_state(
            move |ui, view: &mut Option<EditorView>| {
                let log = Arc::clone(&log);
                view.get_or_insert_with(|| {
                    EditorView::new(
                        ui.ctx(),
                        project(),
                        Box::new(|_| Err("no pictures in tests".to_owned())),
                        Box::new(move |project| {
                            let mut log = log.lock().unwrap();
                            if log.len() == 2 {
                                return Err("the disk is full".to_owned());
                            }
                            log.push(project.clone());
                            Ok(())
                        }),
                    )
                })
                .show(ui);
            },
            None,
        );
    harness.run_steps(3);
    (harness, saved)
}

fn click(harness: &mut Harness<'_, Option<EditorView>>, label: &str) {
    harness.get_by_label(label).click();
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
