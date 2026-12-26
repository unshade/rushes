//! The tools offered to the agent.

use std::{fmt::Write, path::Path, sync::Arc};

use base64::{Engine, prelude::BASE64_STANDARD};
use rmcp::{
    ServerHandler,
    handler::server::wrapper::Parameters,
    model::{CallToolResult, ContentBlock, Implementation, ServerCapabilities, ServerConfig},
    tool, tool_handler, tool_router,
};
use rushes_domain::{Clip, Media, MediaId, Project, Shot, ShotId, Timeline, TimelineId};
use rushes_engine::{Edit, Request, Snapshot};
use schemars::JsonSchema;
use serde::Deserialize;

use crate::{
    Window,
    describe::{Description, to_frame, to_ms},
};

const INSTRUCTIONS: &str = "\
Rushes is a video editor. The user has a project open in its window and sees every change you make \
as you make it.
- Start with read_project. `user_is_looking_at` tells what \"this shot\" means.
- Clip positions (`at`) count from 0. Times are in milliseconds and are rounded to the nearest frame.
- A shot is a passage of a source video, shared by all timelines: changing it changes them all. \
A clip plays its whole shot, stretched to the length of the clip (`speed_percent`).
- Cuts are usually placed on the beats of the music. Keep the lengths of the clips unless the user \
wants another rhythm: to change what is seen, shift or replace the shot.
- Look at the pictures before choosing a passage, and after an edit.
- You cannot save: the user decides, with the Save button.";

const MAX_PICTURES: u8 = 12;
const PICTURE_SIDE: u32 = 640;

/// The MCP server.
pub struct Tools {
    window: Arc<dyn Window>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct TimelinePictures {
    /// Name of the timeline.
    timeline: String,
    /// Start of the passage. The beginning if omitted.
    from_ms: Option<u64>,
    /// End of the passage. The end of the video if omitted.
    to_ms: Option<u64>,
    /// Number of pictures, evenly spaced, from 1 to 12. 6 if omitted.
    count: Option<u8>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct SourcePictures {
    /// Name of the source video in the project.
    media: String,
    /// Start of the passage. The beginning if omitted.
    from_ms: Option<u64>,
    /// End of the passage. The end of the video if omitted.
    to_ms: Option<u64>,
    /// Number of pictures, evenly spaced, from 1 to 12. 6 if omitted.
    count: Option<u8>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct EditProject {
    /// `revision` from the last answer. The edit is refused if the project has changed since.
    revision: u64,
    /// What you are doing, in a few words, shown to the user. Example: "Golden starts 1 s later".
    note: String,
    /// Changes, in order. They are all made or all refused, and are undone together.
    edits: Vec<EditInput>,
}

/// One change.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
enum EditInput {
    /// Takes a shot earlier (negative) or later in its source, keeping its length.
    ShiftShot { shot: String, by_ms: i64 },
    /// Creates a shot, or replaces it in every timeline.
    SetShot {
        shot: String,
        media: String,
        start_ms: u64,
        end_ms: u64,
    },
    /// Inserts a clip before position `at`. The number of clips appends it.
    InsertClip {
        timeline: String,
        at: usize,
        shot: String,
        length_ms: u64,
        /// Overlap with the previous clip, dissolving from one to the other. 0 is a cut.
        #[serde(default)]
        dissolve_ms: u64,
    },
    /// Replaces the clip at position `at`.
    SetClip {
        timeline: String,
        at: usize,
        shot: String,
        length_ms: u64,
        /// Overlap with the previous clip, dissolving from one to the other. 0 is a cut.
        #[serde(default)]
        dissolve_ms: u64,
    },
    /// Removes the clip at position `at`. The following ones move earlier.
    RemoveClip { timeline: String, at: usize },
    /// Moves a clip so that it ends up at position `to`.
    MoveClip {
        timeline: String,
        from: usize,
        to: usize,
    },
}

#[derive(Debug, Deserialize, JsonSchema)]
struct Undo {
    /// `revision` from the last answer.
    revision: u64,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct Show {
    /// Name of the timeline.
    timeline: String,
    /// Position in the timeline.
    at_ms: u64,
    /// Whether to play from there.
    #[serde(default)]
    play: bool,
}

type ToolResult = Result<CallToolResult, String>;

#[tool_router]
impl Tools {
    /// Creates the server of a window.
    pub fn new(window: impl Window) -> Self {
        Self {
            window: Arc::new(window),
        }
    }

    #[tool(
        description = "Reads the project open in the window: timelines, clips, shots, source videos, and what the user is looking at.",
        annotations(read_only_hint = true)
    )]
    async fn read_project(&self) -> ToolResult {
        self.ask(|_| Ok(Request::Read)).await
    }

    #[tool(
        description = "Shows pictures of a timeline, as edited.",
        annotations(read_only_hint = true)
    )]
    async fn look_at_timeline(
        &self,
        Parameters(input): Parameters<TimelinePictures>,
    ) -> ToolResult {
        self.blocking(move |window| {
            let (file, snapshot) = window.ask(Request::Read)?;
            let project = &snapshot.project;
            let timeline = timeline(project, &input.timeline)?;
            let range = (input.from_ms, input.to_ms, input.count);
            let size = timeline.size_within(PICTURE_SIDE);
            let mut content = Vec::new();
            for frame in frames(range, timeline.rate, timeline.frames())? {
                let (index, shot, media, source) =
                    on_screen(project, timeline, frame).ok_or("nothing to see there")?;
                let mut label = caption(timeline.rate, frame);
                write!(label, ", clip {index}, shot {}", shot.0)
                    .map_err(|error| error.to_string())?;
                content.push(ContentBlock::text(label));
                content.push(picture(window, &file, media, source, size)?);
            }
            Ok(CallToolResult::success(content))
        })
        .await
    }

