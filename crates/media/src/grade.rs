//! Turns the colours chosen for a shot into FFmpeg filters.
//!
//! Everything that depends on one pixel alone is computed here and given to FFmpeg as tables. Only
//! the glow, which spreads light around, needs other filters.

use std::path::Path;

use rushes_domain::{Grade, Look};

use crate::{
    RenderError,
    cube::{Colour, Cube, combine},
};

/// Steps of the main table. A usual camera table has 33, all of which are among these.
const FINE: u16 = 65;
/// Steps of the tables of the glow, which are smoother.
const COARSE: u16 = 33;
/// The glow is blurred on a copy whose longest side is about this many pixels.
const BLUR_SIDE: u32 = 240;

/// Writes the tables of `grade` in `folder`, where FFmpeg must run, and returns the filters.
///
/// The filters take and give pictures of `size`. There are none if the colours do not change.
pub(crate) fn filters(
    grade: &Grade,
    base: &Path,
    folder: &Path,
    size: (u32, u32),
) -> Result<Option<String>, RenderError> {
    let look = &grade.look;
    let read = |path: &Option<_>| match path {
        Some(path) => Cube::read(&base.join::<&std::path::PathBuf>(path)).map(Some),
        None => Ok(None),
    };
    let camera = read(&grade.camera)?;
    if look.is_neutral() {
        return match camera {
            Some(camera) => {
                camera.write(&folder.join("camera.cube"))?;
                Ok(Some(format!("format=gbrp10le,{}", table("camera"))))
            }
            None => Ok(None),
        };
    }
    let lut = read(&grade.lut)?;
    let main = Cube::of(FINE, |input| {
        develop(input, look, camera.as_ref(), lut.as_ref())
    });
    main.write(&folder.join("main.cube"))?;
    let mut filters = format!("format=gbrp12le,{}", table("main"));
    if look.fantasy > 0 {
        let strength = percent(look.fantasy);
        for (name, cube) in [
            (
                "curve",
                Cube::of(COARSE, |input| {
                    mix(input, contrast(input, 0.22, 0.03), strength)
                }),
            ),
            ("lights", Cube::of(COARSE, highlights)),
            (
                "tone",
                Cube::of(COARSE, |input| mix(input, dream_tones(input), strength)),
            ),
        ] {
            cube.write(&folder.join(format!("{name}.cube")))?;
        }
        filters.push_str(&glow(size, look.fantasy));
    }
    Ok(Some(filters))
}

fn table(name: &str) -> String {
    format!("lut3d={name}.cube:interp=tetrahedral")
}

/// Colours of one pixel before the glow.
fn develop(input: Colour, look: &Look, camera: Option<&Cube>, lut: Option<&Cube>) -> Colour {
    let stops = f32::from(look.exposure) / 100.0;
    let exposed = input.map(|part| {
        if camera.is_some() || look.lut_on_log {
            // One stop is a nearly constant step in log colours, except near black.
            part + stops * 0.075 * part / (part + 0.08)
        } else {
            part * (stops / 2.4).exp2()
        }
    });
    let normal = camera.map_or(exposed, |camera| camera.sample(exposed));
    let styled = match lut {
        Some(lut) => {
            let input = if look.lut_on_log { exposed } else { normal };
            mix(normal, lut.sample(input), percent(look.lut_strength))
        }
        None => normal,
    };
    let plain = saturate(adjust(styled, look), percent(look.saturation));
    if look.fantasy == 0 {
        return limit(plain);
    }
    mix(
        limit(plain),
        base_of_dream(styled, look),
        percent(look.fantasy),
    )
}

/// Temperature and shadows.
fn adjust(colour: Colour, look: &Look) -> Colour {
    let warmth = f32::from(look.temperature) / 1000.0;
    let warmed = combine(colour, [1.0 + warmth, 1.0, 1.0 - warmth], |part, gain| {
        part.max(0.0) * gain
    });
    let light = luminance(warmed);
    let lifted = light + percent(look.shadows) * light * (-light / 0.13).exp() * 1.6;
    warmed.map(|part| part * lifted / light.max(1e-4))
}

/// Preparation of the dreamy style: soft highlights, light contrast, richer pale colours.
fn base_of_dream(colour: Colour, look: &Look) -> Colour {
    let soft = colour.map(|part| {
        if part > 0.85 {
            0.85 + 0.15 * ((part - 0.85) / 0.15).tanh()
        } else {
            part
        }
    });
    let colour = contrast(adjust(soft, look), 0.22, 0.02);
    let light = luminance(colour).clamp(0.0, 1.0);
    let dark = (1.0 - light).powi(3) * smooth(0.0, 0.08, light);
    let bright = smooth(0.35, 0.85, light);
    let colour = tint(colour, [-0.010, 0.002, 0.016], dark);
    let colour = tint(colour, [0.016, 0.004, -0.014], bright);

    let [red, green, blue] = colour;
    let vividness = red.max(green).max(blue) - red.min(green).min(blue);
    let boost = percent(look.saturation) * (1.0 + 0.30 * (-vividness / 0.22).exp());
    let colour = saturate(colour, boost);
    let [red, green, blue] = colour;
    let sky = smooth(0.04, 0.25, blue - red.max(green * 0.96));
    limit(tint(colour, [-0.010, 0.013, -0.012], sky))
}

/// Blue shadows, warm highlights, richer colours.
fn dream_tones(colour: Colour) -> Colour {
    let light = luminance(colour);
    // Black stays neutral.
    let dark = (1.0 - smooth(0.0, 0.55, light)) * smooth(0.0, 0.10, light);
    let colour = tint(colour, [-0.030, 0.018, 0.055], dark);
    let colour = tint(colour, [0.055, 0.008, -0.045], smooth(0.4, 0.95, light));
    limit(saturate(colour, 1.24))
}

