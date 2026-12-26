//! Colour settings of the selected shot.

use std::ops::RangeInclusive;

use eframe::egui::{Align2, Button, ComboBox, FontId, Sense, Slider, Ui, WidgetInfo, vec2};
use rushes_domain::{Look, Media, MediaId, PRESETS, Shot, ShotId, Timeline};
use rushes_engine::{Edit, LookChange, LutChoice};

use crate::{
    theme::{ALERT, TEXT, primary, title},
    view::{Action, EditorView, LutUse},
};

/// Makes the change that gives a setting its new value.
type Change = fn(i32) -> LookChange;

impl EditorView {
    pub(crate) fn look(
        &self,
        ui: &mut Ui,
        timeline: &Timeline,
        id: &ShotId,
        shot: &Shot,
        actions: &mut Vec<Action>,
    ) {
        let look = &shot.look;
        let change = |change| {
            Action::Edit(Edit::ChangeLook {
                id: id.clone(),
                change,
            })
        };
        ui.label(title("Preset", 13.0));
        ui.horizontal(|ui| {
            let current = look.preset();
            for preset in PRESETS {
                let is_current = current == Some(preset);
                let button = if is_current {
                    primary(preset.name)
                } else {
                    Button::new(preset.name)
                };
                if ui.add(button).clicked() && !is_current {
                    actions.push(change(LookChange::from(preset)));
                }
            }
            if current.is_none() {
                ui.weak("Adjusted");
            }
        });
        for setting in settings(look) {
            if let Some(value) = setting.show(ui, id) {
                actions.push(change((setting.change)(value)));
            }
        }

        ui.add_space(6.0);
        ui.label(title("LUT", 13.0));
        self.camera_menu(ui, &shot.media, actions);
        self.style_menu(ui, id, look, actions);
        let chosen = look.lut.as_ref().map(|lut| lut.0.as_str());
        let media = self.project().data().media.get(&shot.media);
        if chosen.is_some() && chosen == media.and_then(Media::lut_name) {
            ui.colored_label(
                ALERT,
                "This is the camera's LUT, already applied. Choose another one to add a style.",
            );
        }
        if look.lut.is_some() {
            let strength = Setting {
                label: "Strength",
                hint: "How much of the LUT is mixed in",
                value: i32::from(look.lut_strength),
                limits: 0..=100,
                change: |value| LookChange {
                    lut_strength: u8::try_from(value).ok(),
                    ..LookChange::default()
                },
            };
            if let Some(value) = strength.show(ui, id) {
                actions.push(change((strength.change)(value)));
            }
            let mut on_log = look.lut_on_log;
            let explanation = "For LUTs that expect the flat colours of the camera (log). \
                               It then replaces the camera LUT.";
            if ui
                .checkbox(&mut on_log, "Made for log footage")
                .on_hover_text(explanation)
                .changed()
            {
                actions.push(change(LookChange {
                    lut_on_log: Some(on_log),
                    ..LookChange::default()
                }));
            }
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let others: Vec<_> = self.shots_with_another_look(timeline, id, look);
            let all = ui.add_enabled(!others.is_empty(), Button::new("Copy to all clips"));
            if all.clicked() {
                let edit = |id| Edit::ChangeLook {
                    id,
                    change: LookChange::from(look),
                };
                actions.push(Action::EditAll(others.into_iter().map(edit).collect()));
            }
            let reset = ui.add_enabled(*look != Look::default(), Button::new("Reset"));
            if reset.clicked() {
                actions.push(change(LookChange::from(&Look::default())));
            }
        });
    }

    /// Menu of the table that converts the colours of a source video.
    fn camera_menu(&self, ui: &mut Ui, id: &MediaId, actions: &mut Vec<Action>) {
        let all = &self.project().data().media;
        let Some(media) = all.get(id) else {
            return;
        };
        let hint = "Turns the flat colours of a camera filming in log into normal ones. \
                    Choose None for footage that already looks normal. \
                    It applies to every clip taken from the same video file.";
        let set = |media: &MediaId, lut| Edit::SetCameraLut {
            media: media.clone(),
            lut,
        };
        match self.lut_menu(ui, "Camera", hint, media.lut_name()) {
            Some(Choice::Nothing) => actions.push(Action::Edit(set(id, None))),
            Some(Choice::Use(name)) => {
                actions.push(Action::UseLut(LutUse::Camera(id.clone()), name));
            }
            Some(Choice::Install) => actions.push(Action::ChooseLut(LutUse::Camera(id.clone()))),
            None => {}
        }
        let others: Vec<_> = all
            .iter()
            .filter(|(_, other)| other.lut != media.lut)
            .map(|(other, _)| set(other, media.lut.clone()))
            .collect();
        if !others.is_empty()
            && ui
                .button("Use for all videos")
                .on_hover_text("For when everything was filmed with the same camera")
                .clicked()
        {
            actions.push(Action::EditAll(others));
        }
    }

    /// Menu of the table that gives a shot its style.
    fn style_menu(&self, ui: &mut Ui, id: &ShotId, look: &Look, actions: &mut Vec<Action>) {
        let current = look.lut.as_ref().map(|lut| lut.0.as_str());
        match self.lut_menu(ui, "Style", "A mood added to this clip", current) {
            Some(Choice::Nothing) => actions.push(Action::Edit(Edit::ChangeLook {
                id: id.clone(),
                change: LookChange {
                    lut: Some(LutChoice::Nothing),
                    ..LookChange::default()
                },
            })),
            Some(Choice::Use(name)) => {
                actions.push(Action::UseLut(LutUse::Style(id.clone()), name));
            }
            Some(Choice::Install) => actions.push(Action::ChooseLut(LutUse::Style(id.clone()))),
            None => {}
        }
    }

    /// Draws a menu of the available tables. Returns what the user has just chosen.
    fn lut_menu(
        &self,
        ui: &mut Ui,
        label: &str,
        hint: &str,
        current: Option<&str>,
    ) -> Option<Choice> {
        let in_project = self.project().data().luts.keys().map(|lut| lut.0.as_str());
        let installed = self.installed.iter().map(String::as_str);
        let mut names: Vec<&str> = in_project.chain(installed).chain(current).collect();
        names.sort_unstable();
        names.dedup();
        let mut choice = None;
        ui.horizontal(|ui| {
            setting_name(ui, label, 28.0);
            let menu = ComboBox::from_id_salt(label)
                .width(ui.available_width())
                .truncate()
                .selected_text(current.unwrap_or("None"))
                .show_ui(ui, |ui| {
                    if ui.selectable_label(current.is_none(), "None").clicked() && current.is_some()
                    {
                        choice = Some(Choice::Nothing);
                    }
                    for name in names {
                        let is_current = current == Some(name);
                        if ui.selectable_label(is_current, name).clicked() && !is_current {
                            choice = Some(Choice::Use(name.to_owned()));
                        }
                    }
                    ui.separator();
                    if ui.selectable_label(false, "Install a LUT...").clicked() {
                        choice = Some(Choice::Install);
                    }
                });
            menu.response
                .on_hover_text(format!("{}\n\n{hint}", current.unwrap_or("None")));
        });
        choice
    }

    fn shots_with_another_look(
        &self,
        timeline: &Timeline,
        id: &ShotId,
        look: &Look,
    ) -> Vec<ShotId> {
        let shots = &self.project().data().shots;
        let mut others: Vec<_> = timeline
            .clips
            .iter()
            .map(|clip| &clip.shot)
            .filter(|other| *other != id)
            .filter(|other| shots.get(other).is_some_and(|shot| shot.look != *look))
            .cloned()
            .collect();
        others.sort_unstable();
        others.dedup();
        others
    }
}

