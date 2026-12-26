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
