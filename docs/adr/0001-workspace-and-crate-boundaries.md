# 0001: One workspace, one crate per layer

Status: Accepted

## Context
An AI agent (over MCP) and a person (in the GUI) edit the same project. If editing rules live in either adapter, the two drift apart.

## Decision
One Cargo workspace producing one binary. Cargo refuses undeclared and circular dependencies between crates, so the layers are enforced by the compiler.

| Crate | Responsibility | May depend on |
|---|---|---|
| `domain` | project, timeline, exact time, looks; no I/O | nothing in the workspace |
| `engine` | use cases, undo, jobs, and the traits it needs | `domain` |
| `media` | FFmpeg: probe, decode, encode, proxies | `engine`, `domain` |
| `analysis` | beats, stability, contact sheets | `engine`, `domain` |
| `render` | wgpu: colour, ramps, transitions, titles | `engine`, `domain` |
| `playback` | plays a preview with sound | `media`, `domain` |
| `mcp`, `gui` | thin adapters, no editing logic | `engine`, `domain` |
| `app` | the binary, command line and only wiring point | everything |

- A crate is created with its first real code. Today: `domain`, `engine`, `media`, `playback`, `gui`, `mcp` and `app`.
- Traits are declared where they are used (`engine`) and implemented in the outer crates. Add one only when a test or a second implementation needs it.
- Dependencies are passed to constructors. No global mutable state.
- Errors are typed with `thiserror`. Library code never panics.
- Source footage is opened read-only.

## Consequences
Adapters stay thin and every layer is testable alone, at the cost of more `Cargo.toml` files.
