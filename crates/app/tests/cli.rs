//! Runs the real binary, as a user would.

use assert_cmd::cargo::cargo_bin_cmd;

#[test]
fn version_prints_name_and_version() {
    let expected = format!("rushes {}\n", env!("CARGO_PKG_VERSION"));

    cargo_bin_cmd!("rushes")
        .arg("--version")
        .assert()
        .success()
        .stdout(expected);
}

#[test]
fn unknown_argument_is_a_usage_error() {
    cargo_bin_cmd!("rushes")
        .arg("--nope")
        .assert()
        .failure()
        .code(2);
}

#[test]
fn check_summarises_a_real_edit() {
    let expected = "classic: 3840x2160, 14 clips, 3600 frames, 60.000 s\n\
                    short: 2160x3840, 14 clips, 3600 frames, 60.000 s\n";

    cargo_bin_cmd!("rushes")
        .args(["check", "../../examples/chablais.json"])
        .assert()
        .success()
        .stdout(expected);
}

#[test]
fn check_explains_what_is_wrong() {
    for (file, message) in [
        ("missing.json", "cannot read"),
        (
            "tests/fixtures/unknown-shot.json",
            "uses unknown shot `lake`",
        ),
    ] {
        let assert = cargo_bin_cmd!("rushes").args(["check", file]).assert();

        let output = assert.failure().code(1).get_output().clone();
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert!(stderr.contains(message), "{stderr}");
    }
}

#[test]
fn render_works_from_the_project_folder() {
    let folder = tempfile::tempdir().unwrap();
    let made = std::process::Command::new("ffmpeg")
        .current_dir(folder.path())
        .args(["-v", "error", "-f", "lavfi", "-i", "testsrc=s=64x36:r=30"])
        .args(["-frames:v", "30", "source.mp4"])
        .status()
        .unwrap();
    assert!(made.success());
    let project = r#"{
        "format": 1,
        "media": {
            "a": { "path": "source.mp4", "rate": { "numerator": 30, "denominator": 1 }, "frames": 30 }
        },
        "music": null,
        "shots": { "s": { "media": "a", "start": 0, "end": 30 } },
        "timelines": {
            "main": {
                "width": 64, "height": 36, "rate": { "numerator": 60, "denominator": 1 },
                "clips": [{ "shot": "s", "frames": 20 }]
            }
        }
    }"#;
    std::fs::write(folder.path().join("project.json"), project).unwrap();

    cargo_bin_cmd!("rushes")
        .current_dir(folder.path())
        .args(["render", "project.json", "main", "out.mp4"])
        .args(["--max-side", "32"])
        .assert()
        .success()
        .stdout("out.mp4\n");

    cargo_bin_cmd!("rushes")
        .current_dir(folder.path())
        .args(["probe", "out.mp4"])
        .assert()
        .success()
        .stdout("out.mp4: 32x18, 60/1 fps, 20 frames\n");
}
