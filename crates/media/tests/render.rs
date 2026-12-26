//! Runs the real FFmpeg on tiny generated clips whose brightness tells which frame is shown.
#![allow(
    clippy::indexing_slicing,
    clippy::unwrap_used,
    reason = "test helpers: clippy only exempts #[test] functions by itself"
)]

use std::{collections::BTreeMap, fs, path::Path, process::Command};

use rushes_domain::{
    Clip, FORMAT, FrameRate, Grade, Look, LutId, Media, MediaId, Music, Project, ProjectData, Shot,
    ShotId, Timeline, TimelineId,
};
use rushes_media::{
    PictureReader, Preview, PreviewRequest, RenderError, RenderRequest, SoundReader, delete_unused,
    prepare_clip, probe, render, still, still_jpeg,
};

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
        look: Look::default(),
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
        luts: BTreeMap::new(),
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

    let picture = |frame| still(folder.path(), media, &Grade::default(), frame, (32, 18));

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

/// Describes the preview of a project and makes the clips in `ready`.
fn preview_of(folder: &Path, data: &ProjectData, ready: &[usize]) -> Preview {
    let project = Project::try_from(data.clone()).unwrap();
    let request = PreviewRequest {
        project: &project,
        base: folder,
        timeline: &TimelineId("main".into()),
        cache: &folder.join("cache"),
    };
    let preview = Preview::plan(&request).unwrap();
    for index in ready {
        prepare_clip(&request, &preview, *index, 0).unwrap();
    }
    delete_unused(&request).unwrap();
    preview
}

/// Brightness of the pictures played from frame `from`, in source frames.
fn played(preview: &Preview, from: u64) -> Vec<f64> {
    let mut reader = PictureReader::new(preview, from).unwrap();
    std::iter::from_fn(|| reader.next_picture().unwrap())
        .map(|pixels| f64::from(pixels[1]) * 219.0 / 255.0 / 4.0)
        .collect()
}

#[test]
fn an_edit_only_changes_the_preview_of_its_clip() {
    let folder = tempfile::tempdir().unwrap();
    create_source(folder.path());
    let mut data = project(vec![clip("slow", 10, 0), clip("fast", 20, 0)]);
    let first = preview_of(folder.path(), &data, &[0, 1]);
    fs::write(folder.path().join("cache/mine.mp4"), "not a preview").unwrap();

    data.shots.get_mut(&ShotId("fast".into())).unwrap().start = 21;
    let second = preview_of(folder.path(), &data, &[]);

    assert_eq!(first.clips[0], second.clips[0]);
    assert!(second.clips[0].path.exists());
    assert_ne!(first.clips[1].path, second.clips[1].path);
    assert!(!first.clips[1].path.exists(), "it is not used any more");
    assert!(folder.path().join("cache/mine.mp4").exists());
}

#[test]
fn moving_a_clip_or_changing_a_dissolve_makes_nothing_new() {
    let folder = tempfile::tempdir().unwrap();
    create_source(folder.path());
    let before = project(vec![clip("slow", 10, 0), clip("fast", 20, 0)]);
    let after = project(vec![clip("fast", 20, 0), clip("slow", 10, 5)]);
    preview_of(folder.path(), &before, &[0, 1]);

    let preview = preview_of(folder.path(), &after, &[]);

    assert!(preview.clips.iter().all(|clip| clip.path.exists()));
}

#[test]
fn playback_looks_like_the_final_video() {
    let folder = tempfile::tempdir().unwrap();
    create_source(folder.path());
    let clips = vec![
        clip("slow", 20, 0),
        clip("fast", 25, 10),
        clip("slow", 10, 0),
    ];
    let data = project(clips);
    render_to(folder.path(), data.clone(), "out.mp4").unwrap();
    let expected = brightness(folder.path(), "out.mp4");

    let preview = preview_of(folder.path(), &data, &[0, 1, 2]);

    // From the start, in the middle of the dissolve, and after a cut.
    for from in [0_usize, 14, 37] {
        let shown = played(&preview, u64::try_from(from).unwrap());
        assert_eq!(shown.len(), 45 - from);
        for (offset, (shown, expected)) in shown.iter().zip(&expected[from..]).enumerate() {
            assert!(
                (shown - expected).abs() < 0.7,
                "from {from}, picture {offset}: {shown}, expected {expected}"
            );
        }
    }
}

