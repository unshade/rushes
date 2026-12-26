# 0009: The AI edits through the open window

Status: Accepted

## Context
An AI agent and the user work on the same project at the same time. If each had a copy, one would overwrite the other.

## Decision
- The window holds the only copy. `rushes mcp`, started by the agent, is a translator: it reads and edits by sending requests to the window.
- They talk through a local socket in a folder only the user can open (a named pipe on Windows), never the network. The first window opened gets it; a second one says so and works without the AI.
- The window makes the AI's edits with the same `Edit`s as the user's, so they are checked and undone the same way. Edits sent together are undone together.
- Every edit carries the revision of the project it is based on. If the project has changed since, it is refused and the agent must read again: positions like "clip 3" could mean another clip.
- The AI cannot save. The user decides.
- Requests are answered in `App::logic`, which also runs while the window is hidden, for instance behind the chat.
- The agent sees milliseconds, rounded to the nearest frame. A test checks that writing back what was read changes nothing.

## Limits
The agent can neither open a project, add media, change the music nor render. Pictures of source videos are cropped to 16:9.
