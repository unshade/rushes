# 0005: Checked project file, edits and undo

Status: Accepted

## Decision
- A project is one JSON file: source media, music, named shots, and one timeline per output video. A shot is shared, so correcting it corrects every video using it.
- `ProjectData` is unchecked data; `Project` is only obtainable by checking it. Files and edits both go through that check.
- Unknown fields and other `format` numbers are refused, so a typo or a newer file is never silently ignored.
- Clips store lengths, not positions. Gaps are therefore impossible, and dissolves are the only overlaps.
- Every change is an `Edit` applied by `engine::Editor`. A refused edit changes nothing. Undo keeps whole copies, because a project is small and a copy is always right.
- Paths are relative to the project file, unless absolute.

## Not covered yet
Speed ramps, other transitions, colour, titles and framing. They are added with the code that renders them.
