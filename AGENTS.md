# AGENTS.md: rules for AI agents and contributors

Read `docs/adr/` first; this file is the short version. A structural decision needs an ADR, and an update here, in the same change.

## Commands
```sh
./scripts/task tools   # once: installs pinned cargo tools into .tools/
./scripts/task         # list tasks
./scripts/task ci      # lint, tests with coverage, dependency checks: must pass before a PR
```

## Architecture (ADR 0001)
- `domain` does no I/O and depends on no workspace crate. `mcp` and `gui` never contain editing logic. `app` is the only wiring point.
- Create a crate only with its first real code. Add a trait only for a test or a second implementation.
- Declare external dependencies in the root `Cargo.toml`, then use `name.workspace = true`.

## Code
- Outside tests, no `unwrap`, `expect`, `panic!`, `list[i]`, bare arithmetic or `as`: use `?`, `get`, `checked_*` or `saturating_*`, and `TryFrom`. Never `unsafe`. Silencing a lint needs a `reason`.
- Receive a checked `Project`, never raw `ProjectData`. Change projects only through `Edit` (ADR 0005). `mcp` asks the window, which holds the only copy (ADR 0009).
- Time is counted in frames or integer nanoseconds, never floating-point seconds.
- Never write to, move or delete source footage.
- Colours are computed only in `media::grade`, for stills, playback and renders alike (ADR 0010).
- Never wait in the window's thread: files, FFmpeg and sound devices go to another thread.

## Tests (ADR 0002)
- Name tests after the behaviour (`new_rejects_a_zero_part`). Use `proptest` for rules that hold for every input.
- Never commit personal footage or commercial music as a fixture.

## Git (ADR 0004)
- Never push to `main`. Branch, open a PR with a conventional-commit title, squash-merge.
- Taskfile only, no Makefile.
