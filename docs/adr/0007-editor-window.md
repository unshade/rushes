# 0007: Editor window

Status: Accepted

## Decision
- `gui` holds no editing rules. Drawing only reads the state and returns a list of actions; the actions are then carried out through `engine::Editor`.
- Reading pictures and saving are functions given by `app`. The crate does no I/O and its tests need neither FFmpeg nor a screen (`egui_kittest`).
- Pictures are read by a background thread, newest request first, one preview at a time. Only pictures on screen are kept in memory.
- Saving is explicit. It replaces the file in one step, and refuses if another program changed the file. Closing with unsaved changes asks first.

## Limits
No playback or sound: the window shows still pictures. A dissolve shows only the incoming clip. Pictures come from the full-size sources, so moving through the video takes a moment; proxies will fix that.