    #[tool(
        description = "Shows pictures of a source video, to find a passage worth using.",
        annotations(read_only_hint = true)
    )]
    async fn look_at_source(&self, Parameters(input): Parameters<SourcePictures>) -> ToolResult {
        self.blocking(move |window| {
            let (file, snapshot) = window.ask(Request::Read)?;
            let media = media(&snapshot.project, &input.media)?;
            let range = (input.from_ms, input.to_ms, input.count);
            let mut content = Vec::new();
            for frame in frames(range, media.rate, media.frames)? {
                content.push(ContentBlock::text(caption(media.rate, frame)));
                content.push(picture(window, &file, media, frame, (PICTURE_SIDE, 360))?);
            }
            Ok(CallToolResult::success(content))
        })
        .await
    }

    #[tool(
        description = "Changes the project. The user sees it at once in the window and can undo it. Returns the new state.",
        annotations(destructive_hint = false)
    )]
    async fn edit_project(&self, Parameters(input): Parameters<EditProject>) -> ToolResult {
        self.ask(move |window| {
            if input.edits.is_empty() {
                return Err("there is no edit to make".to_owned());
            }
            let (_, snapshot) = window.ask(Request::Read)?;
            let edits = input.edits.into_iter();
            Ok(Request::Edit {
                revision: input.revision,
                edits: edits
                    .map(|edit| edit.into_edit(&snapshot.project))
                    .collect::<Result<_, _>>()?,
                note: input.note,
            })
        })
        .await
    }

    #[tool(
        description = "Undoes the last change, whether you or the user made it. Returns the new state.",
        annotations(destructive_hint = false)
    )]
    async fn undo(&self, Parameters(Undo { revision }): Parameters<Undo>) -> ToolResult {
        self.ask(move |_| Ok(Request::Undo { revision })).await
    }

    #[tool(
        description = "Moves the user's window to a position, and plays from there if asked. Changes nothing in the project.",
        annotations(destructive_hint = false)
    )]
    async fn show_to_user(&self, Parameters(input): Parameters<Show>) -> ToolResult {
        self.ask(move |window| {
            let (_, snapshot) = window.ask(Request::Read)?;
            let rate = timeline(&snapshot.project, &input.timeline)?.rate;
            Ok(Request::Show {
                frame: to_frame(rate, input.at_ms)?,
                timeline: TimelineId(input.timeline),
                play: input.play,
            })
        })
        .await
    }
}

impl Tools {
    /// Sends the request made by `prepare`, and describes the state after it.
    async fn ask(
        &self,
        prepare: impl FnOnce(&dyn Window) -> Result<Request, String> + Send + 'static,
    ) -> ToolResult {
        self.blocking(move |window| {
            let request = prepare(window)?;
            let (file, snapshot): (_, Snapshot) = window.ask(request)?;
            let text = serde_json::to_string(&Description::new(&file, &snapshot))
                .map_err(|error| error.to_string())?;
            Ok(CallToolResult::success(vec![ContentBlock::text(text)]))
        })
        .await
    }

    /// Runs slow work in its own thread, so that the server keeps listening.
    async fn blocking(
        &self,
        work: impl FnOnce(&dyn Window) -> ToolResult + Send + 'static,
    ) -> ToolResult {
        let window = Arc::clone(&self.window);
        tokio::task::spawn_blocking(move || work(&*window))
            .await
            .map_err(|error| error.to_string())?
    }
}

#[allow(
    clippy::unused_async_trait_impl,
    reason = "written by the `tool_handler` macro"
)]
#[tool_handler]
impl ServerHandler for Tools {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("rushes", env!("CARGO_PKG_VERSION")))
            .with_instructions(INSTRUCTIONS)
    }
}

