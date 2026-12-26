//! Runs the real FFmpeg on tiny generated clips whose brightness tells which frame is shown.
#![allow(
    clippy::indexing_slicing,
    clippy::unwrap_used,
    reason = "test helpers: clippy only exempts #[test] functions by itself"
)]

use std::{collections::BTreeMap, fs, path::Path, process::Command};

use rushes_domain::{
    Clip, FORMAT, FrameRate, Media, MediaId, Music, Project, ProjectData, Shot, ShotId, Timeline,
    TimelineId,
};
use rushes_media::{RenderError, RenderRequest, probe, render, still};

const SOURCE_FRAMES: u64 = 50;

fn ffmpeg(folder: &Path, arguments: &[&str]) -> Vec<u8> {
    let output = Command::new("ffmpeg")
        .current_dir(folder)
        .args(["-v", "error", "-nostdin"])
        .args(arguments)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    output.stdout
}

/// Creates `source.mp4`: 50 frames at 59.94 fps, frame `n` having brightness close to `16 + 4n`.
fn create_source(folder: &Path) {
    ffmpeg(
        folder,
        &[
            "-f",
            "lavfi",
            "-i",
            "color=black:s=64x36:r=60000/1001,format=yuv420p,geq=lum=16+4*N:cb=128:cr=128",
            "-frames:v",
            "50",
            "-c:v",
            "libx264",
            "-qp",
            "0",
            "-colorspace",
            "bt709",
            "-color_range",
            "tv",
            "source.mp4",
        ],
    );
}

/// Brightness of each frame of `file`, in source frames: 13.0 looks like source frame 13.
fn brightness(folder: &Path, file: &str) -> Vec<f64> {
    ffmpeg(
        folder,
        &[
            "-i",
            file,
            "-vf",
            "format=gray,crop=2:2",
            "-f",
            "rawvideo",
            "-",
        ],
    )
    .as_chunks::<4>()
    .0
    .iter()
    .map(|pixels| {
        let sum: f64 = pixels.iter().map(|pixel| f64::from(*pixel)).sum();
        // `format=gray` stretches 16..=235 to 0..=255.
        sum / 4.0 * 219.0 / 255.0 / 4.0
    })
    .collect()
}

fn clip(shot: &str, frames: u64, dissolve: u64) -> Clip {
    Clip {
        shot: ShotId(shot.into()),
        frames,
        dissolve,
    }
}

/// Shots `slow` (frames 5 to 15) and `fast` (frames 20 to 45) of the generated source.
fn project(clips: Vec<Clip>) -> ProjectData {
    let shot = |start, end| Shot {
        media: MediaId("source".into()),
        start,
        end,
    };
    ProjectData {
        format: FORMAT,
        media: BTreeMap::from([(
            MediaId("source".into()),
            Media {
                path: "source.mp4".into(),
                rate: FrameRate::new(60_000, 1001).unwrap(),
                frames: SOURCE_FRAMES,
                lut: None,
            },
        )]),
        music: None,
        shots: BTreeMap::from([
            (ShotId("slow".into()), shot(5, 15)),
            (ShotId("fast".into()), shot(20, 45)),
        ]),
        timelines: BTreeMap::from([(
            TimelineId("main".into()),
            Timeline {
                width: 64,
                height: 36,
                rate: FrameRate::new(60, 1).unwrap(),
                clips,
            },
        )]),
    }
}

fn render_to(folder: &Path, data: ProjectData, output: &str) -> Result<(), RenderError> {
    render(
        &RenderRequest {
            project: &Project::try_from(data).unwrap(),
            base: folder,
            timeline: &TimelineId("main".into()),
            output: &folder.join(output),
            max_side: None,
        },
        |_, _| {},
    )
}

