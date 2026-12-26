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
