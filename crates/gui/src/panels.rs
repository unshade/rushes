//! Draws the window: clips on the left, picture in the middle, settings on the right, player below.

use eframe::egui::{
    Align, Align2, Button, Color32, Context, CornerRadius, FontId, Id, Label, Layout, Modal, Rect,
    Role, ScrollArea, Sense, Spinner, Stroke, StrokeKind, Ui, UiBuilder, ViewportCommand,
    WidgetInfo, pos2, vec2,
};
use rushes_domain::{Clip, Media, Shot, Timeline};
use rushes_engine::Edit;

use crate::{
    player::PlayerStatus,
    theme::{self, ALERT, Icon, RADIUS, TEXT, WEAK, card, icon_button, picture, primary, title},
    timeline::{frame_at, position},
    view::{Action, EditorView, Tab, time},
};

const GAP: f32 = 12.0;
const SIDE: f32 = 256.0;
const PLAYER: f32 = 208.0;
const HEADER: f32 = 66.0;
/// Room for the window buttons, which macOS draws over the content.
const TOP: f32 = if cfg!(target_os = "macos") {
    34.0
} else {
    14.0
};

/// A clip with everything it refers to.
struct Selected<'a> {
    index: usize,
    timeline: &'a Timeline,
    clip: &'a Clip,
    shot: &'a Shot,
    media: &'a Media,
}

impl EditorView {
    pub(crate) fn draw(&mut self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let window = ui.max_rect();
        self.backdrop.show(ui, window);
        title_bar(ui, window);

        let area = Rect::from_min_max(
            pos2(window.left() + 14.0, window.top() + TOP),
            window.max - vec2(14.0, 14.0),
        );
        let (upper, player) = area.split_top_bottom_at_y(area.bottom() - PLAYER);
        let upper = upper.with_max_y(upper.bottom() - GAP);
        let left = upper.with_max_x(upper.left() + SIDE);
        let right = upper.with_min_x(upper.right() - SIDE);
        let (header, clips) = left.split_top_bottom_at_y(left.top() + HEADER);
        let center =
            Rect::from_x_y_ranges(left.right() + GAP..=right.left() - GAP, upper.y_range());

        card(ui, header, 14, |ui| self.header(ui));
        card(ui, clips.with_min_y(clips.top() + GAP), 12, |ui| {
            self.clip_list(ui, actions);
        });
        self.picture(ui, center);
        card(ui, right, 16, |ui| self.settings(ui, actions));
        card(ui, player, 16, |ui| self.player(ui, actions));
        if self.confirm_close {
            confirm_close(ui.ctx(), actions);
        }
    }

    fn header(&self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing.y = 3.0;
        ui.add(Label::new(title(&self.title, 14.0)).truncate());
        ui.weak(if self.is_modified() {
            "Not saved"
        } else {
            "Saved"
        });
    }

