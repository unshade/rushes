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
    let has_glow = look.glow > 0;
    let main = Cube::of(FINE, |input| {
        let colour = develop(input, look, camera.as_ref(), lut.as_ref());
        if has_glow {
            colour
        } else {
            finish(curve(colour, look), look)
        }
    });
    main.write(&folder.join("main.cube"))?;
    let mut filters = format!("format=gbrp12le,{}", table("main"));
    if has_glow {
        // The glow comes between these steps, so they need their own tables.
        for (name, cube) in [
            ("curve", Cube::of(COARSE, |input| curve(input, look))),
            ("lights", Cube::of(COARSE, highlights)),
            ("finish", Cube::of(COARSE, |input| finish(input, look))),
        ] {
            cube.write(&folder.join(format!("{name}.cube")))?;
        }
        filters.push_str(&glow(size, share(look.glow)));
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
    // The glow needs highlights that are not already white.
    let soft = mix(styled, styled.map(soften), share(look.glow).min(1.0));
    let colour = contrast(adjust(soft, look), contrast_amount(look), 0.02);
    limit(enrich(first_tones(colour, look), look))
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

/// Bends the brightest values instead of cutting them.
fn soften(part: f32) -> f32 {
    if part > 0.85 {
        0.85 + 0.15 * ((part - 0.85) / 0.15).tanh()
    } else {
        part
    }
}

/// Light split tone, before the pale colours are strengthened.
fn first_tones(colour: Colour, look: &Look) -> Colour {
    let amount = share(look.split_tone);
    let light = luminance(colour).clamp(0.0, 1.0);
    let dark = (1.0 - light).powi(3) * smooth(0.0, 0.08, light);
    let bright = smooth(0.35, 0.85, light);
    let colour = tint(colour, [-0.010, 0.002, 0.016], dark * amount);
    tint(colour, [0.016, 0.004, -0.014], bright * amount)
}

/// Strengthens the pale colours, and moves blue skies slightly towards cyan.
fn enrich(colour: Colour, look: &Look) -> Colour {
    let [red, green, blue] = colour;
    let vividness = red.max(green).max(blue) - red.min(green).min(blue);
    let boost = 1.0 + percent(look.vibrance) * (-vividness / 0.22).exp();
    let colour = saturate(colour, boost);
    let [red, green, blue] = colour;
    let sky = smooth(0.04, 0.25, blue - red.max(green * 0.96));
    tint(
        colour,
        [-0.010, 0.013, -0.012],
        sky * share(look.split_tone),
    )
}

/// Second half of the contrast.
fn curve(colour: Colour, look: &Look) -> Colour {
    limit(contrast(colour, contrast_amount(look), 0.03))
}

/// Main split tone, then saturation.
fn finish(colour: Colour, look: &Look) -> Colour {
    let amount = share(look.split_tone);
    let light = luminance(colour);
    // Black stays neutral.
    let dark = (1.0 - smooth(0.0, 0.55, light)) * smooth(0.0, 0.10, light);
    let bright = smooth(0.4, 0.95, light);
    let colour = tint(colour, [-0.030, 0.018, 0.055], dark * amount);
    let colour = tint(colour, [0.055, 0.008, -0.045], bright * amount);
    limit(saturate(colour, percent(look.saturation)))
}

fn contrast_amount(look: &Look) -> f32 {
    0.22 * f32::from(look.contrast) / 50.0
}

fn highlights(colour: Colour) -> Colour {
    let share = smooth(0.55, 1.0, luminance(colour));
    colour.map(|part| part * share)
}

/// Soft glow over the whole picture, then a wider one around the bright areas. The blurs work on a
/// small copy, so that they are quick and look the same at every size.
fn glow((width, height): (u32, u32), strength: f32) -> String {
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
        table("finish"),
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

/// Strength of a style setting: 1 at 50, the value used by the Fantasy preset.
fn share(value: u8) -> f32 {
    f32::from(value) / 50.0
}

fn percent(value: u8) -> f32 {
    f32::from(value) / 100.0
}

#[cfg(test)]
mod tests {
    use super::*;

    const GREY: Colour = [0.4; 3];

    /// Every step but the glow.
    fn styled(input: Colour, look: &Look) -> Colour {
        finish(curve(develop(input, look, None, None), look), look)
    }

    fn developed(input: Colour, change: impl FnOnce(&mut Look)) -> Colour {
        let mut look = Look::default();
        change(&mut look);
        styled(input, &look)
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
    fn style_settings_do_what_they_say() {
        let spread = |look: &Look| {
            let result = |light: f32| styled([light; 3], look)[1];
            result(0.75) - result(0.25)
        };
        let with = |contrast| Look {
            contrast,
            ..Look::default()
        };
        assert!(spread(&with(50)) > 0.52 && spread(&with(-50)) < 0.48);

        let split = Look {
            split_tone: 50,
            ..Look::default()
        };
        let ([dark_red, _, dark_blue], [red, _, blue]) =
            (styled([0.12; 3], &split), styled([0.85; 3], &split));
        assert!(dark_blue > dark_red && red > blue);

        let vibrance = Look {
            vibrance: 100,
            ..Look::default()
        };
        let gain = |colour: Colour| {
            let range = |[red, _, blue]: Colour| red - blue;
            range(styled(colour, &vibrance)) / range(colour)
        };
        assert!(gain([0.52, 0.5, 0.48]) > 1.7 && gain([0.8, 0.4, 0.1]) < 1.1);
    }

    #[test]
    fn styles_keep_black_and_never_leave_the_limits() {
        for preset in rushes_domain::PRESETS {
            let look = Look {
                contrast: preset.contrast,
                saturation: preset.saturation,
                vibrance: preset.vibrance,
                split_tone: preset.split_tone,
                glow: preset.glow,
                ..Look::default()
            };
            assert_eq!(styled([0.0; 3], &look), [0.0; 3]);
            for input in [[1.0; 3], [1.0, 0.0, 0.0], [0.0, 0.2, 1.0], [0.05; 3]] {
                let result = styled(input, &look);
                assert!(result.iter().all(|part| (0.0..=1.0).contains(part)));
            }
        }
    }
}
