//! State of the window and what can change it.
//!
//! Drawing (in `panels`) only reads this state and lists the user's [`Action`]s. They are carried
//! out afterwards.

use std::collections::BTreeSet;

use eframe::egui::{
    Context, Key, KeyboardShortcut, Modifiers, TextureHandle, TextureOptions, Ui, ViewportCommand,
};
use rushes_domain::{FrameRate, Project, Shot, Timeline, TimelineId};
use rushes_engine::{Edit, Editor};

use crate::{
    light::{Backdrop, Light},
    player::{Player, PlayerPicture, PlayerStatus},
    stills::{self, LoadStill, Stills, image},
    theme,
};

/// Saves a project, or explains why it cannot.
pub type SaveProject = dyn FnMut(&Project) -> Result<(), String>;

/// What the window cannot do by itself.
pub struct Services {
    /// Reads a picture of a source video.
    pub load: Box<LoadStill>,
    /// Saves the project.
    pub save: Box<SaveProject>,
    /// Plays timelines.
    pub player: Box<dyn Player>,
}

const PREVIEW_SIDE: u32 = 960;
const THUMBNAIL_SIDE: u32 = 240;
/// The backdrop follows one playback picture out of this many.
const LIGHT_EVERY: u64 = 12;

/// Something the user asked for.
pub(crate) enum Action {
    ShowTimeline(TimelineId),
    Seek(u64),
    Select(usize),
    TogglePlay,
    Edit(Edit),
    /// Moves a clip and keeps it selected.
    MoveTo(usize, usize),
    Undo,
    Redo,
    Save,
    CloseWithoutSaving,
    SaveAndClose,
    KeepOpen,
}

/// State of the window.
pub struct EditorView {
    pub(crate) title: String,
    pub(crate) editor: Editor,
    saved: Project,
    pub(crate) timeline: TimelineId,
    pub(crate) playhead: u64,
    pub(crate) selected: Option<usize>,
    pub(crate) stills: Stills,
    save: Box<SaveProject>,
    player: Box<dyn Player>,
    pub(crate) player_status: PlayerStatus,
    /// The user wants playback: it runs whenever the clip is ready and the mouse released.
    pub(crate) wants_play: bool,
    /// Whether the current run of playback has shown a picture.
    has_shown: bool,
    /// Texture reused for every playback picture.
    screen: Option<TextureHandle>,
    /// Last picture shown, kept while the next one is loading.
    pub(crate) last: Option<TextureHandle>,
    pub(crate) backdrop: Backdrop,
    pub(crate) message: Option<String>,
    pub(crate) confirm_close: bool,
}

impl EditorView {
    /// Shows `project`, starting with its first timeline.
    #[must_use]
    pub fn new(context: &Context, title: &str, project: Project, services: Services) -> Self {
        theme::install(context);
        let first = project.data().timelines.keys().next().cloned();
        let mut view = Self {
            title: title.to_owned(),
            timeline: first.unwrap_or(TimelineId(String::new())),
            saved: project.clone(),
            editor: Editor::new(project),
            playhead: 0,
            selected: None,
            stills: Stills::new(context, services.load),
            save: services.save,
            player: services.player,
            player_status: PlayerStatus::Preparing { done: 0, total: 0 },
            wants_play: false,
            has_shown: false,
            screen: None,
            last: None,
            backdrop: Backdrop::new(),
            message: None,
            confirm_close: false,
        };
        view.prepare();
        view
    }

    /// The project as edited so far.
    #[must_use]
    pub fn project(&self) -> &Project {
        self.editor.project()
    }

    /// Timeline frame on screen.
    #[must_use]
    pub fn playhead(&self) -> u64 {
        self.playhead
    }

    /// Draws the window and carries out what the user did.
    pub fn show(&mut self, ui: &mut Ui) {
        self.stills.receive();
        self.request_stills();
        self.advance_playback(ui.ctx());
        self.update_picture();
        self.intercept_close(ui.ctx());

        let mut actions = self.shortcuts(ui.ctx());
        self.draw(ui, &mut actions);
        for action in actions {
            self.perform(action, ui.ctx());
        }
    }

    pub(crate) fn current(&self) -> Option<&Timeline> {
        self.project().data().timelines.get(&self.timeline)
    }

    pub(crate) fn is_modified(&self) -> bool {
        *self.project() != self.saved
    }

    fn prepare(&mut self) {
        self.player.prepare(self.editor.project(), &self.timeline);
        self.player_status = self.player.status();
    }

