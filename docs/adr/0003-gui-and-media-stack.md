# 0003: egui, wgpu and FFmpeg as a process

Status: Accepted, to be confirmed by the first implementation of each

## Decision
- GUI: `egui`, so the preview can share the renderer's GPU device and the project stays all Rust. It looks less polished than a web UI.
- Rendering: `wgpu`, which targets Metal, DirectX 12 and Vulkan.
- Media: the `ffmpeg` executable run as a child process. It is simpler to build on three systems than linking its libraries. Hardware codecs differ per system, so a software fallback is required.

## Consequences
Raw frames are copied through pipes. If that limits speed, linking FFmpeg can replace it behind the same trait.