fn highlights(colour: Colour) -> Colour {
    let share = smooth(0.55, 1.0, luminance(colour));
    colour.map(|part| part * share)
}

/// Soft glow over the whole picture, then a wider one around the bright areas. The blurs work on a
/// small copy, so that they are quick and look the same at every size.
fn glow((width, height): (u32, u32), strength: u8) -> String {
    let strength = percent(strength);
    let longest = width.max(height);
    let shrink = longest.checked_div(BLUR_SIDE).unwrap_or(1).max(1);
    let small = |side: u32| side.checked_div(shrink).unwrap_or(side).max(1);
    let (small_width, small_height) = (small(width), small(height));
    let side = u16::try_from(small_width.max(small_height)).map_or(240.0, f32::from);
    let blur = |share: f32| format!("gblur=sigma={:.4}:steps=3", side * share);
    let dim = |gain: f32| format!("colorchannelmixer=rr={gain:.4}:gg={gain:.4}:bb={gain:.4}");
    let down = format!("scale={small_width}:{small_height}:flags=area");
    let up = format!("scale={width}:{height}:flags=bicubic");
    format!(
        ",split[a][b];\
         [b]{down},{},{},{up}[haze];\
         [a][haze]blend=all_mode=screen:all_opacity={:.4},{},split[c][d];\
         [d]{down},{},split[e][f];\
         [e]{}[near];[f]{}[far];\
         [near][far]blend=all_mode=average,{},{up}[bloom];\
         [c][bloom]blend=all_mode=screen,{}",
        blur(0.008),
        dim(0.55),
        0.22 * strength,
        table("curve"),
        table("lights"),
        blur(0.014),
        blur(0.042),
        dim(0.38 * strength),
        table("tone"),
    )
}

/// Soft contrast that keeps black, white and the hue.
fn contrast(colour: Colour, amount: f32, darkest: f32) -> Colour {
    let light = luminance(colour);
    let gain = 1.0 + amount * (smooth(0.0, 1.0, light) - light) / light.max(darkest);
    colour.map(|part| part * gain)
}

fn tint(colour: Colour, tint: Colour, share: f32) -> Colour {
    combine(colour, tint, |part, tint| part + tint * share)
}

fn saturate(colour: Colour, amount: f32) -> Colour {
    let light = luminance(colour);
    colour.map(|part| light + (part - light) * amount)
}

fn mix(from: Colour, to: Colour, share: f32) -> Colour {
    combine(from, to, |from, to| from + (to - from) * share)
}

fn limit(colour: Colour) -> Colour {
    colour.map(|part| part.clamp(0.0, 1.0))
}

fn luminance([red, green, blue]: Colour) -> f32 {
    0.2126 * red + 0.7152 * green + 0.0722 * blue
}

/// Goes smoothly from 0 at `from` to 1 at `to`.
fn smooth(from: f32, to: f32, value: f32) -> f32 {
    let share = ((value - from) / (to - from)).clamp(0.0, 1.0);
    share * share * (3.0 - 2.0 * share)
}

fn percent(value: u8) -> f32 {
    f32::from(value) / 100.0
}

#[cfg(test)]
mod tests {
    use super::*;

    const GREY: Colour = [0.4; 3];

    fn developed(input: Colour, change: impl FnOnce(&mut Look)) -> Colour {
        let mut look = Look::default();
        change(&mut look);
        develop(input, &look, None, None)
    }

    #[test]
    fn each_setting_goes_in_the_direction_of_its_name() {
        assert!(developed(GREY, |look| look.exposure = 100)[1] > 0.45);
        assert!(developed(GREY, |look| look.exposure = -100)[1] < 0.35);
        let [red, _, blue] = developed(GREY, |look| look.temperature = 100);
        assert!(red > blue);

        let lift = |light: f32| developed([light; 3], |look| look.shadows = 100)[0] / light;
        assert!(lift(0.05) > 1.5 && lift(0.8) < 1.01);

        let [red, green, blue] = developed([0.6, 0.3, 0.2], |look| look.saturation = 0);
        assert!((red - green).abs() < 1e-6 && (green - blue).abs() < 1e-6);
    }

    #[test]
    fn a_lut_made_for_log_replaces_the_one_of_the_camera() {
        let camera = Cube::of(5, |colour| colour.map(|part| part * 0.5));
        let style = Cube::of(5, |[r, g, b]| [b, g, r]);
        let input = [0.8, 0.4, 0.2];
        let result = |lut_on_log, lut_strength| {
            let look = Look {
                lut_on_log,
                lut_strength,
                ..Look::default()
            };
            develop(input, &look, Some(&camera), Some(&style))
        };
        let close = |a: Colour, b: Colour| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-4);

        assert!(close(result(false, 100), [0.1, 0.2, 0.4]));
        assert!(close(result(true, 100), [0.2, 0.4, 0.8]));
        assert!(close(result(true, 0), [0.4, 0.2, 0.1]));
    }

    #[test]
    fn the_dreamy_style_keeps_black_and_never_leaves_the_limits() {
        let dream = |input| dream_tones(developed(input, |look| look.fantasy = 100));

        assert_eq!(dream([0.0; 3]), [0.0; 3]);
        for input in [[1.0; 3], [1.0, 0.0, 0.0], [0.0, 0.2, 1.0], [0.05; 3]] {
            assert!(dream(input).iter().all(|part| (0.0..=1.0).contains(part)));
        }
        let [red, _, blue] = dream([0.12; 3]);
        assert!(blue > red, "shadows are blue");
    }
}
