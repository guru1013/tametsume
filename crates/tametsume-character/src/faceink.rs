//! Manga-style face strokes for a `[base]` avatar, painted into VRoid's own face textures: a
//! heavier upper lid line with a flick at its outer end, a dark ring round the iris, larger
//! catch lights and a second, smaller one, thinner brows, and a shorter, thinner mouth line and
//! a smaller nose mark in the skin texture.
//!
//! VRoid lays the line, lash, brow, iris and highlight textures out as two mirrored halves, one
//! eye each, with the outer corners at the far ends; a texture with only one half painted is
//! taken as a single eye. Each change is confined to the strokes it names: texels away from them
//! keep their bytes.

use crate::mesh::Image;
use glam::Vec2;

fn rgba(image: &Image, x: usize, y: usize) -> [f32; 4] {
    let i = (y * image.width + x) * 4;
    std::array::from_fn(|k| image.pixels[i + k] as f32)
}

fn set(image: &mut Image, x: usize, y: usize, c: [f32; 4]) {
    let i = (y * image.width + x) * 4;
    for k in 0..4 {
        image.pixels[i + k] = c[k].round().clamp(0.0, 255.0) as u8;
    }
}

fn alpha(image: &Image, x: usize, y: usize) -> f32 {
    image.pixels[(y * image.width + x) * 4 + 3] as f32 / 255.0
}

fn luma(c: [f32; 4]) -> f32 {
    0.299 * c[0] + 0.587 * c[1] + 0.114 * c[2]
}

/// Bilinear sample; outside the picture, `None`.
fn sample(image: &Image, x: f32, y: f32) -> Option<[f32; 4]> {
    if x < 0.0 || y < 0.0 || x > (image.width - 1) as f32 || y > (image.height - 1) as f32 {
        return None;
    }
    let (x0, y0) = (x.floor() as usize, y.floor() as usize);
    let (x1, y1) = ((x0 + 1).min(image.width - 1), (y0 + 1).min(image.height - 1));
    let (fx, fy) = (x - x0 as f32, y - y0 as f32);
    let (a, b, c, d) = (rgba(image, x0, y0), rgba(image, x1, y0), rgba(image, x0, y1), rgba(image, x1, y1));
    Some(std::array::from_fn(|k| (a[k] * (1.0 - fx) + b[k] * fx) * (1.0 - fy) + (c[k] * (1.0 - fx) + d[k] * fx) * fy))
}

/// Like `sample`, but colour weighted by alpha, so a transparent texel's colour does not bleed
/// into an edge.
fn sample_premultiplied(image: &Image, x: f32, y: f32) -> [f32; 4] {
    let Some(_) = sample(image, x, y) else { return [0.0; 4] };
    let (x0, y0) = (x.floor() as usize, y.floor() as usize);
    let (x1, y1) = ((x0 + 1).min(image.width - 1), (y0 + 1).min(image.height - 1));
    let (fx, fy) = (x - x0 as f32, y - y0 as f32);
    let mut out = [0.0f32; 4];
    for (px, py, w) in [(x0, y0, (1.0 - fx) * (1.0 - fy)), (x1, y0, fx * (1.0 - fy)), (x0, y1, (1.0 - fx) * fy), (x1, y1, fx * fy)] {
        let c = rgba(image, px, py);
        let a = c[3] / 255.0 * w;
        for k in 0..3 {
            out[k] += c[k] * a;
        }
        out[3] += a;
    }
    if out[3] > 1e-4 {
        for k in 0..3 {
            out[k] /= out[3];
        }
    }
    out[3] *= 255.0;
    out
}

