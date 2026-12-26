# 0002: Quality gates and tests

Status: Accepted

## Decision
- The Rust version is pinned in `rust-toolchain.toml`; cargo tools are pinned in the Taskfile and in CI.
- `rustfmt` and `clippy` (pedantic) must be clean. `unwrap`, `expect` and `panic!` are refused outside tests.
- Unit tests sit in the file they test. Tests in a crate's `tests/` folder use only its public interface or the real binary.
- Rules that must hold for every input are property tests (`proptest`).
- Media tests will run real FFmpeg on tiny generated clips, never on personal footage. Rendered images will be compared with a tolerance, because GPUs differ slightly.
- CI tests Linux, macOS and Windows. `cargo-deny` checks vulnerabilities, licences and sources.

## Consequences
Hosted CI cannot cover every GPU and hardware encoder; those need checks on real machines.