fn names(folder: &Path) -> Vec<String> {
    let mut names: Vec<_> = fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

#[test]
fn every_output_frame_shows_the_expected_source_frame() {
    let folder = tempfile::tempdir().unwrap();
    create_source(folder.path());

    // Same speed, slowed down twice, sped up 2.5 times.
    let clips = vec![
        clip("slow", 10, 0),
        clip("slow", 20, 0),
        clip("fast", 10, 0),
    ];
    render_to(folder.path(), project(clips), "out.mp4").unwrap();

    let source = brightness(folder.path(), "source.mp4");
    let expected: Vec<f64> = (0..10)
        .map(|k| 5 + k)
        .chain((0..20).map(|k| 5 + k / 2))
        .chain((0..10).map(|k| 20 + k * 5 / 2))
        .map(|frame: usize| source[frame])
        .collect();
    let shown = brightness(folder.path(), "out.mp4");
    assert_eq!(shown.len(), expected.len());
    for (index, (shown, expected)) in shown.iter().zip(&expected).enumerate() {
        assert!(
            (shown - expected).abs() < 0.45,
            "output frame {index} looks like {shown}, expected {expected}"
        );
    }
    assert_eq!(names(folder.path()), ["out.mp4", "source.mp4"]);
}

#[test]
fn a_dissolve_overlaps_clips_and_music_covers_the_video() {
    let folder = tempfile::tempdir().unwrap();
    create_source(folder.path());
    ffmpeg(
        folder.path(),
        &["-f", "lavfi", "-i", "sine=duration=0.5", "music.wav"],
    );
    let mut data = project(vec![clip("slow", 30, 0), clip("fast", 40, 10)]);
    data.music = Some(Music {
        path: "music.wav".into(),
        start_nanos: 100_000_000,
    });

    render_to(folder.path(), data, "out.mp4").unwrap();

    let info = probe(&folder.path().join("out.mp4")).unwrap();
    assert_eq!(
        (info.frames, info.rate),
        (60, FrameRate::new(60, 1).unwrap())
    );
    let shown = brightness(folder.path(), "out.mp4");
    // Halfway through the dissolve, between source frames 13 and 23.
    assert!((15.0..21.0).contains(&shown[25]), "{}", shown[25]);
    let audio = ffmpeg(
        folder.path(),
        &["-i", "out.mp4", "-vn", "-ac", "1", "-f", "s16le", "-"],
    );
    assert!(audio.len() >= 48_000 * 2 * 99 / 100, "{}", audio.len());
}

#[test]
fn a_lut_changes_the_colours() {
    let folder = tempfile::tempdir().unwrap();
    create_source(folder.path());
    // A table that turns every colour white.
    fs::write(
        folder.path().join("it's white.cube"),
        format!("LUT_3D_SIZE 2\n{}", "1 1 1\n".repeat(8)),
    )
    .unwrap();
    let mut data = project(vec![clip("slow", 5, 0)]);
    data.media.get_mut(&MediaId("source".into())).unwrap().lut = Some("it's white.cube".into());

    render_to(folder.path(), data, "out.mp4").unwrap();

    assert!(
        brightness(folder.path(), "out.mp4")
            .iter()
            .all(|shown| *shown > 53.0)
    );
}

#[test]
fn an_existing_file_is_never_overwritten() {
    let folder = tempfile::tempdir().unwrap();
    create_source(folder.path());
    let before = fs::read(folder.path().join("source.mp4")).unwrap();

    let error = render_to(
        folder.path(),
        project(vec![clip("slow", 5, 0)]),
        "source.mp4",
    )
    .unwrap_err();

    assert!(matches!(error, RenderError::OutputExists(_)));
    assert_eq!(fs::read(folder.path().join("source.mp4")).unwrap(), before);
}

#[test]
fn a_source_that_changed_is_refused_and_leaves_nothing_behind() {
    let folder = tempfile::tempdir().unwrap();
    create_source(folder.path());
    let mut data = project(vec![clip("slow", 5, 0)]);
    data.media
        .get_mut(&MediaId("source".into()))
        .unwrap()
        .frames = 49;

    let error = render_to(folder.path(), data, "out.mp4").unwrap_err();

    assert!(matches!(error, RenderError::MediaChanged(_)));
    assert_eq!(names(folder.path()), ["source.mp4"]);
}

#[test]
fn a_missing_timeline_or_clip_is_explained() {
    let folder = tempfile::tempdir().unwrap();
    let empty = render_to(folder.path(), project(vec![]), "out.mp4").unwrap_err();
    assert!(matches!(empty, RenderError::EmptyTimeline(_)));

    let mut data = project(vec![]);
    data.timelines.clear();
    let unknown = render_to(folder.path(), data, "out.mp4").unwrap_err();
    assert!(matches!(unknown, RenderError::UnknownTimeline(_)));
}

#[test]
fn a_file_that_is_not_a_video_is_refused() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("notes.txt");
    fs::write(&path, "hello").unwrap();

    assert!(probe(&path).is_err());
}

#[test]
fn a_still_shows_the_requested_frame() {
    let folder = tempfile::tempdir().unwrap();
    create_source(folder.path());
    let data = project(vec![]);
    let media = &data.media[&MediaId("source".into())];

    let picture = |frame| still(folder.path(), media, frame, (32, 18));

    let source = brightness(folder.path(), "source.mp4");
    for frame in [0_u32, 7, 30, 49] {
        let pixels = picture(u64::from(frame)).unwrap();
        assert_eq!(pixels.len(), 32 * 18 * 3);
        // Green carries most of the brightness.
        let shown = f64::from(pixels[1]) * 219.0 / 255.0 / 4.0;
        let expected = source[usize::try_from(frame).unwrap()];
        assert!(
            (shown - expected).abs() < 0.45,
            "{frame}: {shown} {expected}"
        );
    }
    assert!(picture(500).is_err());
}