    fn clip_list(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        ui.horizontal(|ui| {
            for id in self.project().data().timelines.keys() {
                let shown = *id == self.timeline;
                let button = if shown {
                    primary(&id.0)
                } else {
                    Button::new(&id.0)
                };
                if ui.add(button).clicked() && !shown {
                    actions.push(Action::ShowTimeline(id.clone()));
                }
            }
        });
        ui.add_space(6.0);
        let Some(timeline) = self.current() else {
            ui.weak("This project has no timeline.");
            return;
        };
        let playing = timeline.clip_at(self.playhead).map(|(index, _)| index);
        ScrollArea::vertical()
            .id_salt("clips")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                for (index, (start, clip)) in timeline.placed_clips().enumerate() {
                    if self.clip_row(ui, timeline, index, clip, playing == Some(index)) {
                        actions.push(Action::Select(index));
                        actions.push(Action::Seek(start));
                    }
                }
            });
    }

    /// Draws one line of the list. Returns whether it was clicked.
    fn clip_row(
        &self,
        ui: &mut Ui,
        timeline: &Timeline,
        index: usize,
        clip: &Clip,
        is_playing: bool,
    ) -> bool {
        let (area, response) =
            ui.allocate_exact_size(vec2(ui.available_width(), 52.0), Sense::click());
        let selected = self.selected == Some(index);
        response.widget_info(|| {
            WidgetInfo::selected(Role::Button, true, selected, clip.shot.0.as_str())
        });
        let fill = match (selected, response.hovered()) {
            (true, _) => Color32::from_white_alpha(38),
            (false, true) => Color32::from_white_alpha(16),
            (false, false) => Color32::TRANSPARENT,
        };
        let painter = ui.painter();
        painter.rect_filled(area, CornerRadius::same(12), fill);
        let square = Rect::from_min_size(area.min + vec2(6.0, 6.0), vec2(40.0, 40.0));
        self.thumbnail(ui, timeline, index, square, CornerRadius::same(8));
        let ink = if is_playing {
            Color32::WHITE
        } else {
            TEXT.gamma_multiply(0.86)
        };
        let text = pos2(square.right() + 10.0, area.center().y);
        painter.text(
            text - vec2(0.0, 9.0),
            Align2::LEFT_CENTER,
            &clip.shot.0,
            theme::semibold(13.0),
            ink,
        );
        painter.text(
            text + vec2(0.0, 9.0),
            Align2::LEFT_CENTER,
            time(timeline.rate, clip.frames),
            FontId::proportional(11.0),
            WEAK,
        );
        if is_playing {
            painter.circle_filled(pos2(area.right() - 12.0, area.center().y), 3.0, TEXT);
        }
        response.clicked()
    }

    fn thumbnail(
        &self,
        ui: &Ui,
        timeline: &Timeline,
        index: usize,
        area: Rect,
        corners: CornerRadius,
    ) {
        ui.painter()
            .rect_filled(area, corners, Color32::from_white_alpha(14));
        if let Some((key, _)) = self.thumbnail_key(timeline, index)
            && let Some(Ok(still)) = self.stills.get(&key)
        {
            picture(ui.painter(), &still.texture, area, corners);
        }
    }

    fn picture(&self, ui: &mut Ui, area: Rect) {
        let Some(timeline) = self.current() else {
            return;
        };
        let (width, height) = timeline.size_within(960);
        let side = |side: u32| u16::try_from(side).map_or(1.0, f32::from);
        let shape = side(width) / side(height);
        let width = area.width().min(area.height() * shape);
        let screen = Rect::from_center_size(area.center(), vec2(width, width / shape));

        let painter = ui.painter();
        painter.rect_filled(screen, RADIUS, Color32::from_black_alpha(110));
        if let Some(texture) = &self.last {
            picture(painter, texture, screen, RADIUS);
        } else if timeline.clips.is_empty() {
            painter.text(
                screen.center(),
                Align2::CENTER_CENTER,
                "Empty timeline",
                theme::semibold(15.0),
                WEAK,
            );
        } else {
            let spinner = Rect::from_center_size(screen.center(), vec2(28.0, 28.0));
            ui.put(spinner, Spinner::new().color(TEXT));
        }
        if self.is_waiting() && self.last.is_some() {
            let place = Rect::from_center_size(screen.center(), vec2(36.0, 36.0));
            ui.painter()
                .circle_filled(place.center(), 34.0, Color32::from_black_alpha(140));
            ui.put(place, Spinner::new().size(30.0).color(TEXT));
        }
        ui.painter().rect_stroke(
            screen,
            RADIUS,
            Stroke::new(1.0, Color32::from_white_alpha(26)),
            StrokeKind::Inside,
        );
        let error = self.message.as_ref().map(|text| (text, ALERT));
        let note = self.note.as_ref().map(|text| (text, TEXT));
        if let Some((message, ink)) = error.or(note) {
            let note = Rect::from_center_size(
                pos2(screen.center().x, screen.bottom() - 34.0),
                vec2(area.width().min(460.0), 36.0),
            );
            ui.painter()
                .rect_filled(note, CornerRadius::same(18), Color32::from_black_alpha(200));
            ui.put(note, Label::new(title(message, 13.0).color(ink)).truncate());
        }
    }

    fn selection(&self) -> Option<Selected<'_>> {
        let data = self.project().data();
        let index = self.selected?;
        let timeline = self.current()?;
        let clip = timeline.clips.get(index)?;
        let shot = data.shots.get(&clip.shot)?;
        let media = data.media.get(&shot.media)?;
        Some(Selected {
            index,
            timeline,
            clip,
            shot,
            media,
        })
    }

    fn settings(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let Some(selected) = self.selection() else {
            ui.label(title("Clip", 18.0));
            ui.weak("Choose a clip to change it.");
            return;
        };
        ScrollArea::vertical()
            .id_salt("settings")
            .auto_shrink([false, false])
            .show(ui, |ui| self.clip_settings(ui, &selected, actions));
    }

    fn clip_settings(&self, ui: &mut Ui, selected: &Selected<'_>, actions: &mut Vec<Action>) {
        let Selected {
            index,
            timeline,
            clip,
            shot,
            ..
        } = *selected;
        let (cover, _) = ui.allocate_exact_size(vec2(ui.available_width(), 58.0), Sense::hover());
        self.thumbnail(ui, timeline, index, cover, CornerRadius::same(12));
        ui.add_space(4.0);
        ui.label(title(&clip.shot.0, 18.0));
        ui.horizontal(|ui| {
            for (tab, name) in [(Tab::Cut, "Cut"), (Tab::Look, "Look")] {
                let button = if self.tab == tab {
                    primary(name)
                } else {
                    Button::new(name)
                };
                if ui.add(button).clicked() {
                    actions.push(Action::ShowTab(tab));
                }
            }
        });
        ui.add_space(6.0);
        match self.tab {
            Tab::Cut => self.cut(ui, selected, actions),
            Tab::Look => self.look(ui, timeline, &clip.shot, shot, actions),
        }
    }

    fn cut(&self, ui: &mut Ui, selected: &Selected<'_>, actions: &mut Vec<Action>) {
        let Selected {
            index,
            timeline,
            clip,
            shot,
            media,
        } = *selected;
        ui.weak(format!(
            "Source {}, {} to {}",
            shot.media.0,
            time(media.rate, shot.start),
            time(media.rate, shot.end)
        ));

        ui.add_space(12.0);
        ui.label(title("Start in the source", 13.0));
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.spacing_mut().button_padding.x = 8.0;
            for (label, nanos) in [
                ("-1 s", -1_000_000_000),
                ("-0.1 s", -100_000_000),
                ("+0.1 s", 100_000_000),
                ("+1 s", 1_000_000_000),
            ] {
                if ui.button(label).clicked() {
                    actions.push(Action::Edit(Edit::ShiftShot {
                        id: clip.shot.clone(),
                        nanos,
                    }));
                }
            }
        });
        let users: Vec<&str> = self
            .project()
            .data()
            .timelines
            .iter()
            .filter(|(_, timeline)| timeline.clips.iter().any(|other| other.shot == clip.shot))
            .map(|(id, _)| id.0.as_str())
            .collect();
        ui.weak(format!("Changes: {}", users.join(", ")));

        ui.add_space(12.0);
        ui.label(title("Order", 13.0));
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

    fn player(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let Some(timeline) = self.current() else {
            return;
        };
        let area = ui.max_rect();
        let controls = area.with_max_y(area.top() + 46.0);
        self.now_playing(ui, timeline, controls);
        self.transport(ui, timeline, controls, actions);
        self.history(ui, controls, actions);
        self.strip(
            ui,
            timeline,
            area.with_min_y(controls.bottom() + 10.0),
            actions,
        );
    }

    /// Bottom left: clip on screen and state of the preview.
    fn now_playing(&self, ui: &Ui, timeline: &Timeline, area: Rect) {
        let Some((index, _)) = timeline.clip_at(self.playhead) else {
            return;
        };
        let square = Rect::from_min_size(area.min, vec2(46.0, 46.0));
        self.thumbnail(ui, timeline, index, square, CornerRadius::same(10));
        let name = timeline.clips.get(index).map_or("", |clip| &clip.shot.0);
        let state = match &self.player_status {
            PlayerStatus::Preparing { total: 0, .. } => "Preparing playback".to_owned(),
            PlayerStatus::Preparing { done, total } => {
                format!("Preparing playback, {done} of {total}")
            }
            PlayerStatus::Ready => "Ready to play".to_owned(),
            PlayerStatus::Failed(_) => "Playback unavailable".to_owned(),
        };
        let text = pos2(square.right() + 12.0, square.center().y);
        for (offset, line, font, ink) in [
            (-9.0, name, theme::semibold(14.0), TEXT),
            (10.0, state.as_str(), FontId::proportional(12.0), WEAK),
        ] {
            ui.painter().text(
                text + vec2(0.0, offset),
                Align2::LEFT_CENTER,
                line,
                font,
                ink,
            );
        }
    }

    fn transport(&self, ui: &mut Ui, timeline: &Timeline, area: Rect, actions: &mut Vec<Action>) {
        let place = Rect::from_center_size(area.center(), vec2(150.0, 46.0));
        ui.scope_builder(
            UiBuilder::new()
                .max_rect(place)
                .layout(Layout::left_to_right(Align::Center)),
            |ui| {
                ui.spacing_mut().item_spacing.x = 16.0;
                let starts = || timeline.placed_clips().map(|(start, _)| start);
                // Like a music player: first back to the start of the clip, then to the one before.
                let rewound = self.playhead.saturating_sub(20);
                let previous = starts().take_while(|start| *start < rewound).last();
                let next = starts().find(|start| *start > self.playhead);
                if icon_button(ui, Icon::Previous, "Previous clip", 34.0, false).clicked() {
                    actions.push(Action::Seek(previous.unwrap_or(0)));
                }
                let (icon, label) = if self.wants_play {
                    (Icon::Pause, "Pause")
                } else {
                    (Icon::Play, "Play")
                };
                if icon_button(ui, icon, label, 46.0, true).clicked() {
                    actions.push(Action::TogglePlay);
                }
                if icon_button(ui, Icon::Next, "Next clip", 34.0, false).clicked()
                    && let Some(next) = next
                {
                    actions.push(Action::Seek(next));
                }
            },
        );
    }

    fn history(&self, ui: &mut Ui, area: Rect, actions: &mut Vec<Action>) {
        ui.scope_builder(
            UiBuilder::new()
                .max_rect(area)
                .layout(Layout::right_to_left(Align::Center)),
            |ui| {
                if ui
                    .add_enabled(self.is_modified(), primary("Save"))
                    .clicked()
                {
                    actions.push(Action::Save);
                }
                for (label, enabled, action) in [
                    ("Redo", self.editor.can_redo(), Action::Redo),
                    ("Undo", self.editor.can_undo(), Action::Undo),
                ] {
                    if ui.add_enabled(enabled, Button::new(label)).clicked() {
                        actions.push(action);
                    }
                }
            },
        );
    }

    /// Progress line and pictures of the clips. Dragging anywhere on it moves through the video.
    fn strip(&self, ui: &mut Ui, timeline: &Timeline, area: Rect, actions: &mut Vec<Action>) {
        let total = timeline.frames();
        let line = area.with_max_y(area.top() + 16.0);
        for (at, align, frame) in [
            (line.left_center(), Align2::LEFT_CENTER, self.playhead),
            (line.right_center(), Align2::RIGHT_CENTER, total),
        ] {
            ui.painter().text(
                at,
                align,
                time(timeline.rate, frame),
                FontId::proportional(12.0),
                WEAK,
            );
        }
        let track = line.shrink2(vec2(64.0, 6.0));
        let across = track.x_range();
        let clips = Rect::from_x_y_ranges(across, line.bottom() + 8.0..=area.bottom());

        let response = ui.interact(
            line.with_max_y(clips.bottom())
                .with_min_x(track.left())
                .with_max_x(track.right()),
            Id::unique("strip"),
            Sense::click_and_drag(),
        );
        if let Some(pointer) = response.interact_pointer_pos() {
            let frame = frame_at(pointer.x, total, across);
            actions.push(Action::Seek(frame));
            if response.clicked()
                && let Some((index, _)) = timeline.clip_at(frame)
            {
                actions.push(Action::Select(index));
            }
        }

        let mut starts = timeline.placed_clips().map(|(start, _)| start).skip(1);
        for (index, (start, _)) in timeline.placed_clips().enumerate() {
            let end = starts.next().unwrap_or(total);
            let clip = Rect::from_x_y_ranges(
                position(start, total, across)..=position(end, total, across),
                clips.y_range(),
            )
            .shrink2(vec2(1.5, 0.0));
            self.thumbnail(ui, timeline, index, clip, CornerRadius::same(8));
            if self.selected == Some(index) {
                ui.painter().rect_stroke(
                    clip,
                    CornerRadius::same(8),
                    Stroke::new(2.0, Color32::WHITE),
                    StrokeKind::Inside,
                );
            }
        }

        let painter = ui.painter();
        let x = position(self.playhead, total, across);
        painter.rect_filled(track, CornerRadius::same(2), Color32::from_white_alpha(46));
        painter.rect_filled(track.with_max_x(x), CornerRadius::same(2), Color32::WHITE);
        painter.vline(x, clips.y_range(), Stroke::new(2.0, Color32::WHITE));
        let knob = if response.hovered() || response.dragged() {
            7.0
        } else {
            5.0
        };
        painter.circle_filled(pos2(x, track.center().y), knob, Color32::WHITE);
    }
}

/// On macOS the content covers the title bar, so the window is moved from here.
fn title_bar(ui: &Ui, window: Rect) {
    if cfg!(target_os = "macos") {
        let bar = window.with_max_y(window.top() + TOP);
        let response = ui.interact(bar, Id::unique("title bar"), Sense::click_and_drag());
        if response.drag_started() {
            ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
        }
    }
}

fn confirm_close(context: &Context, actions: &mut Vec<Action>) {
    Modal::new(Id::unique("confirm close")).show(context, |ui| {
        ui.label(title("Save your changes?", 18.0));
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            for (button, action) in [
                (primary("Save and close"), Action::SaveAndClose),
                (
                    Button::new("Close without saving"),
                    Action::CloseWithoutSaving,
                ),
                (Button::new("Cancel"), Action::KeepOpen),
            ] {
                if ui.add(button).clicked() {
                    actions.push(action);
                }
            }
        });
    });
}
