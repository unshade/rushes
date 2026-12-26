# 0006: Rendering a cut with FFmpeg

Status: Accepted. The `wgpu` renderer (ADR 0003) will replace the picture part.

## Decision
- Each clip is rendered to a lossless temporary file, then the files are joined. One FFmpeg process per clip keeps memory low, and unchanged clips can later be reused.
- Frame selection uses whole numbers: output frame `k` shows source frame `floor(k * source length / clip length)`. Tests read the frames back to prove it.
- Frame counts are checked after each step. A short result is an error, not a frozen picture.
- A source whose frame rate or length differs from the project is refused.
- Nothing is overwritten. Work happens in a temporary folder beside the output, and the result is moved into place at the end.
- FFmpeg is started without a shell, with file names marked as files.
- Joined clips are labelled BT.709 explicitly. Without labels FFmpeg guesses, and darkens the picture.

## Limits
Speed is constant within a clip. No effects except dissolves, no grading except a LUT, H.264 8-bit output, BT.709 sources, and files that state their number of frames. Interrupting a render leaves its `.rushes-*` folder behind.
