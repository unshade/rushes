//! Look of the window: glass cards, round buttons, white text on a blurred light.

use std::sync::Arc;

use eframe::egui::{
    self, Button, Color32, Context, CornerRadius, FontData, FontDefinitions, FontFamily, FontId,
    Margin, Painter, Rect, Response, RichText, Role, Sense, Shape, Stroke, StrokeKind, TextStyle,
    Theme, Ui, UiBuilder, WidgetInfo, pos2, vec2,
};

pub(crate) const TEXT: Color32 = Color32::from_rgb(245, 246, 248);
pub(crate) const WEAK: Color32 = Color32::from_rgba_premultiplied(158, 158, 158, 158);
pub(crate) const ALERT: Color32 = Color32::from_rgb(255, 138, 120);
const CARD: Color32 = Color32::from_rgba_premultiplied(9, 10, 13, 112);
const EDGE: Color32 = Color32::from_rgba_premultiplied(30, 30, 30, 30);
const PILL: Color32 = Color32::from_rgba_premultiplied(34, 34, 34, 34);
const PILL_HOVERED: Color32 = Color32::from_rgba_premultiplied(56, 56, 56, 56);
const PILL_PRESSED: Color32 = Color32::from_rgba_premultiplied(80, 80, 80, 80);
const DARK: Color32 = Color32::from_rgb(18, 19, 23);

const SEMIBOLD: &str = "semibold";
pub(crate) const RADIUS: CornerRadius = CornerRadius::same(18);

pub(crate) fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(SEMIBOLD.into()))
}

pub(crate) fn title(text: &str, size: f32) -> RichText {
    RichText::new(text).font(semibold(size)).color(TEXT)
}

/// Installs the fonts, colours and shapes.
pub(crate) fn install(context: &Context) {
    let mut fonts = FontDefinitions::default();
    let fallback = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    for (name, family, bytes) in [
        (
            "Inter Medium",
            FontFamily::Proportional,
            include_bytes!("../fonts/Inter-Medium.ttf").as_slice(),
        ),
        (
            "Inter SemiBold",
            FontFamily::Name(SEMIBOLD.into()),
            include_bytes!("../fonts/Inter-SemiBold.ttf").as_slice(),
        ),
    ] {
        fonts
            .font_data
            .insert(name.to_owned(), Arc::new(FontData::from_static(bytes)));
        let mut order = vec![name.to_owned()];
        order.extend(fallback.iter().cloned());
        fonts.families.insert(family, order);
    }
    context.set_fonts(fonts);
    context.set_theme(Theme::Dark);
    context.all_styles_mut(|style| {
        for (kind, size) in [
            (TextStyle::Body, 13.0),
            (TextStyle::Button, 13.0),
            (TextStyle::Small, 11.0),
            (TextStyle::Heading, 20.0),
        ] {
            style
                .text_styles
                .insert(kind, FontId::new(size, FontFamily::Proportional));
        }
        style.spacing.item_spacing = vec2(8.0, 6.0);
        style.spacing.button_padding = vec2(12.0, 6.0);
        style.visuals.override_text_color = None;
        style.visuals.weak_text_color = Some(WEAK);
        style.visuals.panel_fill = Color32::TRANSPARENT;
        style.visuals.window_fill = Color32::from_rgba_unmultiplied(30, 32, 38, 245);
        style.visuals.window_stroke = Stroke::new(1.0, EDGE);
        style.visuals.window_corner_radius = RADIUS;
        style.visuals.selection.bg_fill = Color32::WHITE;
        style.visuals.selection.stroke = Stroke::new(1.0, DARK);
        let widgets = &mut style.visuals.widgets;
        for (look, fill) in [
            (&mut widgets.noninteractive, Color32::TRANSPARENT),
            (&mut widgets.inactive, PILL),
            (&mut widgets.hovered, PILL_HOVERED),
            (&mut widgets.active, PILL_PRESSED),
            (&mut widgets.open, PILL_HOVERED),
        ] {
            look.bg_fill = fill;
            look.weak_bg_fill = fill;
            look.bg_stroke = Stroke::NONE;
            look.fg_stroke = Stroke::new(1.0, TEXT);
            look.corner_radius = CornerRadius::same(255);
            look.expansion = 0.0;
        }
    });
}

