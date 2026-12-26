//! Edits and undo, through the public interface only.
#![allow(
    clippy::indexing_slicing,
    clippy::unwrap_used,
    reason = "test helpers: clippy only exempts #[test] functions by itself"
)]

use std::collections::BTreeMap;

use proptest::prelude::*;
use rushes_domain::{
    Clip, FORMAT, FrameRate, Look, LutId, Media, MediaId, Project, ProjectData, ProjectError, Shot,
    ShotId, Timeline, TimelineId,
};
use rushes_engine::{Edit, EditError, Editor, LookChange, LutChoice};

fn classic() -> TimelineId {
    TimelineId("classic".into())
}

fn shot(start: u64, end: u64) -> Shot {
    Shot {
        media: MediaId("a".into()),
        start,
        end,
        look: Look::default(),
    }
}

fn clip(name: &str, frames: u64) -> Clip {
    Clip {
        shot: ShotId(name.into()),
        frames,
        dissolve: 0,
    }
}

/// Shots `a`, `b` and `c`, placed in that order on the `classic` timeline.
fn project() -> Project {
    let rate = FrameRate::new(60, 1).unwrap();
    let names = ["a", "b", "c"];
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
        luts: BTreeMap::new(),
        music: None,
        shots: names
            .iter()
            .map(|name| (ShotId((*name).into()), shot(0, 100)))
            .collect(),
        timelines: BTreeMap::from([(
            classic(),
            Timeline {
                width: 1920,
                height: 1080,
                rate,
                clips: names.iter().map(|name| clip(name, 100)).collect(),
            },
        )]),
    })
    .unwrap()
}

fn order(editor: &Editor) -> String {
    editor.project().data().timelines[&classic()]
        .clips
        .iter()
        .map(|clip| clip.shot.0.as_str())
        .collect()
}

#[test]
fn clips_can_be_inserted_replaced_moved_and_removed() {
    let timeline = classic();
    let cases = [
        (
            Edit::InsertClip {
                timeline: timeline.clone(),
                at: 3,
                clip: clip("a", 10),
            },
            "abca",
        ),
        (
            Edit::SetClip {
                timeline: timeline.clone(),
                at: 0,
                clip: clip("c", 10),
            },
            "cbc",
        ),
        (
            Edit::MoveClip {
                timeline: timeline.clone(),
                from: 0,
                to: 2,
            },
            "bca",
        ),
        (
            Edit::MoveClip {
                timeline: timeline.clone(),
                from: 2,
                to: 0,
            },
            "cab",
        ),
        (Edit::RemoveClip { timeline, at: 1 }, "ac"),
    ];
    for (edit, expected) in cases {
        let mut editor = Editor::new(project());

        editor.apply(edit).unwrap();

        assert_eq!(order(&editor), expected);
    }
}

#[test]
fn positions_outside_the_timeline_are_refused() {
    let timeline = classic();
    let cases = [
        (
            Edit::InsertClip {
                timeline: timeline.clone(),
                at: 4,
                clip: clip("a", 10),
            },
            4,
        ),
        (
            Edit::SetClip {
                timeline: timeline.clone(),
                at: 3,
                clip: clip("a", 10),
            },
            3,
        ),
        (
            Edit::RemoveClip {
                timeline: timeline.clone(),
                at: 3,
            },
            3,
        ),
        (
            Edit::MoveClip {
                timeline: timeline.clone(),
                from: 0,
                to: 3,
            },
            3,
        ),
        (
            Edit::MoveClip {
                timeline: timeline.clone(),
                from: 9,
                to: 0,
            },
            9,
        ),
    ];
    for (edit, at) in cases {
        let error = Editor::new(project()).apply(edit).unwrap_err();

        assert_eq!(
            error,
            EditError::UnknownPosition {
                timeline: timeline.clone(),
                at
            }
        );
    }
}

#[test]
fn an_unknown_timeline_is_refused() {
    let timeline = TimelineId("nope".into());

    let error = Editor::new(project())
        .apply(Edit::RemoveClip {
            timeline: timeline.clone(),
            at: 0,
        })
        .unwrap_err();

    assert_eq!(error, EditError::UnknownTimeline(timeline));
}

#[test]
fn a_refused_edit_changes_nothing_and_keeps_redo() {
    let mut editor = Editor::new(project());
    editor
        .apply(Edit::RemoveClip {
            timeline: classic(),
            at: 0,
        })
        .unwrap();
    assert!(editor.undo());

    let error = editor
        .apply(Edit::SetShot {
            id: ShotId("a".into()),
            shot: shot(900, 1001),
        })
        .unwrap_err();

    assert!(matches!(
        error,
        EditError::InvalidProject(ProjectError::InvalidRange { .. })
    ));
    assert_eq!(editor.project(), &project());
    assert!(editor.redo());
}

#[test]
fn a_new_edit_forgets_what_could_be_redone() {
    let mut editor = Editor::new(project());
    editor
        .apply(Edit::RemoveClip {
            timeline: classic(),
            at: 0,
        })
        .unwrap();
    assert!(editor.undo());

    editor
        .apply(Edit::RemoveClip {
            timeline: classic(),
            at: 1,
        })
        .unwrap();

    assert!(!editor.redo());
    assert_eq!(order(&editor), "ac");
}

fn start_and_end(editor: &Editor) -> (u64, u64) {
    let shot = &editor.project().data().shots[&ShotId("a".into())];
    (shot.start, shot.end)
}

fn shift(nanos: i64) -> Edit {
    Edit::ShiftShot {
        id: ShotId("a".into()),
        nanos,
    }
}

