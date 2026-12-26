//! Colour tables in the `.cube` format.

use std::{fmt::Write, fs, path::Path};

use crate::RenderError;

/// Red, green and blue, normally from 0 to 1.
pub(crate) type Colour = [f32; 3];

/// Largest number of steps per colour. Common files have 17 to 65.
const MAX_SIZE: usize = 129;

/// A table giving a colour for every combination of `size` steps of red, green and blue.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Cube {
    size: usize,
    min: Colour,
    max: Colour,
    /// Red changes fastest, then green, then blue.
    points: Vec<Colour>,
}

/// Checks that a file is a colour table this program can use.
///
/// # Errors
/// Returns [`RenderError`] with the reason if it is not.
pub fn check_lut(path: &Path) -> Result<(), RenderError> {
    Cube::read(path).map(|_| ())
}

impl Cube {
    pub(crate) fn read(path: &Path) -> Result<Self, RenderError> {
        let invalid = |reason: &str| RenderError::InvalidLut {
            path: path.to_owned(),
            reason: reason.to_owned(),
        };
        let bytes = fs::read(path).map_err(|error| invalid(&error.to_string()))?;
        // Titles are sometimes written in old encodings; only numbers matter here.
        Self::parse(&String::from_utf8_lossy(&bytes)).map_err(|reason| invalid(&reason))
    }

