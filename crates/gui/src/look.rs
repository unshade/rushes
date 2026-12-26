//! Colour settings of the selected shot.

use std::ops::RangeInclusive;

use eframe::egui::{
    Align2, Button, ComboBox, FontId, Label, RichText, Sense, Slider, Ui, WidgetInfo, vec2,
};
use rushes_domain::{Look, PRESETS, Shot, ShotId, Timeline};
use rushes_engine::{Edit, LookChange, LutChoice};

use crate::{
    theme::{ALERT, TEXT, primary, title},
    view::{Action, EditorView},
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
        let camera = self.camera_lut(shot);
        if let Some(camera) = camera {
            ui.add(Label::new(RichText::new(format!("Camera: {camera}")).weak()).truncate())
                .on_hover_text(format!(
                    "{camera}\n\nAlways applied: it turns the flat colours of the camera into \
                     normal ones. The menu below adds a style."
                ));
        }
        self.lut_menu(ui, id, look, actions);
        let chosen = look.lut.as_ref().map(|lut| lut.0.as_str());
        if chosen.is_some() && chosen == camera {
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
                               It then replaces the camera's own LUT.";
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

    /// Name of the table that converts the colours of the camera.
    fn camera_lut(&self, shot: &Shot) -> Option<&str> {
        let media = self.project().data().media.get(&shot.media)?;
        media.lut.as_ref()?.file_stem()?.to_str()
    }

    fn lut_menu(&self, ui: &mut Ui, id: &ShotId, look: &Look, actions: &mut Vec<Action>) {
        let current = look.lut.as_ref().map(|lut| lut.0.as_str());
        let in_project = self.project().data().luts.keys().map(|lut| &lut.0);
        let mut names: Vec<&String> = in_project.chain(&self.installed).collect();
        names.sort_unstable();
        names.dedup();
        ComboBox::from_id_salt("lut")
            .width(ui.available_width())
            .truncate()
            .selected_text(current.unwrap_or("No style LUT"))
            .show_ui(ui, |ui| {
                if ui
                    .selectable_label(current.is_none(), "No style LUT")
                    .clicked()
                {
                    actions.push(Action::Edit(Edit::ChangeLook {
                        id: id.clone(),
                        change: LookChange {
                            lut: Some(LutChoice::Nothing),
                            ..LookChange::default()
                        },
                    }));
                }
                for name in names {
                    let is_current = current == Some(name);
                    if ui.selectable_label(is_current, name).clicked() && !is_current {
                        actions.push(Action::UseLut(id.clone(), name.clone()));
                    }
                }
                ui.separator();
                if ui.selectable_label(false, "Install a LUT...").clicked() {
                    actions.push(Action::ChooseLut(id.clone()));
                }
            });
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
            // Same columns on every line: name, slider, value.
            let (name, _) = ui.allocate_exact_size(vec2(78.0, 20.0), Sense::hover());
            ui.painter().text(
                name.left_center(),
                Align2::LEFT_CENTER,
                self.label,
                FontId::proportional(13.0),
                TEXT,
            );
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
