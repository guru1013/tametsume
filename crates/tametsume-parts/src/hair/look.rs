//! Whether the hair has a value structure inside its outline: lit lock bodies, darker creases
//! between them and a highlight, or one flat fill that reads as a cutout however it stands off
//! the head. Measured on the hair drawn alone from behind, as the review sheet draws it, at
//! sheet size and at the size a game draws the whole character.

use super::geo::Head;
use crate::{Part, Wearer};
use glam::vec3;
use tametsume_character::render::{Renderer, View};

/// The scale the shared sheet draws models at (`output::model`).
const SCALE: f32 = 2.5;
/// Sheet size, pixels square, and the height of the whole character at game size.
pub const SHEET: usize = 480;
pub const GAME: usize = 50;
/// How much darker (luma, 0 to 255) the hair must get between two lit places along a row for
/// them to count as two locks.
const CREASE: f32 = 10.0;

/// The least spread of luma inside the hair from behind, at sheet size and at game size. Anime
/// hair is drawn in at least three values (lit lock, turned side or crease, highlight) about a
/// tenth of the range apart; one flat fill with its outlines spreads under 15. The dark presets
/// before this read 8 to 14.
pub const SPREAD_LEAST: [f32; 2] = [25.0, 15.0];
/// Where the row across the back crosses a mass at least this wide (head heights), at sheet
/// size its shading alone must show this many lit locks: anime long hair shows four to six
/// across the back; one flat fill shows one. The presets before the grooves read 6.
pub const MASS_WIDE: f32 = 0.5;
pub const LOCKS_LEAST: usize = 4;

/// The inside of the hair seen from behind.
#[derive(Debug, Clone, Copy, Default)]
pub struct Contrast {
    /// The spread of luma (0 to 255) inside the hair, 10th to 90th percentile: at sheet size,
    /// and at game size; `None` where too little hair shows from behind to tell (a thin braid
    /// on a broad back at game size).
    pub spread: [Option<f32>; 2],
    /// Lit locks with a darker crease between them along a level row across the middle of the
    /// back (a head height below the middle of the head), in the shading alone (no outlines), at
    /// sheet size and game size; `None` where no hair crosses that row.
    pub locks: [Option<usize>; 2],
    /// How wide (head heights) the hair is along that row.
    pub width: [Option<f32>; 2],
}

fn luma(c: [u8; 3]) -> f32 {
    0.299 * c[0] as f32 + 0.587 * c[1] as f32 + 0.114 * c[2] as f32
}

/// Lit places along a row with a dip of `CREASE` between each two: hysteresis on the luma.
pub fn count_locks(row: &[f32]) -> usize {
    if row.is_empty() {
        return 0;
    }
    let (mut count, mut low, mut high, mut rising) = (1, row[0], row[0], true);
    for &v in row {
        if rising {
            high = high.max(v);
            if v < high - CREASE {
                rising = false;
                low = v;
            }
        } else {
            low = low.min(v);
            if v > low + CREASE {
                rising = true;
                count += 1;
                high = v;
            }
        }
    }
    count
}

/// Luma inside the hair at one view size, and the row across the middle of the back.
fn sample(renderer: &Renderer, view: &View, row_y: usize) -> (Vec<f32>, Vec<f32>) {
    let big = View { width: view.width * 3, height: view.height * 3, ..*view };
    let bare = renderer.draw(&big, |_| true, false);
    let mask: Vec<bool> = bare.pixels.iter().map(|p| p.part.is_some()).collect();
    let image = renderer.picture(view);
    // The shading alone, without the outline pass: the locks along the row are told by how the
    // light falls across them, not by the lines drawn between them.
    let shaded = |x: usize, y: usize| {
        let mut sum = 0.0;
        for dy in 0..3 {
            for dx in 0..3 {
                sum += luma(bare.image.get(x * 3 + dx, y * 3 + dy));
            }
        }
        sum / 9.0
    };
    let inside = |x: usize, y: usize| (0..3).all(|dy| (0..3).all(|dx| mask[(y * 3 + dy) * big.width + x * 3 + dx]));
    let mut all = Vec::new();
    for y in 0..view.height {
        for x in 0..view.width {
            if inside(x, y) {
                all.push(luma(image.get(x, y)));
            }
        }
    }
    // The longest run of hair along the row: the back's mass, not a stray lock beside it.
    let mut best: Vec<f32> = Vec::new();
    let mut run = Vec::new();
    if row_y < view.height {
        for x in 0..view.width {
            if inside(x, row_y) {
                run.push(shaded(x, row_y));
            } else {
                if run.len() > best.len() {
                    best = std::mem::take(&mut run);
                }
                run.clear();
            }
        }
    }
    if run.len() > best.len() {
        best = run;
    }
    (all, best)
}