    fn advance_playback(&mut self, context: &Context) {
        self.player.look_at(self.playhead);
        self.player_status = self.player.status();
        if self.player.is_playing() {
            if let Some(picture) = self.player.next_picture() {
                self.has_shown = true;
                self.playhead = picture.frame;
                self.show_playback(context, &picture);
            }
            if !self.player.is_playing() {
                self.end_run();
            }
            context.request_repaint();
            return;
        }
        if let PlayerStatus::Failed(error) = &self.player_status {
            if self.wants_play {
                self.message = Some(error.clone());
                self.wants_play = false;
            }
            return;
        }
        let is_dragging = context.input(|input| input.pointer.any_down());
        if self.wants_play && !is_dragging && self.player.can_play(self.playhead) {
            self.has_shown = false;
            if let Err(error) = self.player.play(self.playhead) {
                self.message = Some(error);
                self.wants_play = false;
            }
            context.request_repaint();
        } else if self.wants_play || self.player_status != PlayerStatus::Ready {
            // Something is on its way.
            context.request_repaint_after(std::time::Duration::from_millis(50));
        }
    }

    fn show_playback(&mut self, context: &Context, picture: &PlayerPicture) {
        match image(picture.size, &picture.pixels) {
            Ok(image) => {
                if picture.frame.is_multiple_of(LIGHT_EVERY) {
                    self.backdrop.follow(&Light::of(&image));
                }
                let screen = self.screen.get_or_insert_with(|| {
                    context.load_texture("screen", image.clone(), TextureOptions::LINEAR)
                });
                screen.set(image, TextureOptions::LINEAR);
                self.last = Some(screen.clone());
            }
            Err(error) => self.message = Some(error),
        }
    }

    /// Playback has stopped by itself: at the end, or before a clip that is not ready.
    fn end_run(&mut self) {
        let next = self.playhead.saturating_add(1);
        let has_more = self
            .current()
            .is_some_and(|timeline| next < timeline.frames());
        if !self.has_shown {
            // Trying again would fail again.
            self.message = Some("this clip cannot be played".to_owned());
            self.wants_play = false;
        } else if has_more {
            // Goes on as soon as the next clip is ready.
            self.playhead = next;
        } else {
            self.wants_play = false;
        }
    }

    /// Playback is wanted, but the clip is not ready.
    pub(crate) fn is_waiting(&self) -> bool {
        self.wants_play && !self.player.is_playing()
    }

    /// While paused, shows the full-quality picture as soon as it is there.
    fn update_picture(&mut self) {
        if self.player.is_playing() {
            return;
        }
        let key = self
            .current()
            .and_then(|timeline| self.preview_key(timeline))
            .map(|(key, _)| key);
        if let Some(Ok(still)) = key.and_then(|key| self.stills.get(&key)) {
            self.last = Some(still.texture.clone());
            self.backdrop.follow(&still.light);
        }
    }

    fn perform(&mut self, action: Action, context: &Context) {
        self.message = None;
        let before = (self.project().clone(), self.timeline.clone());
        match action {
            Action::ShowTimeline(id) => {
                self.timeline = id;
                self.playhead = 0;
                self.selected = None;
                self.last = None;
                self.screen = None;
            }
            Action::Seek(frame) => {
                // Playback goes on from there once the mouse is released.
                self.player.pause();
                self.playhead = frame;
            }
            Action::Select(index) => self.selected = Some(index),
            Action::TogglePlay => self.toggle_play(),
            Action::Edit(edit) => self.edit(edit),
            Action::MoveTo(from, to) => {
                self.edit(Edit::MoveClip {
                    timeline: self.timeline.clone(),
                    from,
                    to,
                });
                if self.message.is_none() {
                    self.selected = Some(to);
                }
            }
            Action::Undo => {
                self.editor.undo();
            }
            Action::Redo => {
                self.editor.redo();
            }
            Action::Save => self.save(),
            Action::KeepOpen => self.confirm_close = false,
            Action::CloseWithoutSaving => {
                self.saved = self.project().clone();
                context.send_viewport_cmd(ViewportCommand::Close);
            }
            Action::SaveAndClose => {
                self.save();
                self.confirm_close = false;
                if !self.is_modified() {
                    context.send_viewport_cmd(ViewportCommand::Close);
                }
            }
        }
        if (self.project(), &self.timeline) != (&before.0, &before.1) {
            self.wants_play = false;
            self.prepare();
        }
        // An edit or an undo may have shortened the timeline.
        let (frames, clips) = self
            .current()
            .map_or((0, 0), |timeline| (timeline.frames(), timeline.clips.len()));
        self.playhead = self.playhead.min(frames.saturating_sub(1));
        self.selected = self.selected.filter(|index| *index < clips);
    }

    fn toggle_play(&mut self) {
        if self.wants_play {
            self.player.pause();
            self.wants_play = false;
            return;
        }
        if let PlayerStatus::Failed(error) = &self.player_status {
            self.message = Some(error.clone());
            return;
        }
        let last = self
            .current()
            .map_or(0, |timeline| timeline.frames().saturating_sub(1));
        if self.playhead >= last {
            self.playhead = 0;
        }
        self.wants_play = true;
    }

    fn edit(&mut self, edit: Edit) {
        if let Err(error) = self.editor.apply(edit) {
            self.message = Some(error.to_string());
        }
    }

    fn save(&mut self) {
        match (self.save)(self.editor.project()) {
            Ok(()) => self.saved = self.project().clone(),
            Err(error) => self.message = Some(error),
        }
    }

