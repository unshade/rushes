# 0008: Playback from a cached 480p preview

Status: Accepted

## Decision
- Playing 4K sources live is too slow, so a timeline is first rendered at 480p (854 pixels on the longest side) with the same code as the final video.
- Every clip is kept in the system's cache folder under a name that depends on all it was made from. An edit renders only the clips it changes.
- Each project has its own cache folder. Files that no timeline uses any more are deleted from it, and only files named by this program.
- The sound leads: the picture follows its clock, and late pictures are skipped.
- Nothing slow runs in the window's thread. If the speakers do not open within two seconds, the video plays without sound.
- `gui` declares the `Player` trait it needs, `playback` knows nothing about the window, and `app` connects them.
- The glass look is a tiny blurred copy of the picture on screen, drawn behind translucent panels. It does not show the desktop, which would need different code on each system.

## Limits
While paused, the picture comes from the source: better quality, but slower to appear. Linux needs ALSA.