fn spread(values: &mut [f32]) -> Option<f32> {
    if values.len() < 20 {
        return None;
    }
    values.sort_by(f32::total_cmp);
    Some(values[values.len() * 9 / 10] - values[values.len() / 10])
}

/// The warning for a hair whose inside is one flat value, if it is.
pub fn issue(c: &Contrast) -> Option<crate::Issue> {
    if let (Some(locks), Some(wide)) = (c.locks[0], c.width[0])
        && wide >= MASS_WIDE
        && locks < LOCKS_LEAST
    {
        return Some(crate::Issue { level: "warning", code: "hair_inner_contrast", message: format!("across the middle of the back the shading shows {locks} lock(s) over {wide:.2} head heights (want {LOCKS_LEAST}): one flat mass; give the back more `clumps` so lit lock bodies and creases alternate") });
    }
    let (flat, spread) = (0..2).find_map(|k| c.spread[k].filter(|&s| s < SPREAD_LEAST[k]).map(|s| (k, s)))?;
    let at = ["sheet", "game"][flat];
    Some(crate::Issue { level: "warning", code: "hair_inner_contrast", message: format!("inside its outline the hair is one flat value from behind: its tones spread {spread:.0} of 255 at {at} size (want {:.0}): lift `color` off black keeping its hue, so the lit locks, the shade and the highlight read apart", SPREAD_LEAST[flat]) })
}

/// The hair's inner contrast from behind; `None` without hair to look at.
pub fn inner_contrast(part: &Part, wearer: &Wearer) -> Option<Contrast> {
    if part.pieces.iter().all(|p| p.indices.is_empty()) {
        return None;
    }
    let head = Head::new(wearer);
    let model = crate::output::model(part, wearer, false);
    let renderer = Renderer::new(&model);
    let row_world = head.centre.y - head.size;
    let mut out = Contrast::default();
    // Sheet size: framed on the hair, from the top of the head down to the lowest hair (at most
    // two and a half head heights below the middle of the head).
    let low = part.pieces.iter().flat_map(|p| p.positions.iter()).map(|p| p.y).fold(f32::MAX, f32::min).max(head.centre.y - head.size * 2.5);
    let top = head.centre.y + head.size * 0.7;
    let middle = (top + low.min(head.centre.y - head.size * 0.8)) / 2.0;
    let half = (top - low.min(head.centre.y - head.size * 0.8)) / 2.0 * 1.08;
    // Game size: the whole character this many pixels tall.
    let tall = wearer.height();
    for (k, (size, centre, half)) in [(SHEET, middle, half), (GAME, tall / 2.0, tall / 2.0 * 1.04)].into_iter().enumerate() {
        let view = View { target: vec3(0.0, centre, -head.centre.z) * SCALE, half: half * SCALE, light: (-55.0, 25.0), ..View::face(180.0, size, size) };
        let row = ((0.5 - (row_world - centre) / half / 2.0) * size as f32).round().max(0.0) as usize;
        let (mut all, line) = sample(&renderer, &view, row);
        out.spread[k] = spread(&mut all);
        out.locks[k] = (line.len() >= 3).then(|| count_locks(&line));
        out.width[k] = (line.len() >= 3).then(|| line.len() as f32 * 2.0 * half / size as f32 / head.size);
    }
    Some(out)
}
