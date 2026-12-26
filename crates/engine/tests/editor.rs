//! Edits and undo, through the public interface only.
#![allow(
    clippy::indexing_slicing,
    clippy::unwrap_used,
    reason = "test helpers: clippy only exempts #[test] functions by itself"
)]

use std::collections::BTreeMap;

use proptest::prelude::*;
use rushes_domain::{
    Clip, FORMAT, FrameRate, Media, MediaId, Project, ProjectData, ProjectError, Shot, ShotId,
    Timeline, TimelineId,
};
use rushes_engine::{Edit, EditError, Editor};

fn classic() -> TimelineId {
    TimelineId("classic".into())
}

fn shot(start: u64, end: u64) -> Shot {
    Shot {
        media: MediaId("a".into()),
        start,
        end,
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