    /// Asks before closing a modified project.
    fn intercept_close(&mut self, context: &Context) {
        if context.input(|input| input.viewport().close_requested()) && self.is_modified() {
            context.send_viewport_cmd(ViewportCommand::CancelClose);
            self.confirm_close = true;
        }
    }

    fn shortcuts(&self, context: &Context) -> Vec<Action> {
        if self.confirm_close {
            return Vec::new();
        }
        let shift = Modifiers::COMMAND | Modifiers::SHIFT;
        let mut actions = Vec::new();
        context.input_mut(|input| {
            let mut pressed =
                |modifiers, key| input.consume_shortcut(&KeyboardShortcut::new(modifiers, key));
            // Redo first: Undo would also accept the version with Shift.
            if pressed(shift, Key::Z) {
                actions.push(Action::Redo);
            }
            if pressed(Modifiers::COMMAND, Key::Z) {
                actions.push(Action::Undo);
            }
            if pressed(Modifiers::COMMAND, Key::S) {
                actions.push(Action::Save);
            }
            if pressed(Modifiers::NONE, Key::Space) {
                actions.push(Action::TogglePlay);
            }
            if pressed(Modifiers::NONE, Key::ArrowLeft) {
                actions.push(Action::Seek(self.playhead.saturating_sub(1)));
            }
            if pressed(Modifiers::NONE, Key::ArrowRight) {
                actions.push(Action::Seek(self.playhead.saturating_add(1)));
            }
        });
        actions
    }

    /// Asks for the pictures on screen and frees the others.
    fn request_stills(&mut self) {
        let Some(timeline) = self.current() else {
            return;
        };
        let preview = self.preview_key(timeline);
        let thumbnails: Vec<_> = (0..timeline.clips.len())
            .filter_map(|index| self.thumbnail_key(timeline, index))
            .collect();
        let preview_size = size(timeline, PREVIEW_SIDE);

        let keep: BTreeSet<_> = thumbnails
            .iter()
            .chain(&preview)
            .map(|(key, _)| key.clone())
            .collect();
        self.stills.keep_only(&keep);
        for (key, media) in thumbnails {
            self.stills.request(key, &media);
        }
        // One preview at a time: dragging quickly must not pile up work.
        if let Some((key, media)) = preview
            && !self.stills.is_reading(preview_size)
        {
            self.stills.request(key, &media);
        }
    }

    fn preview_key(&self, timeline: &Timeline) -> Option<(stills::Key, rushes_domain::Media)> {
        let (index, offset) = timeline.clip_at(self.playhead)?;
        self.key(timeline, index, offset, PREVIEW_SIDE)
    }

    /// The middle of the clip represents it best.
    pub(crate) fn thumbnail_key(
        &self,
        timeline: &Timeline,
        index: usize,
    ) -> Option<(stills::Key, rushes_domain::Media)> {
        let middle = timeline.clips.get(index)?.frames.checked_div(2)?;
        self.key(timeline, index, middle, THUMBNAIL_SIDE)
    }

    fn key(
        &self,
        timeline: &Timeline,
        index: usize,
        offset: u64,
        side: u32,
    ) -> Option<(stills::Key, rushes_domain::Media)> {
        let data = self.project().data();
        let clip = timeline.clips.get(index)?;
        let shot = data.shots.get(&clip.shot)?;
        let media = data.media.get(&shot.media)?;
        let frame = shot.source_frame(offset, clip.frames)?;
        let key = (shot.media.clone(), frame, size(timeline, side));
        Some((key, media.clone()))
    }
}

/// The same shot, taken earlier or later in its source. It never starts before the first frame.
pub(crate) fn shifted(shot: &Shot, step: u64, later: bool) -> Shot {
    let move_frame = |frame: u64| {
        if later {
            frame.saturating_add(step)
        } else {
            frame.saturating_sub(step.min(shot.start))
        }
    };
    Shot {
        media: shot.media.clone(),
        start: move_frame(shot.start),
        end: move_frame(shot.end),
    }
}

/// Minutes, seconds and hundredths.
pub(crate) fn time(rate: FrameRate, frame: u64) -> String {
    let Some(nanos) = rate.start_of(frame) else {
        return "?".to_owned();
    };
    let seconds = nanos / 1_000_000_000;
    let hundredths = nanos % 1_000_000_000 / 10_000_000;
    format!("{}:{:02}.{hundredths:02}", seconds / 60, seconds % 60)
}

/// Picture size with the shape of the timeline and `side` pixels on the longest side.
pub(crate) fn size(timeline: &Timeline, side: u32) -> (u32, u32) {
    let longest = u64::from(timeline.width.max(timeline.height));
    let scale = |length: u32| {
        u64::from(length)
            .checked_mul(u64::from(side))
            .and_then(|scaled| scaled.checked_div(longest))
            .and_then(|scaled| u32::try_from(scaled).ok())
            .unwrap_or(side)
            .max(1)
    };
    (scale(timeline.width), scale(timeline.height))
}