#[test]
fn a_shifted_shot_keeps_its_length_and_stays_inside_its_source() {
    let mut editor = Editor::new(project());

    editor.apply(shift(2_000_000_000)).unwrap();
    assert_eq!(start_and_end(&editor), (120, 220));
    editor.apply(shift(-1_000_000_000)).unwrap();
    assert_eq!(start_and_end(&editor), (60, 160));
    editor.apply(shift(-5_000_000_000)).unwrap();
    assert_eq!(start_and_end(&editor), (0, 100));

    assert!(editor.apply(shift(60_000_000_000)).is_err());
    assert_eq!(start_and_end(&editor), (0, 100));
}

#[test]
fn edits_made_together_are_undone_together() {
    let mut editor = Editor::new(project());

    editor
        .apply_all(vec![shift(1_000_000_000), shift(1_000_000_000)])
        .unwrap();
    assert_eq!(start_and_end(&editor), (120, 220));

    assert!(editor.undo());
    assert_eq!(start_and_end(&editor), (0, 100));
}

#[test]
fn one_refused_edit_refuses_them_all() {
    let mut editor = Editor::new(project());
    let bad = Edit::RemoveClip {
        timeline: classic(),
        at: 9,
    };

    assert!(editor.apply_all(vec![shift(1_000_000_000), bad]).is_err());

    assert_eq!(editor.project(), &project());
    assert!(!editor.can_undo());
}

#[test]
fn the_revision_only_changes_with_the_project() {
    let mut editor = Editor::new(project());
    let mut last = editor.revision();
    let mut has_changed = |editor: &Editor| {
        let changed = editor.revision() != last;
        last = editor.revision();
        changed
    };

    assert!(!editor.undo() && editor.apply(shift(i64::MAX)).is_err());
    assert!(!has_changed(&editor));
    editor.apply(shift(1_000_000_000)).unwrap();
    assert!(has_changed(&editor));
    editor.undo();
    assert!(has_changed(&editor));
    editor.redo();
    assert!(has_changed(&editor));
}

#[test]
fn changing_one_colour_setting_keeps_the_others() {
    let change = |change| Edit::ChangeLook {
        id: ShotId("a".into()),
        change,
    };
    let look = |editor: &Editor| {
        editor.project().data().shots[&ShotId("a".into())]
            .look
            .clone()
    };
    let mut editor = Editor::new(project());
    let teal = LutId("teal".into());

    let use_teal = change(LookChange {
        lut: Some(LutChoice::Use(teal.clone())),
        ..LookChange::default()
    });
    assert!(
        editor.apply(use_teal.clone()).is_err(),
        "not in the project"
    );
    let add = Edit::AddLut {
        id: teal.clone(),
        path: "luts/teal.cube".into(),
    };
    editor.apply_all(vec![add, use_teal]).unwrap();
    editor
        .apply(change(LookChange {
            fantasy: Some(80),
            ..LookChange::default()
        }))
        .unwrap();
    assert_eq!((look(&editor).lut, look(&editor).fantasy), (Some(teal), 80));

    let reset = LookChange::from(&Look::default());
    editor.apply(change(reset)).unwrap();
    assert!(look(&editor).is_neutral());
}

fn any_clip() -> impl Strategy<Value = Clip> {
    ("[a-d]", 0_u64..200, 0_u64..60).prop_map(|(name, frames, dissolve)| Clip {
        shot: ShotId(name),
        frames,
        dissolve,
    })
}

/// Sensible and senseless edits alike: unknown shot `d`, bad positions, empty clips, bad ranges.
fn any_edit() -> impl Strategy<Value = Edit> {
    let at = 0_usize..6;
    prop_oneof![
        ("[a-d]", 0_u64..1100, 0_u64..1100).prop_map(|(name, start, end)| Edit::SetShot {
            id: ShotId(name),
            shot: shot(start, end),
        }),
        ("[a-d]", any::<i64>()).prop_map(|(name, nanos)| Edit::ShiftShot {
            id: ShotId(name),
            nanos,
        }),
        ("[a-d]", -2_000_000_000_i64..2_000_000_000).prop_map(|(name, nanos)| Edit::ShiftShot {
            id: ShotId(name),
            nanos,
        }),
        ("[a-d]", any::<i16>(), 0_u8..120).prop_map(|(name, exposure, fantasy)| {
            Edit::ChangeLook {
                id: ShotId(name),
                change: LookChange {
                    exposure: Some(exposure % 400),
                    fantasy: Some(fantasy),
                    ..LookChange::default()
                },
            }
        }),
        (at.clone(), any_clip()).prop_map(|(at, clip)| Edit::InsertClip {
            timeline: classic(),
            at,
            clip,
        }),
        (at.clone(), any_clip()).prop_map(|(at, clip)| Edit::SetClip {
            timeline: classic(),
            at,
            clip,
        }),
        at.clone().prop_map(|at| Edit::RemoveClip {
            timeline: classic(),
            at
        }),
        (at.clone(), at).prop_map(|(from, to)| Edit::MoveClip {
            timeline: classic(),
            from,
            to
        }),
    ]
}

proptest! {
    #[test]
    fn undo_and_redo_restore_every_state(edits in prop::collection::vec(any_edit(), 0..40)) {
        let mut editor = Editor::new(project());
        let mut states = vec![project()];
        for edit in edits {
            let before = editor.project().clone();
            if editor.apply(edit).is_ok() {
                states.push(editor.project().clone());
            } else {
                prop_assert_eq!(editor.project(), &before);
            }
        }

        for state in states.iter().rev().skip(1) {
            prop_assert!(editor.undo());
            prop_assert_eq!(editor.project(), state);
        }
        prop_assert!(!editor.undo());
        for state in states.iter().skip(1) {
            prop_assert!(editor.redo());
            prop_assert_eq!(editor.project(), state);
        }
        prop_assert!(!editor.redo());
    }
}
