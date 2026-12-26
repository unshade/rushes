# rushes

An AI-assisted video editor: give it rushes and a music track, let an AI agent propose an edit over MCP, review it in a GUI, comment, and render.

**Status: early development.** It can render simple cuts, dissolves and music from a project file. An editor window plays the timeline with sound and edits clips. No titles or effects yet. Targets macOS, Windows and Linux.

## Development

Needs [FFmpeg](https://ffmpeg.org) with x264, [rustup](https://rustup.rs) and either [Task](https://taskfile.dev) or Go. The Rust version is installed automatically from `rust-toolchain.toml`.

```sh
./scripts/task tools   # once
./scripts/task ci      # lint, tests, dependency checks
./scripts/task run -- check examples/chablais.json
./scripts/task run -- open my-project.json
./scripts/task run -- render my-project.json classic preview.mp4 --max-side 1920
```

On Windows, run the script from Git Bash. Design decisions are in [`docs/adr`](docs/adr), contributor rules in [`AGENTS.md`](AGENTS.md).

## Colours
Select a clip to change its look: load a preset such as Fantasy, adjust exposure, contrast, colours and glow, or add a LUT. Install a LUT from the menu, or drop a `.cube` file on the window; it is then available in every project.

Footage filmed in log needs the LUT of its camera: choose it in the same tab, for each source video. Choose None for other footage.

## Edit with an AI
Open a project with `rushes open project.json`, then add this MCP server to your AI agent: command `rushes`, argument `mcp`. The agent sees what you are looking at, and its edits appear in the window, where you can undo them. Only you can save.

On Linux, sound also needs the ALSA headers (`libasound2-dev`).

The window uses the [Inter](https://rsms.me/inter/) font, under the [SIL Open Font License](crates/gui/fonts/LICENSE.txt).

## Licence

Copyright (C) 2026 Noé Steiner. Licensed under the [GNU AGPL v3.0 or later](LICENSE).