/// Draws a glass card and puts `contents` inside it.
pub(crate) fn card<R>(
    ui: &mut Ui,
    area: Rect,
    margin: i8,
    contents: impl FnOnce(&mut Ui) -> R,
) -> R {
    ui.painter().rect(
        area,
        RADIUS,
        CARD,
        Stroke::new(1.0, EDGE),
        StrokeKind::Inside,
    );
    let inside = area - Margin::same(margin);
    ui.scope_builder(UiBuilder::new().max_rect(inside), |ui| {
        ui.shrink_clip_rect(area);
        contents(ui)
    })
    .inner
}

/// White button for the main action.
pub(crate) fn primary(text: &str) -> Button<'_> {
    Button::new(RichText::new(text).font(semibold(13.0)).color(DARK)).fill(Color32::WHITE)
}

/// Draws a texture with round corners, filling `area` and cropping what does not fit.
pub(crate) fn picture(
    painter: &Painter,
    texture: &egui::TextureHandle,
    area: Rect,
    corners: CornerRadius,
) {
    let [width, height] = texture.resolution_vec2().into();
    let (shape, frame) = (width / height.max(1.0), area.aspect_ratio());
    // Part of the texture that has the shape of `area`.
    let part = if shape > frame {
        vec2(frame / shape, 1.0)
    } else {
        vec2(1.0, shape / frame)
    };
    let part = Rect::from_center_size(pos2(0.5, 0.5), part);
    painter.add(
        egui::epaint::RectShape::filled(area, corners, Color32::WHITE)
            .with_texture(texture.id(), part),
    );
}

/// Pictures drawn on round buttons.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Icon {
    Play,
    Pause,
    Previous,
    Next,
}

/// A round button with a drawn icon. `label` is read by screen readers and shown as a hint.
pub(crate) fn icon_button(ui: &mut Ui, icon: Icon, label: &str, size: f32, main: bool) -> Response {
    let (area, response) = ui.allocate_exact_size(vec2(size, size), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), label));
    let radius = size / 2.0;
    let (disc, ink) = if main {
        let grown = if response.hovered() { 1.5 } else { 0.0 };
        ui.painter()
            .circle_filled(area.center(), radius + grown, Color32::WHITE);
        (radius * 0.62, DARK)
    } else {
        if response.hovered() {
            ui.painter()
                .circle_filled(area.center(), radius, PILL_HOVERED);
        }
        (radius * 0.72, TEXT)
    };
    draw(ui.painter(), icon, area.center(), disc, ink);
    response.on_hover_text(label)
}

fn draw(painter: &Painter, icon: Icon, center: egui::Pos2, size: f32, ink: Color32) {
    let triangle = |left: f32, right: f32| {
        let points = vec![
            center + vec2(left * size, -0.75 * size),
            center + vec2(right * size, 0.0),
            center + vec2(left * size, 0.75 * size),
        ];
        painter.add(Shape::convex_polygon(points, ink, Stroke::NONE));
    };
    let bar = |x: f32| {
        let bar =
            Rect::from_center_size(center + vec2(x * size, 0.0), vec2(0.30 * size, 1.4 * size));
        painter.rect_filled(bar, CornerRadius::same(2), ink);
    };
    match icon {
        Icon::Play => triangle(-0.45, 0.8),
        Icon::Pause => {
            bar(-0.36);
            bar(0.36);
        }
        Icon::Previous => {
            triangle(0.6, -0.4);
            bar(-0.55);
        }
        Icon::Next => {
            triangle(-0.6, 0.4);
            bar(0.55);
        }
    }
}