impl EditInput {
    fn into_edit(self, project: &Project) -> Result<Edit, String> {
        let clip = |timeline_name: &str, shot, length_ms, dissolve_ms| {
            let rate = timeline(project, timeline_name)?.rate;
            Ok::<_, String>(Clip {
                shot: ShotId(shot),
                frames: to_frame(rate, length_ms)?,
                dissolve: to_frame(rate, dissolve_ms)?,
            })
        };
        Ok(match self {
            Self::ShiftShot { shot, by_ms } => Edit::ShiftShot {
                id: ShotId(shot),
                nanos: by_ms
                    .checked_mul(1_000_000)
                    .ok_or_else(|| format!("{by_ms} ms is too long"))?,
            },
            Self::SetShot {
                shot,
                media: name,
                start_ms,
                end_ms,
            } => {
                let rate = media(project, &name)?.rate;
                Edit::SetShot {
                    id: ShotId(shot),
                    shot: Shot {
                        media: MediaId(name),
                        start: to_frame(rate, start_ms)?,
                        end: to_frame(rate, end_ms)?,
                    },
                }
            }
            Self::InsertClip {
                timeline,
                at,
                shot,
                length_ms,
                dissolve_ms,
            } => Edit::InsertClip {
                at,
                clip: clip(&timeline, shot, length_ms, dissolve_ms)?,
                timeline: TimelineId(timeline),
            },
            Self::SetClip {
                timeline,
                at,
                shot,
                length_ms,
                dissolve_ms,
            } => Edit::SetClip {
                at,
                clip: clip(&timeline, shot, length_ms, dissolve_ms)?,
                timeline: TimelineId(timeline),
            },
            Self::RemoveClip { timeline, at } => Edit::RemoveClip {
                timeline: TimelineId(timeline),
                at,
            },
            Self::MoveClip { timeline, from, to } => Edit::MoveClip {
                timeline: TimelineId(timeline),
                from,
                to,
            },
        })
    }
}

fn timeline<'a>(project: &'a Project, name: &str) -> Result<&'a Timeline, String> {
    let timelines = &project.data().timelines;
    timelines
        .get(&TimelineId(name.to_owned()))
        .ok_or_else(|| format!("unknown timeline `{name}`"))
}

fn media<'a>(project: &'a Project, name: &str) -> Result<&'a Media, String> {
    let media = &project.data().media;
    media
        .get(&MediaId(name.to_owned()))
        .ok_or_else(|| format!("unknown media `{name}`"))
}

/// Position of the clip on screen at `frame`, its shot, its source and the source frame.
fn on_screen<'a>(
    project: &'a Project,
    timeline: &'a Timeline,
    frame: u64,
) -> Option<(usize, &'a ShotId, &'a Media, u64)> {
    let data = project.data();
    let (index, offset) = timeline.clip_at(frame)?;
    let clip = timeline.clips.get(index)?;
    let shot = data.shots.get(&clip.shot)?;
    let media = data.media.get(&shot.media)?;
    let source = shot.source_frame(offset, clip.frames)?;
    Some((index, &clip.shot, media, source))
}

/// Middles of `count` equal parts of a passage, so that neither edge is favoured.
fn frames(
    (from_ms, to_ms, count): (Option<u64>, Option<u64>, Option<u8>),
    rate: rushes_domain::FrameRate,
    length: u64,
) -> Result<Vec<u64>, String> {
    let from = from_ms.map_or(Ok(0), |ms| to_frame(rate, ms))?;
    let to = to_ms
        .map_or(Ok(length), |ms| to_frame(rate, ms))?
        .min(length);
    let passage = to
        .checked_sub(from)
        .filter(|frames| *frames > 0)
        .ok_or("this passage is empty or after the end")?;
    let count = u64::from(count.unwrap_or(6).clamp(1, MAX_PICTURES));
    let middle = |part: u64| {
        let halves = part.checked_mul(2)?.checked_add(1)?;
        let offset = passage
            .checked_mul(halves)?
            .checked_div(count.checked_mul(2)?)?;
        from.checked_add(offset)
    };
    Ok((0..count).filter_map(middle).collect())
}

fn caption(rate: rushes_domain::FrameRate, frame: u64) -> String {
    to_ms(rate, frame).map_or_else(String::new, |ms| format!("{ms} ms"))
}

fn picture(
    window: &dyn Window,
    file: &Path,
    media: &Media,
    frame: u64,
    size: (u32, u32),
) -> Result<ContentBlock, String> {
    let jpeg = window.picture(file, media, frame, size)?;
    Ok(ContentBlock::image(
        BASE64_STANDARD.encode(jpeg),
        "image/jpeg",
    ))
}
