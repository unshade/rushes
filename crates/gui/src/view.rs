//! Content of the window.
//!
//! Drawing only reads the state and lists the user's [`Action`]s. They are carried out afterwards.

use std::collections::BTreeSet;

use eframe::egui::{
    self, Button, CentralPanel, Color32, Context, CornerRadius, Id, Key, KeyboardShortcut, Modal,
    Modifiers, Panel, Rect, RichText, Sense, Stroke, StrokeKind, Ui, ViewportCommand, pos2, vec2,
};
use rushes_domain::{FrameRate, Project, Shot, Timeline, TimelineId};
use rushes_engine::{Edit, Editor};

use crate::{
    stills::{self, LoadStill, Stills},
    timeline::{frame_at, position},
};

/// Saves a project, or explains why it cannot.
pub type SaveProject = dyn FnMut(&Project) -> Result<(), String>;

const PREVIEW_SIDE: u32 = 960;
const THUMBNAIL_SIDE: u32 = 240;
const PLAYHEAD: Color32 = Color32::from_rgb(255, 90, 70);
const FULL_PICTURE: Rect = Rect {
    min: pos2(0.0, 0.0),
    max: pos2(1.0, 1.0),
};

/// Something the user asked for.
enum Action {
    ShowTimeline(TimelineId),
    Seek(u64),
    Select(usize),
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
    editor: Editor,
    saved: Project,
    timeline: TimelineId,
    playhead: u64,
    selected: Option<usize>,
    stills: Stills,
    save: Box<SaveProject>,
    message: Option<String>,
    confirm_close: bool,
}

impl EditorView {
    /// Shows `project`, starting with its first timeline.
    #[must_use]
    pub fn new(
        context: &Context,
        project: Project,
        load: Box<LoadStill>,
        save: Box<SaveProject>,
    ) -> Self {
        let first = project.data().timelines.keys().next().cloned();
        Self {
            timeline: first.unwrap_or(TimelineId(String::new())),
            saved: project.clone(),
            editor: Editor::new(project),
            playhead: 0,
            selected: None,
            stills: Stills::new(context, load),
            save,
            message: None,
            confirm_close: false,
        }
    }

    /// The project as edited so far.
    #[must_use]
    pub fn project(&self) -> &Project {
        self.editor.project()
    }

    /// Draws the window and carries out what the user did.
    pub fn show(&mut self, ui: &mut Ui) {
        self.stills.receive();
        self.request_stills();
        self.intercept_close(ui.ctx());

        let mut actions = self.shortcuts(ui.ctx());
        Panel::top("toolbar").show(ui, |ui| self.toolbar(ui, &mut actions));
        Panel::bottom("timeline")
            .exact_size(190.0)
            .show(ui, |ui| self.strip(ui, &mut actions));
        Panel::right("clip")
            .exact_size(250.0)
            .show(ui, |ui| self.inspector(ui, &mut actions));
        CentralPanel::default().show(ui, |ui| self.preview(ui));
        if self.confirm_close {
            confirm_close(ui.ctx(), &mut actions);
        }

        for action in actions {
            self.perform(action, ui.ctx());
        }
    }

    fn current(&self) -> Option<&Timeline> {
        self.project().data().timelines.get(&self.timeline)
    }

    fn is_modified(&self) -> bool {
        *self.project() != self.saved
    }