#[test]
fn playback_stops_at_a_clip_that_is_not_ready() {
    let folder = tempfile::tempdir().unwrap();
    create_source(folder.path());
    let data = project(vec![clip("slow", 10, 0), clip("fast", 20, 0)]);

    let preview = preview_of(folder.path(), &data, &[0]);

    assert_eq!(played(&preview, 4).len(), 6);
    assert_eq!(played(&preview, 12).len(), 0);
}

#[test]
fn sound_follows_the_music_and_lasts_as_long_as_the_video() {
    let folder = tempfile::tempdir().unwrap();
    create_source(folder.path());
    // Half a second of silence, then a tone until the end of the first second.
    ffmpeg(
        folder.path(),
        &[
            "-f",
            "lavfi",
            "-i",
            "sine=duration=1,volume=0:enable='lt(t,0.5)'",
            "music.wav",
        ],
    );
    let mut data = project(vec![clip("slow", 90, 0)]);
    data.music = Some(Music {
        path: "music.wav".into(),
        start_nanos: 0,
    });
    let preview = preview_of(folder.path(), &data, &[]);
    let samples = |from| {
        let mut reader = SoundReader::open(&preview, from).unwrap().unwrap();
        std::iter::from_fn(move || reader.next_samples().unwrap())
            .flatten()
            .collect::<Vec<f32>>()
    };
    let is_loud = |samples: &[f32]| samples.iter().any(|sample| sample.abs() > 0.05);

    let (start, tone) = (samples(0), samples(36));

    assert!(!is_loud(&start[..2048]) && is_loud(&tone[..2048]));
    // 1.5 s of two channels, less an incomplete block.
    assert!(
        (144_000 - 2048..=144_000).contains(&start.len()),
        "{}",
        start.len()
    );
}

#[test]
fn a_jpeg_still_shows_the_requested_frame() {
    let folder = tempfile::tempdir().unwrap();
    create_source(folder.path());
    let data = project(vec![]);
    let media = data.media.values().next().unwrap();

    let picture = still_jpeg(folder.path(), media, &Grade::default(), 22, (64, 36)).unwrap();
    fs::write(folder.path().join("still.jpg"), picture).unwrap();

    let shown = brightness(folder.path(), "still.jpg")[0];
    let expected = brightness(folder.path(), "source.mp4")[22];
    assert!((shown - expected).abs() < 1.5, "{shown} {expected}");
    assert!(still_jpeg(folder.path(), media, &Grade::default(), 100_000, (64, 36)).is_err());
}

#[test]
fn only_old_unfinished_previews_are_deleted() {
    let folder = tempfile::tempdir().unwrap();
    create_source(folder.path());
    let data = project(vec![clip("slow", 10, 0)]);
    preview_of(folder.path(), &data, &[0]);
    let cache = folder.path().join("cache");
    let old = fs::File::create(cache.join("part-1-0.mp4")).unwrap();
    old.set_modified(std::time::SystemTime::now() - std::time::Duration::from_hours(48))
        .unwrap();
    fs::write(cache.join("part-2-0.mp4"), "being written").unwrap();

    preview_of(folder.path(), &data, &[]);

    assert!(!cache.join("part-1-0.mp4").exists());
    assert!(cache.join("part-2-0.mp4").exists());
}