fn smooth(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Columns `[first, last]` of one eye, and on which side its outer corner lies (`-1` toward
/// x = 0, `+1` toward the far edge, `0` if the texture holds one eye only).
#[derive(Clone, Copy, Debug)]
pub struct Eye {
    pub first: usize,
    pub last: usize,
    pub outer: i32,
}

fn painted_columns(image: &Image, from: usize, to: usize) -> Option<(usize, usize)> {
    let any = |x: usize| (0..image.height).any(|y| alpha(image, x, y) > 0.2);
    let first = (from..to).find(|&x| any(x))?;
    let last = (from..to).rev().find(|&x| any(x))?;
    Some((first, last))
}

/// The eyes of a line, brow or iris texture: its two halves, or the whole if one is empty.
pub fn eyes(image: &Image) -> Vec<Eye> {
    let half = image.width / 2;
    match (painted_columns(image, 0, half), painted_columns(image, half, image.width)) {
        (Some(a), Some(b)) => vec![Eye { first: a.0, last: a.1, outer: -1 }, Eye { first: b.0, last: b.1, outer: 1 }],
        (Some(a), None) | (None, Some(a)) => vec![Eye { first: a.0, last: a.1, outer: 0 }],
        (None, None) => Vec::new(),
    }
}

/// What `lash` did, in texels.
#[derive(Debug, Default, Clone)]
pub struct LashDone {
    /// Rows added to the line at its thickest, per eye.
    pub added: Vec<f32>,
    /// Length of each flick.
    pub flick: Vec<f32>,
}

/// Median of the values in a window round each, ignoring `None`.
fn median_filter(values: &[Option<f32>], radius: usize) -> Vec<Option<f32>> {
    (0..values.len())
        .map(|i| {
            values[i]?;
            let mut window: Vec<f32> = values[i.saturating_sub(radius)..(i + radius + 1).min(values.len())].iter().flatten().copied().collect();
            window.sort_by(f32::total_cmp);
            Some(window[window.len() / 2])
        })
        .collect()
}

/// Paint `colour` over a texel with coverage `cover`; over a transparent texel the colour is the
/// stroke's own, not the texel's.
fn cover_with(image: &mut Image, x: usize, y: usize, colour: [f32; 4], cover: f32) {
    if cover <= 0.0 {
        return;
    }
    let old = rgba(image, x, y);
    let a = old[3] / 255.0;
    let mixed: [f32; 4] = std::array::from_fn(|c| {
        if c == 3 {
            old[3].max(colour[3] * cover)
        } else {
            let under = if a > 0.01 { old[c] } else { colour[c] };
            under + (colour[c] - under) * cover
        }
    });
    set(image, x, y, mixed);
}

/// The upper lid line made heavier and given a flick. The dark band along the lower edge of the
/// line (the edge on the eye) is followed column by column and grown upward into a smooth curve,
/// most a little past the middle of the eye and not at all at its ends (`weight` 1: about twice
/// as thick there). `flick` 1 draws a stroke from the top of the band's outer end, out and up,
/// tapering to a point, about a quarter of the eye's width long.
pub fn lash(image: &Image, weight: f32, flick: f32) -> (Image, LashDone) {
    let mut out = image.clone();
    let mut done = LashDone::default();
    for eye in eyes(image) {
        // Darkness against this eye's own range, so a line already tinted dark (`bake`) is read
        // as it was drawn.
        let mut lumas: Vec<f32> = (eye.first..=eye.last)
            .flat_map(|x| (0..image.height).map(move |y| (x, y)))
            .map(|(x, y)| rgba(image, x, y))
            .filter(|c| c[3] > 128.0)
            .map(luma)
            .collect();
        lumas.sort_by(f32::total_cmp);
        let (lo, hi) = match lumas.len() {
            0 => (0.0, 255.0),
            n => (lumas[n / 20], lumas[n * 19 / 20].max(lumas[n / 20] + 1.0)),
        };
        let ink = |c: [f32; 4]| c[3] / 255.0 * (1.0 - ((luma(c) - lo) / (hi - lo)).clamp(0.0, 1.0));
        // The lower edge of the dark band, and how far up it stays solid, per column.
        let bottoms: Vec<Option<f32>> = (eye.first..=eye.last)
            .map(|x| (0..image.height).rev().find(|&y| ink(rgba(image, x, y)) > 0.6).map(|y| y as f32))
            .collect();
        let solid: Vec<Option<f32>> = (eye.first..=eye.last)
            .zip(&bottoms)
            .map(|(x, b)| {
                let b = (*b)? as usize;
                let mut top = b;
                while top > 0 && ink(rgba(image, x, top - 1)) > 0.6 {
                    top -= 1;
                }
                Some((b - top + 1) as f32)
            })
            .collect();
        let bottoms = median_filter(&bottoms, 12);
        let mut thick: Vec<f32> = solid.iter().flatten().copied().collect();
        if thick.is_empty() {
            done.added.push(0.0);
            done.flick.push(0.0);
            continue;
        }
        thick.sort_by(f32::total_cmp);
        // The band as most of the eye draws it: a low quantile, as streaks above it run on.
        let usual = thick[thick.len() / 3].max(2.0);
        let dark = {
            let mut list: Vec<[f32; 4]> = bottoms
                .iter()
                .enumerate()
                .filter_map(|(k, b)| b.map(|b| rgba(image, eye.first + k, (b - usual / 2.0).max(0.0) as usize)))
                .filter(|c| c[3] > 128.0)
                .collect();
            if list.is_empty() {
                list.push([20.0, 20.0, 20.0, 255.0]);
            }
            list.sort_by(|a, b| luma(*a).total_cmp(&luma(*b)));
            list[list.len() / 4]
        };
        let span = (eye.last - eye.first).max(1) as f32;
        let along_of = |k: usize| if eye.outer < 0 { 1.0 - k as f32 / span } else { k as f32 / span };
        let mut most = 0.0f32;
        if weight > 0.0 {
            for (k, b) in bottoms.iter().enumerate() {
                let Some(bottom) = *b else { continue };
                let x = eye.first + k;
                // 0 at the inner end, 1 at the outer; thickest a little past the middle.
                let along = along_of(k).clamp(0.0, 1.0);
                let profile = (std::f32::consts::PI * along.powf(0.85)).sin().max(0.0).powf(0.7);
                let rise = weight * usual * 1.1 * profile;
                most = most.max(rise);
                let reach = bottom - usual - rise;
                let start = reach.floor().max(0.0) as usize;
                for y in start..=(bottom as usize).min(image.height - 1) {
                    cover_with(&mut out, x, y, dark, (y as f32 + 1.0 - reach).clamp(0.0, 1.0));
                }
            }
        }
        done.added.push(most);
        let mut length = 0.0;
        let ends: Vec<(usize, f32)> = bottoms.iter().enumerate().filter_map(|(k, b)| b.map(|b| (eye.first + k, b))).collect();
        if flick > 0.0 && eye.outer != 0 && ends.len() > 8 {
            // VRoid's lid line is a fan round the eye: its rows are arcs and its columns run out
            // from the eye. Near the outer end a column points out and up from the corner, so the
            // flick is drawn up a column there, from the top of the grown band, leaning outward.
            let pick = ((ends.len() as f32) * 0.1) as usize;
            let (x0, bottom) = if eye.outer < 0 { ends[pick] } else { ends[ends.len() - 1 - pick] };
            let k0 = x0 - eye.first;
            let along = along_of(k0).clamp(0.0, 1.0);
            let grown = weight * usual * 1.1 * (std::f32::consts::PI * along.powf(0.85)).sin().max(0.0).powf(0.7);
            let thickness = usual * 1.6;
            let start = Vec2::new(x0 as f32, bottom - usual - grown + thickness * 0.5);
            length = (flick * 0.9 * (usual + grown) + flick * 0.12 * span).min(start.y - 2.0).max(0.0);
            let direction = Vec2::new(eye.outer as f32 * 0.35, -1.0).normalize();
            // Bending further outward toward the tip.
            let bend = Vec2::new(eye.outer as f32, 0.0);
            let point = |t: f32| start + direction * (length * t) + bend * (0.25 * length * t * t);
            let steps = (length * 2.0).ceil() as usize + 1;
            let reach = thickness / 2.0 + 2.0;
            let (lo, hi) = (start.min(point(1.0)) - Vec2::splat(reach), start.max(point(1.0)) + Vec2::splat(reach));
            let (x_lo, x_hi) = (lo.x.max(0.0) as usize, (hi.x.max(0.0) as usize).min(image.width - 1));
            let (y_lo, y_hi) = (lo.y.max(0.0) as usize, (hi.y.max(0.0) as usize).min(image.height - 1));
            for y in y_lo..=y_hi {
                for x in x_lo..=x_hi {
                    let p = Vec2::new(x as f32, y as f32);
                    // Nearest point of the curve, and how wide the stroke is there.
                    let mut best = f32::MAX;
                    for i in 0..=steps {
                        let t = i as f32 / steps as f32;
                        let half = thickness / 2.0 * (1.0 - t).powf(0.8);
                        best = best.min(p.distance(point(t)) - half);
                    }
                    cover_with(&mut out, x, y, dark, (0.5 - best).clamp(0.0, 1.0));
                }
            }
        }
        done.flick.push(length);
    }
    (out, done)
}

/// The lashes above the lid line made darker and more solid with the line's `weight`: colour
/// toward black, alpha raised. Transparent texels stay as they are.
pub fn lashes_darker(image: &Image, weight: f32) -> Image {
    let mut out = image.clone();
    let (dark, solid) = ((1.0 - 0.4 * weight.max(0.0)).max(0.25), 1.0 + 0.25 * weight.max(0.0));
    for y in 0..image.height {
        for x in 0..image.width {
            let c = rgba(image, x, y);
            if c[3] <= 0.0 {
                continue;
            }
            set(&mut out, x, y, [c[0] * dark, c[1] * dark, c[2] * dark, (c[3] * solid).min(255.0)]);
        }
    }
    out
}

/// Each stroke made thinner or thicker across, column by column: every vertical run of painted
/// texels is squeezed toward its own middle by `factor`, so a stroke keeps its length and taper.
pub fn squeeze_columns(image: &Image, factor: f32) -> Image {
    let mut out = image.clone();
    let factor = factor.max(0.05);
    for x in 0..image.width {
        let mut y = 0;
        while y < image.height {
            if alpha(image, x, y) <= 0.02 {
                y += 1;
                continue;
            }
            let start = y;
            while y < image.height && alpha(image, x, y) > 0.02 {
                y += 1;
            }
            let end = y; // exclusive
            let (mut weight, mut centre) = (0.0, 0.0);
            for r in start..end {
                let a = alpha(image, x, r);
                weight += a;
                centre += a * r as f32;
            }
            let centre = centre / weight.max(1e-4);
            // Room to grow into: the run and as much again beside it, within the transparent gap.
            let grow = if factor > 1.0 { ((end - start) as f32 * (factor - 1.0) / 2.0).ceil() as usize + 1 } else { 0 };
            let (lo, hi) = (start.saturating_sub(grow), (end + grow).min(image.height));
            for r in lo..hi {
                let from = centre + (r as f32 - centre) / factor;
                let c = if from < start as f32 - 0.5 || from > end as f32 - 0.5 {
                    [0.0; 4]
                } else {
                    sample_premultiplied(image, x as f32, from)
                };
                let inside = r >= start && r < end;
                if !inside && c[3] <= 0.5 {
                    continue;
                }
                let mut c = c;
                if c[3] <= 0.5 {
                    // Keep the texel's colour so filtering at the new edge does not darken it.
                    let own = rgba(image, x, r);
                    c = [own[0], own[1], own[2], 0.0];
                }
                set(&mut out, x, r, c);
            }
        }
    }
    out
}

/// The iris given a dark ring: each iris (a painted blob of the texture) is darkened in a band
/// inside its outline. `strength` 1 takes the band to about a sixth of its brightness.
pub fn iris_ring(image: &Image, strength: f32) -> Image {
    let mut out = image.clone();
    for blob in blobs(image, 0.5) {
        let (cx, cy) = ((blob.x0 + blob.x1) as f32 / 2.0, (blob.y0 + blob.y1) as f32 / 2.0);
        let (a, b) = (((blob.x1 - blob.x0) as f32 / 2.0).max(1.0), ((blob.y1 - blob.y0) as f32 / 2.0).max(1.0));
        let band = 0.2;
        for y in blob.y0..=blob.y1 {
            for x in blob.x0..=blob.x1 {
                let r = (((x as f32 - cx) / a).powi(2) + ((y as f32 - cy) / b).powi(2)).sqrt();
                let k = strength * 0.9 * smooth(1.0 - band - 0.06, 1.0 - band + 0.02, r);
                if k <= 0.0 {
                    continue;
                }
                let c = rgba(image, x, y);
                set(&mut out, x, y, [c[0] * (1.0 - k), c[1] * (1.0 - k), c[2] * (1.0 - k), c[3]]);
            }
        }
    }
    out
}

/// A connected patch of painted texels.
#[derive(Clone, Copy, Debug)]
pub struct Blob {
    pub x0: usize,
    pub y0: usize,
    pub x1: usize,
    pub y1: usize,
    /// Alpha-weighted centre.
    pub centre: Vec2,
    pub area: f32,
}

/// Connected patches with alpha over `threshold`; specks under 2% of the largest are dropped.
pub fn blobs(image: &Image, threshold: f32) -> Vec<Blob> {
    let (w, h) = (image.width, image.height);
    let mut seen = vec![false; w * h];
    let mut out = Vec::new();
    for start in 0..w * h {
        if seen[start] || alpha(image, start % w, start / w) <= threshold {
            continue;
        }
        seen[start] = true;
        let mut stack = vec![start];
        let mut blob = Blob { x0: w, y0: h, x1: 0, y1: 0, centre: Vec2::ZERO, area: 0.0 };
        while let Some(i) = stack.pop() {
            let (x, y) = (i % w, i / w);
            let a = alpha(image, x, y);
            blob.x0 = blob.x0.min(x);
            blob.x1 = blob.x1.max(x);
            blob.y0 = blob.y0.min(y);
            blob.y1 = blob.y1.max(y);
            blob.centre += Vec2::new(x as f32, y as f32) * a;
            blob.area += a;
            for (dx, dy) in [(-1i64, 0i64), (1, 0), (0, -1), (0, 1)] {
                let (nx, ny) = (x as i64 + dx, y as i64 + dy);
                if nx < 0 || ny < 0 || nx >= w as i64 || ny >= h as i64 {
                    continue;
                }
                let j = ny as usize * w + nx as usize;
                if !seen[j] && alpha(image, nx as usize, ny as usize) > threshold {
                    seen[j] = true;
                    stack.push(j);
                }
            }
        }
        blob.centre /= blob.area.max(1e-4);
        out.push(blob);
    }
    let largest = out.iter().map(|b| b.area).fold(0.0f32, f32::max);
    out.retain(|b| b.area >= largest * 0.02);
    out
}

/// One iris, in texels of the texture being painted: centre and half axes.
#[derive(Clone, Copy, Debug)]
pub struct Iris {
    pub centre: Vec2,
    pub half: Vec2,
}

/// The irises of an iris texture, each as its painted blob's bounding ellipse.
pub fn irises(image: &Image) -> Vec<Iris> {
    blobs(image, 0.5)
        .iter()
        .map(|b| Iris {
            centre: Vec2::new((b.x0 + b.x1) as f32 / 2.0, (b.y0 + b.y1) as f32 / 2.0),
            half: Vec2::new(((b.x1 - b.x0) as f32 / 2.0).max(1.0), ((b.y1 - b.y0) as f32 / 2.0).max(1.0)),
        })
        .collect()
}

/// The catch lights repainted as one large soft blob high on each iris and, with `second` above
/// 0, a smaller one low on the other side, `second` times its size. VRoid's own highlight is often
/// a speckle of small dots that no scaling makes into a clean shape, so it is replaced: the
/// blobs take its brightest colour and the side it sat on. `scale` 1 gives a main blob about a
/// third of the iris across. Texels away from the irises keep their bytes. Returns the picture
/// and how many blobs were drawn.
pub fn highlights(image: &Image, scale: f32, second: f32, irises: &[Iris]) -> (Image, usize) {
    let mut out = image.clone();
    let mut drawn = 0;
    // The brightest colour the highlights have; white if there are none.
    let colour = {
        let mut list: Vec<[f32; 4]> = image.pixels.chunks(4).filter(|p| p[3] > 200).map(|p| [p[0] as f32, p[1] as f32, p[2] as f32, 255.0]).collect();
        list.sort_by(|a, b| luma(*b).total_cmp(&luma(*a)));
        list.get(list.len() / 10).copied().unwrap_or([255.0; 4])
    };
    for iris in irises {
        let inside = |x: usize, y: usize, grow: f32| {
            let d = (Vec2::new(x as f32, y as f32) - iris.centre) / (iris.half * grow);
            d.length() <= 1.0
        };
        let (x0, x1) = ((iris.centre.x - iris.half.x * 1.3).max(0.0) as usize, ((iris.centre.x + iris.half.x * 1.3) as usize).min(image.width - 1));
        let (y0, y1) = ((iris.centre.y - iris.half.y * 1.3).max(0.0) as usize, ((iris.centre.y + iris.half.y * 1.3) as usize).min(image.height - 1));
        // Which side the avatar's own highlight sat on.
        let (mut sum, mut weight) = (0.0, 0.0);
        for y in y0..=y1 {
            for x in x0..=x1 {
                if inside(x, y, 1.3) {
                    let a = alpha(image, x, y);
                    sum += (x as f32 - iris.centre.x) * a;
                    weight += a;
                }
            }
        }
        let side = if weight > 0.5 && sum / weight > 0.0 { 1.0 } else { -1.0 };
        // Clear what was there.
        for y in y0..=y1 {
            for x in x0..=x1 {
                if inside(x, y, 1.3) {
                    let c = rgba(image, x, y);
                    set(&mut out, x, y, [c[0], c[1], c[2], 0.0]);
                }
            }
        }
        let main = (iris.centre + Vec2::new(side * 0.30, -0.36) * iris.half, iris.half * 0.32 * scale);
        let mut spots = vec![main];
        if second > 0.0 {
            spots.push((iris.centre + Vec2::new(-side * 0.34, 0.38) * iris.half, main.1 * second));
        }
        for (at, radii) in spots {
            let edge = 1.4 / radii.min_element().max(0.5);
            let (bx0, bx1) = ((at.x - radii.x - 2.0).max(0.0) as usize, ((at.x + radii.x + 2.0) as usize).min(image.width - 1));
            let (by0, by1) = ((at.y - radii.y - 2.0).max(0.0) as usize, ((at.y + radii.y + 2.0) as usize).min(image.height - 1));
            for y in by0..=by1 {
                for x in bx0..=bx1 {
                    let r = ((Vec2::new(x as f32, y as f32) - at) / radii).length();
                    let a = 1.0 - smooth(1.0 - edge, 1.0, r);
                    if a <= 0.0 {
                        continue;
                    }
                    let old = rgba(&out, x, y);
                    let b = old[3] / 255.0;
                    let total = a + b * (1.0 - a);
                    let mixed: [f32; 4] =
                        std::array::from_fn(|k| if k == 3 { total * 255.0 } else { (colour[k] * a + old[k] * b * (1.0 - a)) / total.max(1e-4) });
                    set(&mut out, x, y, mixed);
                }
            }
            drawn += 1;
        }
    }
    (out, drawn)
}

/// A stroke painted into the skin (the mouth line, the nose mark) scaled about `centre`:
/// `along` times its length across x, `across` times its thickness across y. The skin under it
/// is filled in from the four edges of the box `half` (texels each way) around it, which it
/// meets without a seam; texels outside the box keep their bytes.
pub fn rescale_mark(image: &Image, centre: Vec2, half: Vec2, along: f32, across: f32) -> Image {
    let mut out = image.clone();
    let (x0, x1) = ((centre.x - half.x).floor().max(0.0) as usize, ((centre.x + half.x).ceil() as usize).min(image.width - 1));
    let (y0, y1) = ((centre.y - half.y).floor().max(0.0) as usize, ((centre.y + half.y).ceil() as usize).min(image.height - 1));
    if x1 <= x0 + 2 || y1 <= y0 + 2 {
        return out;
    }
    // The skin without the mark: a Coons patch over the box's edges.
    let skin = |x: f32, y: f32| -> [f32; 4] {
        let (u, v) = (((x - x0 as f32) / (x1 - x0) as f32).clamp(0.0, 1.0), ((y - y0 as f32) / (y1 - y0) as f32).clamp(0.0, 1.0));
        let (xi, yi) = ((x.round() as usize).clamp(x0, x1), (y.round() as usize).clamp(y0, y1));
        let (top, bottom, left, right) = (rgba(image, xi, y0), rgba(image, xi, y1), rgba(image, x0, yi), rgba(image, x1, yi));
        let (a, b, c, d) = (rgba(image, x0, y0), rgba(image, x1, y0), rgba(image, x0, y1), rgba(image, x1, y1));
        std::array::from_fn(|k| {
            let vertical = top[k] + (bottom[k] - top[k]) * v;
            let sideways = left[k] + (right[k] - left[k]) * u;
            let corners = (a[k] * (1.0 - u) + b[k] * u) * (1.0 - v) + (c[k] * (1.0 - u) + d[k] * u) * v;
            vertical + sideways - corners
        })
    };
    // How far a texel differs from that skin, counting only what clearly stands out.
    let mark = |x: f32, y: f32| -> [f32; 3] {
        if x < x0 as f32 || x > x1 as f32 || y < y0 as f32 || y > y1 as f32 {
            return [0.0; 3];
        }
        let Some(c) = sample(image, x, y) else { return [0.0; 3] };
        let s = skin(x, y);
        let d: [f32; 3] = std::array::from_fn(|k| c[k] - s[k]);
        let size = (d[0].abs() + d[1].abs() + d[2].abs()) / 3.0;
        let keep = smooth(2.0, 7.0, size);
        d.map(|v| v * keep)
    };
    for y in y0..=y1 {
        for x in x0..=x1 {
            let from = Vec2::new(centre.x + (x as f32 - centre.x) / along.max(0.05), centre.y + (y as f32 - centre.y) / across.max(0.05));
            let s = skin(x as f32, y as f32);
            let d = mark(from.x, from.y);
            let old = rgba(image, x, y);
            set(&mut out, x, y, std::array::from_fn(|k| if k == 3 { old[3] } else { s[k] + d[k] }));
        }
    }
    out
}

/// Where a painted mark sits inside a box: the centroid of what stands out of the skin.
pub fn mark_centre(image: &Image, centre: Vec2, half: Vec2) -> Option<Vec2> {
    let (x0, x1) = ((centre.x - half.x).max(0.0) as usize, ((centre.x + half.x) as usize).min(image.width - 1));
    let (y0, y1) = ((centre.y - half.y).max(0.0) as usize, ((centre.y + half.y) as usize).min(image.height - 1));
    let mut values: Vec<f32> = Vec::new();
    for y in y0..=y1 {
        for x in x0..=x1 {
            values.push(luma(rgba(image, x, y)));
        }
    }
    values.sort_by(f32::total_cmp);
    let usual = *values.get(values.len() / 2)?;
    let (mut sum, mut weight) = (Vec2::ZERO, 0.0);
    for y in y0..=y1 {
        for x in x0..=x1 {
            let w = (usual - luma(rgba(image, x, y)) - 6.0).max(0.0);
            sum += Vec2::new(x as f32, y as f32) * w;
            weight += w;
        }
    }
    (weight > 1.0).then(|| sum / weight)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clear(width: usize, height: usize) -> Image {
        let mut image = Image::new(width, height, [255; 3]);
        for p in image.pixels.chunks_mut(4) {
            p[3] = 0;
        }
        image
    }

    fn paint(image: &mut Image, x: usize, y: usize, c: [u8; 4]) {
        let i = (y * image.width + x) * 4;
        image.pixels[i..i + 4].copy_from_slice(&c);
    }

    fn texel(image: &Image, x: usize, y: usize) -> [u8; 4] {
        let i = (y * image.width + x) * 4;
        [image.pixels[i], image.pixels[i + 1], image.pixels[i + 2], image.pixels[i + 3]]
    }

    /// Two eyes, VRoid-style: a dark band on the lower edge, grey above it.
    fn lid_lines() -> Image {
        let mut image = clear(128, 48);
        for x in (8..56).chain(72..120) {
            for y in 20..30 {
                paint(&mut image, x, y, [200, 200, 200, 255]);
            }
            for y in 30..34 {
                paint(&mut image, x, y, [20, 20, 20, 255]);
            }
        }
        image
    }

    #[test]
    fn the_lid_line_grows_upward_most_in_the_middle_and_nothing_else_changes() {
        let before = lid_lines();
        let (after, done) = lash(&before, 1.0, 0.0);
        assert_eq!(done.added.len(), 2);
        assert!(done.added.iter().all(|a| *a > 2.0), "{done:?}");
        let dark_rows = |image: &Image, x: usize| (0..48).filter(|&y| texel(image, x, y)[3] > 128 && texel(image, x, y)[0] < 60).count();
        // The middle of the first eye is thicker; its inner end barely.
        assert!(dark_rows(&after, 32) >= dark_rows(&before, 32) + 3, "{} {}", dark_rows(&after, 32), dark_rows(&before, 32));
        assert!(dark_rows(&after, 55) <= dark_rows(&before, 55) + 1);
        // Below the band, beside the eyes and above the growth nothing changed.
        for y in 0..48 {
            for x in 0..128 {
                if y >= 34 || x < 8 || (56..72).contains(&x) || x >= 120 || y < 12 {
                    assert_eq!(texel(&after, x, y), texel(&before, x, y), "texel {x},{y}");
                }
            }
        }
    }

    #[test]
    fn a_flick_leaves_the_outer_end_and_the_inner_end_is_untouched() {
        let before = lid_lines();
        let (after, done) = lash(&before, 0.0, 1.0);
        assert!(done.flick.iter().all(|f| *f > 4.0), "{done:?}");
        // The first eye's outer end is at x = 8: a dark stroke goes up from it, above the line,
        // where the line was grey or nothing was.
        let dark = |image: &Image, x: usize, y: usize| texel(image, x, y)[3] > 128 && texel(image, x, y)[0] < 100;
        let outside = (0..16).flat_map(|x| (0..30).map(move |y| (x, y))).filter(|&(x, y)| dark(&after, x, y)).count();
        assert!(outside > 3, "{outside}");
        // The second eye's outer end is at the far edge.
        let far = (112..128).flat_map(|x| (0..30).map(move |y| (x, y))).filter(|&(x, y)| dark(&after, x, y)).count();
        assert!(far > 3, "{far}");
        // The inner ends and the gap between the eyes stay as they were.
        for x in 48..80 {
            for y in 0..48 {
                assert_eq!(texel(&after, x, y), texel(&before, x, y));
            }
        }
    }

    #[test]
    fn darker_lashes_keep_their_transparent_texels() {
        let mut before = clear(16, 16);
        paint(&mut before, 4, 4, [180, 180, 180, 100]);
        let after = lashes_darker(&before, 1.0);
        assert!(texel(&after, 4, 4)[0] < 180 && texel(&after, 4, 4)[3] > 100);
        assert_eq!(texel(&after, 8, 8), texel(&before, 8, 8));
    }

    #[test]
    fn brows_thin_across_and_keep_their_length() {
        let mut before = clear(64, 32);
        for x in 10..50 {
            for y in 8..16 {
                paint(&mut before, x, y, [90, 60, 40, 255]);
            }
        }
        let after = squeeze_columns(&before, 0.5);
        let rows = |image: &Image, x: usize| (0..32).filter(|&y| texel(image, x, y)[3] > 128).count();
        assert_eq!(rows(&before, 30), 8);
        assert!((3..=5).contains(&rows(&after, 30)), "{}", rows(&after, 30));
        // As long as before.
        assert!(rows(&after, 10) > 0 && rows(&after, 49) > 0 && rows(&after, 9) == 0 && rows(&after, 50) == 0);
        // Columns without a stroke are untouched.
        for y in 0..32 {
            assert_eq!(texel(&after, 5, y), texel(&before, 5, y));
            assert_eq!(texel(&after, 60, y), texel(&before, 60, y));
        }
        let thicker = squeeze_columns(&before, 1.5);
        assert!(rows(&thicker, 30) >= 11, "{}", rows(&thicker, 30));
    }

    #[test]
    fn the_iris_ring_darkens_the_rim_only() {
        let mut before = clear(64, 64);
        for y in 0..64 {
            for x in 0..64 {
                let (dx, dy) = (x as f32 - 32.0, y as f32 - 32.0);
                if dx * dx + dy * dy <= 20.0 * 20.0 {
                    paint(&mut before, x, y, [120, 160, 220, 255]);
                }
            }
        }
        let after = iris_ring(&before, 1.0);
        assert!(texel(&after, 13, 32)[2] < 80, "{:?}", texel(&after, 13, 32));
        assert_eq!(texel(&after, 32, 32), texel(&before, 32, 32));
        assert_eq!(texel(&after, 26, 32), texel(&before, 26, 32));
        assert_eq!(texel(&after, 2, 2), texel(&before, 2, 2));
    }

    #[test]
    fn catch_lights_are_repainted_as_a_large_and_a_small_blob_on_each_iris() {
        // A speckle of dots on an iris centred at (32, 32), half axes 16 x 24.
        let mut before = clear(96, 64);
        for (x, y) in [(24, 18), (27, 20), (22, 22), (25, 16)] {
            paint(&mut before, x, y, [255, 250, 230, 255]);
        }
        paint(&mut before, 90, 60, [10, 200, 10, 255]);
        let iris = Iris { centre: Vec2::new(32.0, 32.0), half: Vec2::new(16.0, 24.0) };
        let (after, drawn) = highlights(&before, 1.0, 0.4, &[iris]);
        assert_eq!(drawn, 2);
        let opaque = |image: &Image, x0: usize, x1: usize, y0: usize, y1: usize| {
            (y0..y1).flat_map(|y| (x0..x1).map(move |x| (x, y))).filter(|&(x, y)| texel(image, x, y)[3] > 128).count()
        };
        // The main blob high on the side the dots were on, solid, and the smaller one low across.
        let main = opaque(&after, 16, 32, 8, 32);
        let small = opaque(&after, 32, 48, 32, 56);
        assert!(main > 40, "{main}");
        assert!(small > 4 && small < main / 2, "{small} {main}");
        assert!(texel(&after, 27, 23)[3] > 200);
        // Bigger with a larger scale.
        let (bigger, _) = highlights(&before, 1.6, 0.0, &[iris]);
        assert!(opaque(&bigger, 0, 96, 0, 64) > opaque(&after, 16, 32, 8, 32) * 2);
        // Away from the iris nothing changed.
        assert_eq!(texel(&after, 90, 60), texel(&before, 90, 60));
        assert_eq!(texel(&after, 80, 5), texel(&before, 80, 5));
    }

    #[test]
    fn a_painted_mouth_shortens_and_thins_inside_its_box() {
        let skin = [240u8, 200, 180, 255];
        let mut before = Image::new(96, 96, [240, 200, 180]);
        for x in 28..68 {
            for y in 47..50 {
                paint(&mut before, x, y, [150, 60, 50, 255]);
            }
        }
        let after = rescale_mark(&before, Vec2::new(48.0, 48.0), Vec2::new(30.0, 10.0), 0.5, 0.6);
        let close = |a: [u8; 4], b: [u8; 4]| (0..3).all(|k| (a[k] as i32 - b[k] as i32).abs() <= 3);
        // The ends are skin again; the middle is still the line.
        assert!(close(texel(&after, 30, 48), skin), "{:?}", texel(&after, 30, 48));
        assert!(texel(&after, 48, 48)[1] < 120, "{:?}", texel(&after, 48, 48));
        // Thinner: the line's top row is mostly skin now.
        let dark = |image: &Image| (40..56).flat_map(|y| (28..68).map(move |x| (x, y))).filter(|&(x, y)| texel(image, x, y)[1] < 150).count();
        assert!(dark(&after) * 3 < dark(&before), "{} {}", dark(&after), dark(&before));
        // Outside the box nothing changed.
        for y in 0..96 {
            for x in 0..96 {
                if !(17..=79).contains(&x) || !(37..=59).contains(&y) {
                    assert_eq!(texel(&after, x, y), texel(&before, x, y));
                }
            }
        }
    }
}