    fn parse(text: &str) -> Result<Self, String> {
        let mut size = None;
        let (mut min, mut max) = ([0.0; 3], [1.0; 3]);
        let mut points = Vec::new();
        for line in text.trim_start_matches('\u{feff}').lines() {
            let line = line.trim();
            let (word, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
            match word {
                "LUT_3D_SIZE" => {
                    let steps = rest.trim().parse().ok();
                    size = Some(
                        steps
                            .filter(|steps| (2..=MAX_SIZE).contains(steps))
                            .ok_or_else(|| format!("size `{}` is not supported", rest.trim()))?,
                    );
                }
                "LUT_1D_SIZE" => return Err("one-dimensional LUTs are not supported".to_owned()),
                "DOMAIN_MIN" => min = colour(rest)?,
                "DOMAIN_MAX" => max = colour(rest)?,
                "LUT_3D_INPUT_RANGE" => {
                    let mut ends = rest.split_whitespace().map(str::parse::<f32>);
                    let (Some(Ok(low)), Some(Ok(high))) = (ends.next(), ends.next()) else {
                        return Err(format!("cannot read `{line}`"));
                    };
                    (min, max) = ([low; 3], [high; 3]);
                }
                _ if word
                    .starts_with(|first: char| first.is_ascii_digit() || "+-.".contains(first)) =>
                {
                    points.push(colour(line)?);
                }
                // Titles, comments, empty lines.
                _ => {}
            }
        }
        let size = size.ok_or("it is not a 3D LUT in the .cube format")?;
        if min.iter().zip(max).any(|(min, max)| *min >= max) {
            return Err("its input range is empty".to_owned());
        }
        let expected = size.checked_pow(3).ok_or("it is too large")?;
        if points.len() != expected {
            return Err(format!(
                "it has {} colours instead of {expected}",
                points.len()
            ));
        }
        Ok(Self {
            size,
            min,
            max,
            points,
        })
    }

    /// Makes the table of a function.
    pub(crate) fn of(size: u16, function: impl Fn(Colour) -> Colour) -> Self {
        let last = f32::from(size.saturating_sub(1).max(1));
        let step = |index: u16| f32::from(index) / last;
        let mut points = Vec::new();
        for blue in 0..size {
            for green in 0..size {
                for red in 0..size {
                    points.push(function([step(red), step(green), step(blue)]));
                }
            }
        }
        Self {
            size: usize::from(size),
            min: [0.0; 3],
            max: [1.0; 3],
            points,
        }
    }

    /// Colour given for `input`, with the tetrahedral interpolation that FFmpeg uses.
    pub(crate) fn sample(&self, input: Colour) -> Colour {
        let last = self.size.saturating_sub(1);
        let mut corner = [0_usize; 3];
        let mut rests = [(0.0_f32, 0_usize); 3];
        let axes = input.iter().zip(self.min.iter().zip(&self.max));
        for (axis, ((value, (min, max)), (corner, rest))) in
            axes.zip(corner.iter_mut().zip(&mut rests)).enumerate()
        {
            let share = ((value - min) / (max - min)).clamp(0.0, 1.0);
            let position = share * steps(last);
            *corner = whole(position).min(last.saturating_sub(1));
            *rest = (position - steps(*corner), axis);
        }
        // From the corner, walks along the axis with the largest rest first.
        rests.sort_by(|a, b| b.0.total_cmp(&a.0));
        let mut from = self.point(corner);
        let mut result = from;
        for (rest, axis) in rests {
            if let Some(step) = corner.get_mut(axis) {
                *step = step.saturating_add(1);
            }
            let to = self.point(corner);
            result = combine(
                result,
                combine(to, from, |to, from| to - from),
                |sum, step| sum + step * rest,
            );
            from = to;
        }
        result
    }

    fn point(&self, [red, green, blue]: [usize; 3]) -> Colour {
        let row = blue.saturating_mul(self.size).saturating_add(green);
        let index = row.saturating_mul(self.size).saturating_add(red);
        self.points.get(index).copied().unwrap_or_default()
    }

    pub(crate) fn write(&self, path: &Path) -> Result<(), RenderError> {
        let mut text = format!("LUT_3D_SIZE {}\n", self.size);
        for (word, [red, green, blue]) in [("DOMAIN_MIN", self.min), ("DOMAIN_MAX", self.max)] {
            writeln!(text, "{word} {red} {green} {blue}").map_err(std::io::Error::other)?;
        }
        for [red, green, blue] in &self.points {
            writeln!(text, "{red:.6} {green:.6} {blue:.6}").map_err(std::io::Error::other)?;
        }
        fs::write(path, text)?;
        Ok(())
    }
}

fn colour(text: &str) -> Result<Colour, String> {
    let numbers: Vec<f32> = text
        .split_whitespace()
        .map_while(|number| number.parse().ok())
        .filter(|number: &f32| number.is_finite())
        .collect();
    <[f32; 3]>::try_from(numbers).map_err(|_| format!("cannot read `{text}`"))
}

/// Applies `with` to each part of two colours.
pub(crate) fn combine(a: Colour, b: Colour, with: impl Fn(f32, f32) -> f32) -> Colour {
    let ([ar, ag, ab], [br, bg, bb]) = (a, b);
    [with(ar, br), with(ag, bg), with(ab, bb)]
}

/// A number of steps, at most [`MAX_SIZE`], hence exact.
fn steps(count: usize) -> f32 {
    u16::try_from(count).map_or(0.0, f32::from)
}

fn whole(position: f32) -> usize {
    #[allow(
        clippy::as_conversions,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "rounding down is wanted, and `as` turns negative numbers and NaN into 0"
    )]
    let whole = position as usize;
    whole
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: Colour, b: Colour) -> bool {
        a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-4)
    }

    #[test]
    fn a_table_gives_back_the_function_it_was_made_from() {
        let mix = |[r, g, b]: Colour| [0.5 * r + 0.2 * g, 1.0 - b, 0.3 * g + 0.7 * b];
        let cube = Cube::of(9, mix);

        for input in [[0.0; 3], [1.0; 3], [0.13, 0.77, 0.42], [0.9, 0.05, 0.5]] {
            assert!(close(cube.sample(input), mix(input)), "{input:?}");
        }
    }

    #[test]
    fn a_written_table_reads_back_the_same() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("a.cube");
        let cube = Cube::of(3, |[r, g, b]| [b, r, g]);

        cube.write(&path).unwrap();

        assert_eq!(Cube::read(&path).unwrap(), cube);
    }

    #[test]
    fn the_input_range_of_a_file_is_respected() {
        let corners = "0 0 0\n1 0 0\n0 1 0\n1 1 0\n0 0 1\n1 0 1\n0 1 1\n1 1 1\n";
        let text = format!(
            "\u{feff}TITLE \"x\"\r\n# note\nLUT_3D_SIZE 2\nDOMAIN_MIN 0 0 0\nDOMAIN_MAX 2 2 2\n{corners}"
        );

        let cube = Cube::parse(&text).unwrap();

        assert!(close(cube.sample([1.0, 0.5, 4.0]), [0.5, 0.25, 1.0]));
    }

    #[test]
    fn unusable_files_are_explained() {
        for (text, reason) in [
            ("hello", "not a 3D LUT"),
            ("LUT_1D_SIZE 2\n0 0 0\n1 1 1", "one-dimensional"),
            ("LUT_3D_SIZE 2\n0 0 0", "1 colours instead of 8"),
            ("LUT_3D_SIZE 9999", "9999"),
            ("LUT_3D_SIZE 2\n0 zero 0", "0 zero 0"),
            ("LUT_3D_SIZE 2\n0 nan 0", "0 nan 0"),
            ("LUT_3D_SIZE 2\nDOMAIN_MAX 0 0 0", "range"),
        ] {
            let error = Cube::parse(text).unwrap_err();
            assert!(error.contains(reason), "{text:?}: {error}");
        }
    }
}
