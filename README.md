# rushes

An AI-assisted video editor: give it rushes and a music track, let an AI agent propose an edit over MCP, review it in a GUI, comment, and render.

**Status: early development.** It can check a project file, but not edit or render video yet. Targets macOS, Windows and Linux.

## Development

Needs [rustup](https://rustup.rs) and either [Task](https://taskfile.dev) or Go. The Rust version is installed automatically from `rust-toolchain.toml`.

```sh
./scripts/task tools   # once
./scripts/task ci      # lint, tests, dependency checks
./scripts/task run -- check examples/chablais.json
```

On Windows, run the script from Git Bash. Design decisions are in [`docs/adr`](docs/adr), contributor rules in [`AGENTS.md`](AGENTS.md).

## Licence

Copyright (C) 2026 Noé Steiner. Licensed under the [GNU AGPL v3.0 or later](LICENSE).
