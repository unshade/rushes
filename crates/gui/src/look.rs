//! Colour settings of the selected shot.

use eframe::egui::{Align, Button, ComboBox, Label, Sense, Slider, Ui, WidgetInfo, vec2};
use rushes_domain::{Look, LutId, Shot, ShotId, Timeline};
use rushes_engine::{Edit, LookChange, LutChoice};

use crate::{
    theme::title,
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
        ui.label(title("Look", 13.0));
        self.lut_menu(ui, id, look, actions);
        if look.lut.is_some() {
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
        for (label, value, (from, to), make) in settings(look) {
            if let Some(value) = setting(ui, id, label, value, from, to) {
                actions.push(change(make(value)));
            }
        }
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

    fn lut_menu(&self, ui: &mut Ui, id: &ShotId, look: &Look, actions: &mut Vec<Action>) {
        let current = look.lut.as_ref().map(|lut| lut.0.as_str());
        let in_project = self.project().data().luts.keys().map(|lut| &lut.0);
        let mut names: Vec<&String> = in_project.chain(&self.installed).collect();
        names.sort_unstable();
        names.dedup();
        ComboBox::from_id_salt("lut")
            .width(ui.available_width())
            .truncate()
            .selected_text(current.unwrap_or("No LUT"))
            .show_ui(ui, |ui| {
                if ui.selectable_label(current.is_none(), "No LUT").clicked() {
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

/// Label, value, limits and change of each setting.
fn settings(look: &Look) -> Vec<(&'static str, i32, (i32, i32), Change)> {
    let mut settings: Vec<(_, _, _, Change)> = Vec::new();
    if matches!(look.lut, Some(LutId(_))) {
        settings.push((
            "LUT strength",
            i32::from(look.lut_strength),
            (0, 100),
            |value| LookChange {
                lut_strength: u8::try_from(value).ok(),
                ..LookChange::default()
            },
        ));
    }
    settings.push(("Fantasy", i32::from(look.fantasy), (0, 100), |value| {
        LookChange {
            fantasy: u8::try_from(value).ok(),
            ..LookChange::default()
        }
    }));
    settings.push(
        ("Exposure", i32::from(look.exposure), (-300, 300), |value| {
            LookChange {
                exposure: i16::try_from(value).ok(),
                ..LookChange::default()
            }
        }),
    );
    settings.push(("Shadows", i32::from(look.shadows), (0, 100), |value| {
        LookChange {
            shadows: u8::try_from(value).ok(),
            ..LookChange::default()
        }
    }));
    settings.push((
        "Temperature",
        i32::from(look.temperature),
        (-100, 100),
        |value| LookChange {
            temperature: i8::try_from(value).ok(),
            ..LookChange::default()
        },
    ));
    settings.push((
        "Saturation",
        i32::from(look.saturation),
        (0, 200),
        |value| LookChange {
            saturation: u8::try_from(value).ok(),
            ..LookChange::default()
        },
    ));
    settings
}

/// Draws a slider. Returns the new value once it is released, so that a drag is a single edit.
fn setting(ui: &mut Ui, shot: &ShotId, label: &str, value: i32, from: i32, to: i32) -> Option<i32> {
    ui.horizontal(|ui| {
        let (area, _) = ui.allocate_exact_size(vec2(80.0, 20.0), Sense::hover());
        ui.put(area, Label::new(label).halign(Align::Min));
        ui.spacing_mut().slider_width = 80.0;
        let id = ui.scope_id().with((&shot.0, label));
        let mut shown = ui.data(|data| data.get_temp(id)).unwrap_or(value);
        let slider = ui.add(Slider::new(&mut shown, from..=to).smart_aim(false));
        slider.widget_info(|| WidgetInfo::slider(true, f64::from(shown), label));
        if slider.dragged() {
            ui.data_mut(|data| data.insert_temp(id, shown));
            return None;
        }
        ui.data_mut(|data| data.remove::<i32>(id));
        (shown != value).then_some(shown)
    })
    .inner
}
