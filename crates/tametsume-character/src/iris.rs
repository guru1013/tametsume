//! The iris of a `[base]` avatar as three bands from top to bottom: the dark rim under the upper
//! lid, the middle, and the lit lower part (the highlight painted into the iris, not the catch
//! lights). Each band's usual colour is moved to the one asked for while the painting inside the
//! band (pupil, streaks, the ring round the edge) is kept, so a colour read off another avatar's
//! iris lands as that colour on the base's.

use crate::mesh::Image;

/// The bands, as fractions of the iris texture's opaque rows.
pub const BANDS: [(&str, (f32, f32)); 3] = [("rim", (0.05, 0.35)), ("mid", (0.35, 0.65)), ("highlight", (0.65, 0.95))];
/// Where each band's colour applies fully; between centres the two blend.
const CENTRES: [f32; 3] = [0.2, 0.5, 0.8];

pub const KEYS: [&str; 3] = ["eyes.iris.rim_color", "eyes.iris.mid_color", "eyes.iris.highlight_color"];

fn linear(v: u8) -> f32 {
    let c = v as f32 / 255.0;
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

fn srgb(c: f32) -> u8 {
    let c = c.clamp(0.0, 1.0);
    let v = if c <= 0.003_130_8 { c * 12.92 } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 };
    (v * 255.0 + 0.5) as u8
}

fn luminance(c: [f32; 3]) -> f32 {
    0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
}

/// The first and last rows with opaque pixels.
fn rows(image: &Image) -> Option<(usize, usize)> {
    let opaque = |y: usize| (0..image.width).step_by(3).any(|x| image.pixels[(y * image.width + x) * 4 + 3] > 128);
    let first = (0..image.height).find(|&y| opaque(y))?;
    let last = (0..image.height).rev().find(|&y| opaque(y))?;
    Some((first, last))
}

/// Per-channel median of each band's opaque pixels.
pub fn bands(image: &Image) -> Option<[[u8; 3]; 3]> {
    let (first, last) = rows(image)?;
    let span = (last - first) as f32;
    let mut out = [[0u8; 3]; 3];
    for (k, (_, (from, to))) in BANDS.iter().enumerate() {
        let (a, b) = (first + (from * span) as usize, (first + (to * span) as usize).min(image.height - 1));
        let mut channels: [Vec<u8>; 3] = Default::default();
        for y in a..=b {
            for x in (0..image.width).step_by(3) {
                let p = &image.pixels[(y * image.width + x) * 4..(y * image.width + x) * 4 + 4];
                if p[3] > 128 {
                    for c in 0..3 {
                        channels[c].push(p[c]);
                    }
                }
            }
        }
        if channels[0].is_empty() {
            return None;
        }
        out[k] = std::array::from_fn(|c| {
            let list = &mut channels[c];
            list.sort_unstable();
            list[list.len() / 2]
        });
    }
    Some(out)
}

/// The iris with each band's usual colour moved to `targets` (rim, mid, highlight). Where a
/// band keeps its hue the change is a gain per channel, which keeps the painting as it is; where
/// the hue changes a long way the band takes the new colour at the brightness it had.
pub fn paint(image: &Image, targets: [[u8; 3]; 3]) -> Image {
    let (Some((first, last)), Some(usual)) = (rows(image), bands(image)) else { return image.clone() };
    struct Band {
        gain: [f32; 3],
        target: [f32; 3],
        usual_light: f32,
        swap: f32,
    }
    let made: Vec<Band> = (0..3)
        .map(|k| {
            let (b, t) = (usual[k].map(linear), targets[k].map(linear));
            let gain: [f32; 3] = std::array::from_fn(|c| t[c] / b[c].max(0.004));
            let spread = gain.iter().cloned().fold(f32::MIN, f32::max) / gain.iter().cloned().fold(f32::MAX, f32::min).max(1e-4);
            let swap = ((spread.ln() - 1.5f32.ln()) / (6.0f32.ln() - 1.5f32.ln())).clamp(0.0, 1.0);
            Band { gain, target: t, usual_light: luminance(b).max(0.002), swap }
        })
        .collect();
    let mut out = image.clone();
    let span = (last - first).max(1) as f32;
    for y in 0..image.height {
        let t = (y as f32 - first as f32) / span;
        let w: [f32; 3] = if t <= CENTRES[0] {
            [1.0, 0.0, 0.0]
        } else if t <= CENTRES[1] {
            let s = (t - CENTRES[0]) / (CENTRES[1] - CENTRES[0]);
            [1.0 - s, s, 0.0]
        } else if t <= CENTRES[2] {
            let s = (t - CENTRES[1]) / (CENTRES[2] - CENTRES[1]);
            [0.0, 1.0 - s, s]
        } else {
            [0.0, 0.0, 1.0]
        };
        for x in 0..image.width {
            let at = (y * image.width + x) * 4;
            let p: [f32; 3] = std::array::from_fn(|c| linear(image.pixels[at + c]));
            let light = luminance(p);
            let mut colour = [0.0f32; 3];
            for (k, band) in made.iter().enumerate() {
                if w[k] == 0.0 {
                    continue;
                }
                for c in 0..3 {
                    let kept = p[c] * band.gain[c];
                    let swapped = band.target[c] * light / band.usual_light;
                    colour[c] += w[k] * (kept * (1.0 - band.swap) + swapped * band.swap);
                }
            }
            for c in 0..3 {
                out.pixels[at + c] = srgb(colour[c]);
            }
        }
    }
    out
}

/// The colours to write so that `base`, painted with them, shows `want` in each band, and what
/// it then shows. A few rounds of correction, as clipping and the swap blend are not linear.
pub fn fit(base: &Image, want: [[u8; 3]; 3]) -> Option<([[u8; 3]; 3], [[u8; 3]; 3])> {
    bands(base)?;
    let mut written = want;
    let mut shown = bands(&paint(base, written))?;
    for _ in 0..4 {
        if (0..3).all(|k| crate::metrics::difference(shown[k], want[k]) < 0.5) {
            break;
        }
        let next: [[u8; 3]; 3] = std::array::from_fn(|k| {
            std::array::from_fn(|c| {
                let ratio = (linear(want[k][c]).max(0.002) / linear(shown[k][c]).max(0.002)).clamp(0.25, 4.0);
                srgb(linear(written[k][c]) * ratio)
            })
        });
        let seen = bands(&paint(base, next))?;
        let worse = |s: &[[u8; 3]; 3]| (0..3).map(|k| crate::metrics::difference(s[k], want[k])).sum::<f32>();
        if worse(&seen) >= worse(&shown) {
            break;
        }
        (written, shown) = (next, seen);
    }
    Some((written, shown))
}