    fn perform(&mut self, action: Action, context: &Context) {
        self.message = None;
        match action {
            Action::ShowTimeline(id) => {
                self.timeline = id;
                self.playhead = 0;
                self.selected = None;
            }
            Action::Seek(frame) => self.playhead = frame,
            Action::Select(index) => self.selected = Some(index),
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
        // An edit or an undo may have shortened the timeline.
        let (frames, clips) = self
            .current()
            .map_or((0, 0), |timeline| (timeline.frames(), timeline.clips.len()));
        self.playhead = self.playhead.min(frames.saturating_sub(1));
        self.selected = self.selected.filter(|index| *index < clips);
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
            if pressed(Modifiers::NONE, Key::ArrowLeft) {
                actions.push(Action::Seek(self.playhead.saturating_sub(1)));
            }
            if pressed(Modifiers::NONE, Key::ArrowRight) {
                actions.push(Action::Seek(self.playhead.saturating_add(1)));
            }
        });
        actions
    }

    fn toolbar(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            for id in self.project().data().timelines.keys() {
                if ui.selectable_label(*id == self.timeline, &id.0).clicked() {
                    actions.push(Action::ShowTimeline(id.clone()));
                }
            }
            ui.separator();
            let mut button = |label, enabled, action| {
                if ui.add_enabled(enabled, Button::new(label)).clicked() {
                    actions.push(action);
                }
            };
            button("Undo", self.editor.can_undo(), Action::Undo);
            button("Redo", self.editor.can_redo(), Action::Redo);
            button("Save", self.is_modified(), Action::Save);
            if self.is_modified() {
                ui.weak("Not saved");
            }
            if let Some(message) = &self.message {
                ui.colored_label(ui.visuals().error_fg_color, message);
            }
        });
        ui.add_space(4.0);
    }

    fn preview(&self, ui: &mut Ui) {
        let Some(timeline) = self.current() else {
            ui.weak("This project has no timeline.");
            return;
        };
        ui.horizontal(|ui| {
            ui.strong(time(timeline.rate, self.playhead));
            ui.weak(format!(
                "of {}, frame {}",
                time(timeline.rate, timeline.frames()),
                self.playhead
            ));
        });
        let area = ui.available_rect_before_wrap();
        let picture = fit(area, timeline);
        ui.painter()
            .rect_filled(picture, CornerRadius::ZERO, Color32::BLACK);
        let still = self
            .preview_key(timeline)
            .and_then(|(key, _)| self.stills.get(&key));
        match still {
            Some(Ok(texture)) => {
                ui.painter()
                    .image(texture.id(), picture, FULL_PICTURE, Color32::WHITE);
            }
            Some(Err(error)) => {
                ui.put(
                    picture,
                    egui::Label::new(RichText::new(error).color(PLAYHEAD)),
                );
            }
            None if timeline.clips.is_empty() => {
                ui.put(picture, egui::Label::new("Empty timeline"));
            }
            None => {
                ui.put(picture, egui::Spinner::new());
            }
        }
    }

    fn strip(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let Some(timeline) = self.current() else {
            return;
        };
        ui.add_space(4.0);
        let total = timeline.frames();
        let width = ui.available_width();
        let (ruler, response) = ui.allocate_exact_size(vec2(width, 24.0), Sense::click_and_drag());
        let across = ruler.x_range();
        if let Some(pointer) = response.interact_pointer_pos() {
            actions.push(Action::Seek(frame_at(pointer.x, total, across)));
        }
        ui.painter()
            .rect_filled(ruler, CornerRadius::same(3), ui.visuals().faint_bg_color);

        let (clips, _) = ui.allocate_exact_size(vec2(width, 130.0), Sense::hover());
        let mut starts = timeline.placed_clips().map(|(start, _)| start).skip(1);
        for (index, (start, clip)) in timeline.placed_clips().enumerate() {
            let end = starts.next().unwrap_or(total);
            let left = position(start, total, across);
            let right = position(end, total, across);
            let area = Rect::from_x_y_ranges(left..=right, clips.y_range()).shrink2(vec2(1.0, 0.0));
            let (picture, label) = area.split_top_bottom_at_y(area.bottom() - 28.0);
            ui.painter()
                .rect_filled(picture, CornerRadius::ZERO, Color32::from_gray(40));
            if let Some((key, _)) = self.thumbnail_key(timeline, index)
                && let Some(Ok(texture)) = self.stills.get(&key)
            {
                ui.painter().with_clip_rect(picture).image(
                    texture.id(),
                    cover(picture, timeline),
                    FULL_PICTURE,
                    Color32::WHITE,
                );
            }
            let selected = self.selected == Some(index);
            let button = Button::selectable(selected, &clip.shot.0).truncate();
            let clicked = ui.put(label, button).clicked()
                || ui
                    .interact(picture, Id::unique(("picture", index)), Sense::click())
                    .clicked();
            if clicked {
                actions.push(Action::Select(index));
                actions.push(Action::Seek(start));
            }
            if selected {
                ui.painter().rect_stroke(
                    picture,
                    CornerRadius::ZERO,
                    Stroke::new(2.0, ui.visuals().selection.stroke.color),
                    StrokeKind::Inside,
                );
            }
        }
        if total > 0 {
            let x = position(self.playhead, total, across);
            ui.painter()
                .vline(x, ruler.top()..=clips.bottom(), Stroke::new(2.0, PLAYHEAD));
        }
        ui.weak("Drag the bar to look through the video. Left and right arrows move one frame.");
    }

    fn inspector(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        ui.add_space(6.0);
        let data = self.project().data();
        let selected = self.selected.and_then(|index| {
            let timeline = self.current()?;
            let clip = timeline.clips.get(index)?;
            let shot = data.shots.get(&clip.shot)?;
            let media = data.media.get(&shot.media)?;
            Some((index, timeline, clip, shot, media))
        });
        let Some((index, timeline, clip, shot, media)) = selected else {
            ui.weak("Click a clip to change it.");
            return;
        };
        ui.heading(&clip.shot.0);
        ui.label(format!("Source: {}", shot.media.0));
        ui.label(format!(
            "From {} to {}",
            time(media.rate, shot.start),
            time(media.rate, shot.end)
        ));
        ui.label(format!("On screen: {}", time(timeline.rate, clip.frames)));

        ui.add_space(12.0);
        ui.strong("Start in the source");
        ui.horizontal(|ui| {
            for (label, nanos, later) in [
                ("-1 s", 1_000_000_000, false),
                ("-0.1 s", 100_000_000, false),
                ("+0.1 s", 100_000_000, true),
                ("+1 s", 1_000_000_000, true),
            ] {
                if ui.button(label).clicked()
                    && let Some(step) = media.rate.frame_at(nanos)
                {
                    actions.push(Action::Edit(Edit::SetShot {
                        id: clip.shot.clone(),
                        shot: shifted(shot, step, later),
                    }));
                }
            }
        });
        let users: Vec<&str> = data
            .timelines
            .iter()
            .filter(|(_, timeline)| timeline.clips.iter().any(|other| other.shot == clip.shot))
            .map(|(id, _)| id.0.as_str())
            .collect();
        ui.weak(format!("Changes: {}", users.join(", ")));

        ui.add_space(12.0);
        ui.strong("Order");
        ui.horizontal(|ui| {
            let earlier = index.checked_sub(1);
            let later = index
                .checked_add(1)
                .filter(|next| *next < timeline.clips.len());
            for (label, target) in [("Move left", earlier), ("Move right", later)] {
                let clicked = ui
                    .add_enabled(target.is_some(), Button::new(label))
                    .clicked();
                if clicked && let Some(to) = target {
                    actions.push(Action::MoveTo(index, to));
                }
            }
        });
        ui.add_space(12.0);
        if ui.button("Remove clip").clicked() {
            actions.push(Action::Edit(Edit::RemoveClip {
                timeline: self.timeline.clone(),
                at: index,
            }));
        }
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
    fn thumbnail_key(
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

fn confirm_close(context: &Context, actions: &mut Vec<Action>) {
    Modal::new(Id::unique("confirm close")).show(context, |ui| {
        ui.heading("Save your changes?");
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            for (label, action) in [
                ("Save and close", Action::SaveAndClose),
                ("Close without saving", Action::CloseWithoutSaving),
                ("Cancel", Action::KeepOpen),
            ] {
                if ui.button(label).clicked() {
                    actions.push(action);
                }
            }
        });
    });
}

