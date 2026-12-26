//! Prepares and plays a tiny generated video. Works with or without speakers.
#![allow(
    clippy::unwrap_used,
    reason = "test helpers: clippy only exempts #[test] functions by itself"
)]

use std::{
    collections::BTreeMap,
    path::Path,
    process::Command,
    thread::sleep,
    time::{Duration, Instant},
};

use rushes_domain::{
    Clip, FORMAT, FrameRate, Look, Media, MediaId, Project, ProjectData, Shot, ShotId, Timeline,
    TimelineId,
};
use rushes_playback::{Player, Status};

fn project(folder: &Path) -> Project {
    let made = Command::new("ffmpeg")
        .current_dir(folder)
        .args(["-v", "error", "-f", "lavfi", "-i", "testsrc=s=64x36:r=30"])
        .args(["-frames:v", "30", "source.mp4"])
        .status()
        .unwrap();
    assert!(made.success());
    let rate = FrameRate::new(30, 1).unwrap();
    Project::try_from(ProjectData {
        format: FORMAT,
        media: BTreeMap::from([(
            MediaId("a".into()),
            Media {
                path: "source.mp4".into(),
                rate,
                frames: 30,
                lut: None,
            },
        )]),
        luts: BTreeMap::new(),
        music: None,
        shots: BTreeMap::from([(
            ShotId("s".into()),
            Shot {
                media: MediaId("a".into()),
                start: 0,
                end: 30,
                look: Look::default(),
            },
        )]),
        timelines: BTreeMap::from([(
            TimelineId("main".into()),
            Timeline {
                width: 64,
                height: 36,
                rate,
                clips: vec![Clip {
                    shot: ShotId("s".into()),
                    frames: 30,
                    dissolve: 0,
                }],
            },
        )]),
    })
    .unwrap()
}

fn wait_for_status(player: &mut Player) -> Status {
    let started = Instant::now();
    loop {
        match player.status() {
            Status::Preparing { .. } => {
                assert!(started.elapsed() < Duration::from_secs(60), "too slow");
                sleep(Duration::from_millis(10));
            }
            settled => return settled,
        }
    }
}

#[test]
fn a_timeline_plays_in_real_time_from_the_requested_frame() {
    let folder = tempfile::tempdir().unwrap();
    let project = project(folder.path());
    let mut player = Player::new(folder.path().to_owned(), folder.path().join("cache"));
    player.prepare(&project, &TimelineId("main".into()));
    assert!(matches!(wait_for_status(&mut player), Status::Ready));

    player.play(15).unwrap();
    let started = Instant::now();
    let mut frames = Vec::new();
    while player.is_playing() && started.elapsed() < Duration::from_secs(30) {
        frames.extend(player.next_picture().map(|picture| picture.frame));
        sleep(Duration::from_millis(2));
    }

    assert_eq!((frames.first(), frames.last()), (Some(&15), Some(&29)));
    assert!(frames.is_sorted());
    // Fifteen frames at 30 fps last half a second; the last one starts a little earlier.
    assert!(started.elapsed() >= Duration::from_millis(450));
}

#[test]
fn a_missing_source_is_explained_and_does_not_play() {
    let folder = tempfile::tempdir().unwrap();
    let project = project(folder.path());
    std::fs::remove_file(folder.path().join("source.mp4")).unwrap();
    let mut player = Player::new(folder.path().to_owned(), folder.path().join("cache"));
    player.prepare(&project, &TimelineId("main".into()));

    assert!(matches!(wait_for_status(&mut player), Status::Failed(_)));
    assert!(!player.can_play(0));
    assert!(player.play(0).is_err());
    assert!(!player.is_playing());
}
