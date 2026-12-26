//! The blurred light behind the panels. It takes the colours of the picture on screen.

use eframe::egui::{Color32, ColorImage, Context, Rect, TextureHandle, TextureOptions, Ui, pos2};

const WIDTH: usize = 32;
const HEIGHT: usize = 20;
/// Dark grey blue, before any picture is known.
const NIGHT: [f32; 3] = [0.10, 0.11, 0.14];
/// Share of the remaining change made on each redraw.
const SPEED: f32 = 0.06;

type Colour = [f32; 3];

/// Very small and very blurred version of a picture.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Light(Vec<Colour>);

impl Light {
    /// Colours of a picture, each part from 0 to 1.
    pub(crate) fn of(image: &ColorImage) -> Self {
        let [width, height] = image.resolution();
        let sample = |x: usize, y: usize| {
            let source = |at: usize, count: usize, length: usize| {
                at.saturating_mul(length).checked_div(count).unwrap_or(0)
            };
            let row = source(y, HEIGHT, height).saturating_mul(width);
            let index = row.saturating_add(source(x, WIDTH, width));
            image.pixels().get(index).map_or(NIGHT, |pixel| {
                [pixel.r(), pixel.g(), pixel.b()].map(|part| f32::from(part) / 255.0)
            })
        };
        let colours = (0..HEIGHT)
            .flat_map(|y| (0..WIDTH).map(move |x| (x, y)))
            .map(|(x, y)| sample(x, y))
            .collect();
        (0..3).fold(Self(colours), |light, _| light.blurred())
    }

    fn at(&self, x: usize, y: usize) -> Colour {
        let row = y.min(HEIGHT.saturating_sub(1)).saturating_mul(WIDTH);
        let index = row.saturating_add(x.min(WIDTH.saturating_sub(1)));
        self.0.get(index).copied().unwrap_or(NIGHT)
    }

    /// Averages each colour with its neighbours up to three steps away, across then down.
    fn blurred(&self) -> Self {
        let pass = |light: &Self, across: bool| {
            let colours = (0..HEIGHT).flat_map(|y| (0..WIDTH).map(move |x| (x, y)));
            Self(
                colours
                    .map(|(x, y)| {
                        let sum = (0..7).fold([0.0; 3], |sum, step: usize| {
                            let moved = |at: usize| at.saturating_add(step).saturating_sub(3);
                            let near = if across {
                                light.at(moved(x), y)
                            } else {
                                light.at(x, moved(y))
                            };
                            mix(sum, near, |sum, near| sum + near)
                        });
                        sum.map(|part| part / 7.0)
                    })
                    .collect(),
            )
        };
        pass(&pass(self, true), false)
    }
}

fn mix(a: Colour, b: Colour, with: impl Fn(f32, f32) -> f32) -> Colour {
    let ([ar, ag, ab], [br, bg, bb]) = (a, b);
    [with(ar, br), with(ag, bg), with(ab, bb)]
}

/// Background of the window, moving slowly from one light to the next.
pub(crate) struct Backdrop {
    shown: Light,
    target: Light,
    texture: Option<TextureHandle>,
}

impl Backdrop {
    pub(crate) fn new() -> Self {
        let night = Light(vec![NIGHT; WIDTH.saturating_mul(HEIGHT)]);
        Self {
            shown: night.clone(),
            target: night,
            texture: None,
        }
    }

    pub(crate) fn follow(&mut self, light: &Light) {
        if self.target != *light {
            self.target = light.clone();
        }
    }

    /// Paints the light over `area`, darkened so that white text stays readable.
    pub(crate) fn show(&mut self, ui: &Ui, area: Rect) {
        let moved = self.advance();
        if moved || self.texture.is_none() {
            self.upload(ui.ctx());
        }
        if moved {
            ui.ctx().request_repaint();
        }
        if let Some(texture) = &self.texture {
            let whole = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            ui.painter()
                .image(texture.id(), area, whole, Color32::WHITE);
        }
    }

    /// Moves towards the target. Returns `false` once it is reached.
    fn advance(&mut self) -> bool {
        let mut moved = false;
        for (shown, target) in self.shown.0.iter_mut().zip(&self.target.0) {
            let far = mix(*shown, *target, |shown, target| (target - shown).abs());
            if far.iter().any(|gap| *gap > 0.004) {
                *shown = mix(*shown, *target, |shown, target| {
                    shown + (target - shown) * SPEED
                });
                moved = true;
            }
        }
        moved
    }

    fn upload(&mut self, context: &Context) {
        let pixels = self
            .shown
            .0
            .iter()
            .map(|colour| {
                // Lifted a little, so that dark pictures still give some glow.
                let [red, green, blue] = colour.map(|part| byte(0.05 + part * 0.62));
                Color32::from_rgb(red, green, blue)
            })
            .collect();
        let image = ColorImage::new([WIDTH, HEIGHT], pixels);
        match &mut self.texture {
            Some(texture) => texture.set(image, TextureOptions::LINEAR),
            None => {
                self.texture =
                    Some(context.load_texture("backdrop", image, TextureOptions::LINEAR));
            }
        }
    }
}

fn byte(part: f32) -> u8 {
    #[allow(
        clippy::as_conversions,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "the value is clamped to 0..=255, and `as` turns NaN into 0"
    )]
    let byte = (part * 255.0).round().clamp(0.0, 255.0) as u8;
    byte
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn light_takes_the_colours_of_the_picture() {
        let red = ColorImage::filled([64, 36], Color32::from_rgb(255, 0, 0));

        let light = Light::of(&red);

        assert_eq!(light.0.len(), WIDTH * HEIGHT);
        for [r, g, b] in light.0 {
            assert!(r > 0.99 && g < 0.01 && b < 0.01);
        }
    }

    #[test]
    fn the_backdrop_reaches_its_target_and_then_rests() {
        let mut backdrop = Backdrop::new();
        backdrop.follow(&Light::of(&ColorImage::filled([4, 4], Color32::WHITE)));

        let steps = (0..1000).take_while(|_| backdrop.advance()).count();

        assert!((10..200).contains(&steps), "{steps}");
        assert!(backdrop.shown.0[0][0] > 0.99);
    }
}