/// The same shot, taken earlier or later in its source. It never starts before the first frame.
fn shifted(shot: &Shot, step: u64, later: bool) -> Shot {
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
fn time(rate: FrameRate, frame: u64) -> String {
    let Some(nanos) = rate.start_of(frame) else {
        return "?".to_owned();
    };
    let seconds = nanos / 1_000_000_000;
    let hundredths = nanos % 1_000_000_000 / 10_000_000;
    format!("{}:{:02}.{hundredths:02}", seconds / 60, seconds % 60)
}

/// Picture size with the shape of the timeline and `side` pixels on the longest side.
fn size(timeline: &Timeline, side: u32) -> (u32, u32) {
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

/// Width divided by height.
fn shape(timeline: &Timeline) -> f32 {
    let (width, height) = size(timeline, PREVIEW_SIDE);
    let side = |side: u32| u16::try_from(side).map_or(1.0, f32::from);
    side(width) / side(height)
}

/// Largest centred rectangle with the shape of the timeline inside `area`.
fn fit(area: Rect, timeline: &Timeline) -> Rect {
    let shape = shape(timeline);
    let width = area.width().min(area.height() * shape);
    Rect::from_center_size(area.center(), vec2(width, width / shape))
}

/// Smallest centred rectangle with the shape of the timeline that covers `area`.
fn cover(area: Rect, timeline: &Timeline) -> Rect {
    let shape = shape(timeline);
    let width = area.width().max(area.height() * shape);
    Rect::from_center_size(area.center(), vec2(width, width / shape))
}