/// Writes a colour table that swaps red and blue.
fn create_swap(folder: &Path) {
    let rows = (0..8).map(|corner| {
        let bit = |place: u32| (corner >> place) & 1;
        format!("{} {} {}\n", bit(2), bit(1), bit(0))
    });
    let text = format!("LUT_3D_SIZE 2\n{}", rows.collect::<String>());
    fs::write(folder.join("it's a, swap.cube"), text).unwrap();
}

#[test]
fn stills_playback_and_the_final_video_have_the_same_look() {
    let folder = tempfile::tempdir().unwrap();
    ffmpeg(
        folder.path(),
        &[
            "-f",
            "lavfi",
            "-i",
            "color=0xC08040:s=64x36:r=60000/1001",
            "-vf",
            "scale=out_color_matrix=bt709:out_range=tv,format=yuv420p",
            "-frames:v",
            "50",
            "-colorspace",
            "bt709",
            "-color_range",
            "tv",
            "source.mp4",
        ],
    );
    create_swap(folder.path());
    let mut data = project(vec![clip("slow", 10, 0)]);
    let swap = LutId("swap".into());
    data.luts.insert(swap.clone(), "it's a, swap.cube".into());
    let shot = data.shots.get_mut(&ShotId("slow".into())).unwrap();
    shot.look = Look {
        lut: Some(swap),
        exposure: 30,
        contrast: 40,
        split_tone: 40,
        glow: 40,
        ..Look::default()
    };
    let shot = shot.clone();
    let grade = data.grade(&shot).unwrap();
    let media = &data.media[&shot.media];

    let plain = still(folder.path(), media, &Grade::default(), 7, (64, 36)).unwrap();
    let still = still(folder.path(), media, &grade, 7, (64, 36)).unwrap();
    let preview = preview_of(folder.path(), &data, &[0]);
    let played = PictureReader::new(&preview, 2)
        .unwrap()
        .next_picture()
        .unwrap()
        .unwrap();
    render_to(folder.path(), data.clone(), "out.mp4").unwrap();
    let rendered = ffmpeg(
        folder.path(),
        &[
            "-i",
            "out.mp4",
            "-frames:v",
            "1",
            "-vf",
            "scale=in_color_matrix=bt709:in_range=tv",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgb24",
            "-",
        ],
    );

    let middle = |pixels: &[u8]| [0, 1, 2].map(|part| i32::from(pixels[(18 * 64 + 32) * 3 + part]));
    assert!(
        middle(&plain)[0] > middle(&plain)[2],
        "the source is orange"
    );
    assert!(
        middle(&still)[2] > middle(&still)[0],
        "the table makes it blue"
    );
    for other in [middle(&played), middle(&rendered)] {
        for (a, b) in middle(&still).iter().zip(other) {
            assert!((a - b).abs() <= 4, "{:?} {other:?}", middle(&still));
        }
    }
}

#[test]
fn changing_the_look_makes_a_new_preview() {
    let folder = tempfile::tempdir().unwrap();
    create_source(folder.path());
    let mut data = project(vec![clip("slow", 10, 0), clip("fast", 20, 0)]);
    let before = preview_of(folder.path(), &data, &[]);

    data.shots
        .get_mut(&ShotId("fast".into()))
        .unwrap()
        .look
        .glow = 50;
    let after = preview_of(folder.path(), &data, &[]);

    assert_eq!(before.clips[0].path, after.clips[0].path);
    assert_ne!(before.clips[1].path, after.clips[1].path);
}

#[test]
fn a_broken_lut_is_named_in_the_error() {
    let folder = tempfile::tempdir().unwrap();
    create_source(folder.path());
    fs::write(folder.path().join("bad.cube"), "not a table").unwrap();
    let mut data = project(vec![clip("slow", 10, 0)]);
    data.media.get_mut(&MediaId("source".into())).unwrap().lut = Some("bad.cube".into());

    let error = render_to(folder.path(), data, "out.mp4").unwrap_err();

    assert!(error.to_string().contains("bad.cube"), "{error}");
}
