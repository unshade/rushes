# 0010: Looks belong to shots, LUTs to a library

Status: Accepted

## Decision
- A shot has a `Look`: exposure, shadows, temperature, contrast, saturation, vibrance, split tone, glow, and a LUT with its strength. Like the rest of the shot, it is shared by all timelines. The default look changes nothing and is not written to the file.
- A preset such as Fantasy is not a setting: it loads the style settings (contrast, saturation, vibrance, split tone, glow), which stay visible and adjustable. It leaves the corrections of the shot (exposure, shadows, temperature) alone.
- The LUT that converts the camera's log colours belongs to the source video, because it depends on the camera. The user chooses it, or none for footage with normal colours; nothing is guessed. A look LUT comes after it, or takes its place if it was made for log footage: applying such a LUT to converted colours would ruin them. This is guessed from the word "log" in its name, and can be changed.
- Installed LUTs are `.cube` files in the user's data folder, checked when they are installed. Using one copies it to `luts/` next to the project, so that the project still works on another computer. A LUT never replaces another one with the same name.
- Settings that depend on one pixel are computed in Rust and given to FFmpeg as one table. The glow is made of standard FFmpeg filters, with blurs on a small copy.
- Stills, playback and the final render use the same function for colours. A test compares them.
- Dragging a slider makes one edit, when it is released.

## Checks
On a frame of real footage, the glow filters differ from the original script by 0.15 out of 255 on average, in 4K and in previews. With the same settings, average colours are within 10 out of 255 of the approved Chablais film, which also has local contrast, haze removal, a vignette, sharpening and grain.

## Limits
Only three-dimensional `.cube` files. A log LUT is trusted to match the camera. An installed LUT can only be removed by deleting its file.