/// What the user chose in a menu of tables.
enum Choice {
    Nothing,
    Use(String),
    Install,
}

/// First column of a line: every setting starts with it, so that they are aligned.
fn setting_name(ui: &mut Ui, name: &str, height: f32) {
    let (area, _) = ui.allocate_exact_size(vec2(78.0, height), Sense::hover());
    ui.painter().text(
        area.left_center(),
        Align2::LEFT_CENTER,
        name,
        FontId::proportional(13.0),
        TEXT,
    );
}

/// A setting shown as a slider.
struct Setting {
    label: &'static str,
    hint: &'static str,
    value: i32,
    limits: RangeInclusive<i32>,
    change: Change,
}

fn settings(look: &Look) -> [Setting; 8] {
    [
        Setting {
            label: "Exposure",
            hint: "Brightness, in hundredths of a stop",
            value: i32::from(look.exposure),
            limits: -300..=300,
            change: |value| LookChange {
                exposure: i16::try_from(value).ok(),
                ..LookChange::default()
            },
        },
        Setting {
            label: "Shadows",
            hint: "Brightens the dark areas only",
            value: i32::from(look.shadows),
            limits: 0..=100,
            change: |value| LookChange {
                shadows: u8::try_from(value).ok(),
                ..LookChange::default()
            },
        },
        Setting {
            label: "Temperature",
            hint: "Colder or warmer",
            value: i32::from(look.temperature),
            limits: -100..=100,
            change: |value| LookChange {
                temperature: i8::try_from(value).ok(),
                ..LookChange::default()
            },
        },
        Setting {
            label: "Contrast",
            hint: "Difference between dark and bright",
            value: i32::from(look.contrast),
            limits: -100..=100,
            change: |value| LookChange {
                contrast: i8::try_from(value).ok(),
                ..LookChange::default()
            },
        },
        Setting {
            label: "Saturation",
            hint: "Strength of all colours",
            value: i32::from(look.saturation),
            limits: 0..=200,
            change: |value| LookChange {
                saturation: u8::try_from(value).ok(),
                ..LookChange::default()
            },
        },
        Setting {
            label: "Vibrance",
            hint: "Strength of the pale colours only",
            value: i32::from(look.vibrance),
            limits: 0..=100,
            change: |value| LookChange {
                vibrance: u8::try_from(value).ok(),
                ..LookChange::default()
            },
        },
        Setting {
            label: "Split tone",
            hint: "Blue shadows and warm highlights",
            value: i32::from(look.split_tone),
            limits: 0..=100,
            change: |value| LookChange {
                split_tone: u8::try_from(value).ok(),
                ..LookChange::default()
            },
        },
        Setting {
            label: "Glow",
            hint: "Soft light around the bright areas",
            value: i32::from(look.glow),
            limits: 0..=100,
            change: |value| LookChange {
                glow: u8::try_from(value).ok(),
                ..LookChange::default()
            },
        },
    ]
}

impl Setting {
    /// Draws the slider. Returns the new value once it is released, so that a drag is one edit.
    fn show(&self, ui: &mut Ui, shot: &ShotId) -> Option<i32> {
        ui.horizontal(|ui| {
            setting_name(ui, self.label, 20.0);
            let spacing = ui.spacing_mut();
            spacing.button_padding = vec2(4.0, 1.0);
            spacing.interact_size = vec2(40.0, 20.0);
            spacing.slider_width = 86.0;
            let id = ui.scope_id().with((&shot.0, self.label));
            let mut shown = ui.data(|data| data.get_temp(id)).unwrap_or(self.value);
            let slider = ui
                .add(Slider::new(&mut shown, self.limits.clone()).smart_aim(false))
                .on_hover_text(self.hint);
            slider.widget_info(|| WidgetInfo::slider(true, f64::from(shown), self.label));
            if slider.dragged() {
                ui.data_mut(|data| data.insert_temp(id, shown));
                return None;
            }
            ui.data_mut(|data| data.remove::<i32>(id));
            (shown != self.value).then_some(shown)
        })
        .inner
    }
}
