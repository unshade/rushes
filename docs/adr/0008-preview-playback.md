# 0008: Playback from cached 480p clips

Status: Accepted

## Decision
- Playing 4K sources live is too slow, so each clip is first made at 480p (854 pixels on the longest side) with the same code as the final video.
- Clips are kept in the system's cache folder under a name that depends on all they were made from. An edit makes only the clips it changes. Moving a clip, or changing a dissolve or the music, makes nothing.
- Playback reads the clips one after the other and adds dissolves and music itself, so it can start as soon as the clip under the playhead is ready. On reaching a clip that is not, it waits, then goes on.
- Two clips are made at once, from the playhead on. Measured on an M3 Pro with fourteen 4K shots: 45 s one at a time, 27 s with two, no gain with four, because the clips share one video decoder.
- Each project has its own cache folder. Files that no timeline uses any more are deleted from it, and only files named by this program.
- The sound leads: the picture follows its clock, and late pictures are skipped.
- Nothing slow runs in the window's thread. If the speakers do not open within two seconds, the video plays without sound.
- `gui` declares the `Player` trait it needs, `playback` knows nothing about the window, and `app` connects them.
- The glass look is a tiny blurred copy of the picture on screen, drawn behind translucent panels. It does not show the desktop, which would need different code on each system.

## Limits
Dissolves exist twice: in the final render (FFmpeg) and in playback. A test compares them. While paused, the picture comes from the source: better quality, but slower to appear. Linux needs ALSA.
