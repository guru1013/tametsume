//! The face as the game draws it, judged from its own pictures. Bones and skin weights cannot
//! tell an eye that does not close from a lid drawn over it, a brow broken into dashes from one
//! under the fringe, or teeth showing through the lip. The game renders, per expression and per
//! angle round the head, the frame as drawn and an ID picture with each part of the face in a
//! flat colour (`skin`, `sclera`, `iris`, `brow`, `mouth`, `teeth`, `hair`, `outline`, ...),
//! with the hair shown and hidden; this lays the parts over the frame and measures them.

use crate::check::Issue;
use crate::xray::{categories, grow, load, Picture};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// A connected patch of eye white (or iris) this many pixels or more, with the eye meant shut.
pub const OPEN_EYE_PX: usize = 4;
/// Teeth this far (px) from the mouth are drawn on the skin.
pub const TEETH_MARGIN: usize = 2;
/// A hole through the face to the background this big (px).
pub const HOLE_PX: usize = 4;
/// All channels at least this bright: a highlight, measured per part.
pub const BRIGHT: u8 = 253;

#[derive(Deserialize, Clone, Debug)]
pub struct Probe {
    pub categories: BTreeMap<String, [u8; 3]>,
    pub shots: Vec<Shot>,
}

#[derive(Deserialize, Clone, Debug)]
pub struct Shot {
    pub expression: String,
    /// Degrees round the head from the front, positive to her left.
    #[serde(default)]
    pub angle: f32,
    /// `real` (as the game draws it), `no_hair` (the hair hidden), or any name of the game's.
    #[serde(default = "real")]
    pub cut: String,
    /// How shut the expression means the eyes to be, 0 open to 1 shut.
    #[serde(default)]
    pub closed: f32,
    /// Eyes left out on purpose (`left`, `right`): a wink, a fringe over one eye.
    #[serde(default)]
    pub covered: Vec<String>,
    pub render: String,
    pub id: String,
}

fn real() -> String {
    "real".into()
}

/// Connected patches of `mask` (4-neighbour): pixel lists.
fn patches(mask: &[bool], w: usize, h: usize) -> Vec<Vec<usize>> {
    let mut seen = vec![false; mask.len()];
    let mut out = Vec::new();
    for start in 0..mask.len() {
        if !mask[start] || seen[start] {
            continue;
        }
        let mut stack = vec![start];
        seen[start] = true;
        let mut patch = Vec::new();
        while let Some(i) = stack.pop() {
            patch.push(i);
            let (x, y) = (i % w, i / w);
            let mut next = |j: usize| {
                if mask[j] && !seen[j] {
                    seen[j] = true;
                    stack.push(j);
                }
            };
            if x > 0 { next(i - 1) }
            if x + 1 < w { next(i + 1) }
            if y > 0 { next(i - w) }
            if y + 1 < h { next(i + w) }
        }
        out.push(patch);
    }
    out
}

pub struct Judged {
    pub summary: Value,
    pub issues: Vec<Issue>,
    pub sheet: Option<crate::preview::Image>,
}

pub fn judge(probe_file: &Path) -> Result<Judged, String> {
    let text = std::fs::read_to_string(probe_file).map_err(|e| format!("{}: {e}", probe_file.display()))?;
    let probe: Probe = serde_json::from_str(&text).map_err(|e| format!("{}: {e}", probe_file.display()))?;
    let dir: PathBuf = probe_file.parent().map(Path::to_path_buf).unwrap_or_default();
    let names: Vec<&String> = probe.categories.keys().collect();
    let colours: Vec<[u8; 3]> = probe.categories.values().copied().collect();
    let find = |name: &str| names.iter().position(|n| n.as_str() == name);
    let mut issues = Vec::new();
    let mut shots = Vec::new();
    let mut columns = Vec::new();
    for shot in &probe.shots {
        let label = format!("{} {:.0} {}", shot.expression, shot.angle, shot.cut);
        let (render, id): (Picture, Picture) = (load(&dir.join(&shot.render))?, load(&dir.join(&shot.id))?);
        if (render.w, render.h) != (id.w, id.h) {
            return Err(format!("{label}: the render and the ID picture are not the same size"));
        }
        let (w, h) = (id.w, id.h);
        let cat = categories(&id, &colours);
        let is = |k: Option<usize>| -> Vec<bool> { cat.iter().map(|c| k.is_some() && *c == k).collect() };
        let mut out = serde_json::Map::new();
        // Each part: its pixels, and its brightest patch in the render.
        let mut parts = serde_json::Map::new();
        for (k, name) in names.iter().enumerate() {
            let own = is(Some(k));
            let bright: Vec<bool> = (0..w * h).map(|i| own[i] && render.rgb[i * 3..i * 3 + 3].iter().all(|c| *c >= BRIGHT)).collect();
            let largest = patches(&bright, w, h).iter().map(Vec::len).max().unwrap_or(0);
            parts.insert(name.to_string(), json!({ "pixels": own.iter().filter(|b| **b).count(), "bright_px": bright.iter().filter(|b| **b).count(), "largest_bright_patch": largest }));
        }
        out.insert("parts".into(), Value::Object(parts));
        // Eyes meant shut: no patch of white or iris left between the lids.
        if shot.closed >= 0.99 {
            let eye: Vec<bool> = (0..w * h).map(|i| [find("sclera"), find("iris")].iter().any(|k| k.is_some() && cat[i] == *k)).collect();
            let open: Vec<Vec<usize>> = patches(&eye, w, h)
                .into_iter()
                .filter(|p| p.len() >= OPEN_EYE_PX)
                // A covered eye is the one on its side of the picture (her left is the picture's right, seen from the front).
                .filter(|p| {
                    let x = p.iter().map(|i| i % w).sum::<usize>() as f32 / p.len() as f32;
                    let side = if x > w as f32 / 2.0 { "left" } else { "right" };
                    !shot.covered.iter().any(|c| c == side)
                })
                .collect();
            if !open.is_empty() {
                let sizes: Vec<String> = open.iter().map(|p| p.len().to_string()).collect();
                issues.push(Issue {
                    level: "warning",
                    code: "eye_open_when_closed",
                    t: 0.0,
                    message: format!("{label}: the eyes are meant shut, and {} px of eye white or iris show between the lids (patches of {} px). The lid's shape does not reach the eye as it now sits: move the closing shape with the eye, or close it further", open.iter().map(Vec::len).sum::<usize>(), sizes.join(", ")),
                });
            }
            out.insert("open_eye_px".into(), json!(open.iter().map(Vec::len).sum::<usize>()));
        }
        // Teeth drawn away from the mouth: through the lip or on the skin.
        if let (Some(t), Some(m)) = (find("teeth"), find("mouth")) {
            let near_mouth = grow(&is(Some(m)), w, h, TEETH_MARGIN);
            let teeth = is(Some(t));
            let stray: Vec<bool> = (0..w * h).map(|i| teeth[i] && !near_mouth[i]).collect();
            let leaks: Vec<usize> = patches(&stray, w, h).iter().map(Vec::len).filter(|n| *n >= 2).collect();
            if !leaks.is_empty() {
                issues.push(Issue {
                    level: "warning",
                    code: "teeth_leak",
                    t: 0.0,
                    message: format!("{label}: {} patches of teeth ({} px) drawn more than {TEETH_MARGIN} px from the mouth: they show through the lips or the cheek. Keep the teeth behind the lips at this angle, or hide them in this expression", leaks.len(), leaks.iter().sum::<usize>()),
                });
            }
            out.insert("stray_teeth_px".into(), json!(leaks.iter().sum::<usize>()));
        }
        // Holes through the face: background closed in by the face (a lip gap open to the sky).
        let none: Vec<bool> = cat.iter().map(Option::is_none).collect();
        let holes: Vec<usize> = patches(&none, w, h)
            .into_iter()
            .filter(|p| p.iter().all(|i| i % w > 0 && i % w + 1 < w && i / w > 0 && i / w + 1 < h))
            .map(|p| p.len())
            .filter(|n| *n >= HOLE_PX)
            .collect();
        if !holes.is_empty() {
            issues.push(Issue {
                level: "warning",
                code: "face_hole",
                t: 0.0,
                message: format!("{label}: the background shows through the face in {} places ({} px): a gap between the lips or the eyelids that opens onto nothing. Close the gap with the inner mouth or the lid", holes.len(), holes.iter().sum::<usize>()),
            });
        }
        out.insert("holes_px".into(), json!(holes.iter().sum::<usize>()));
        // The brows: how many pieces, how long each, and whether the hair or nothing parts them.
        if let Some(b) = find("brow") {
            let brow = is(Some(b));
            let mut pieces: Vec<(usize, usize, usize, f32)> = patches(&brow, w, h)
                .into_iter()
                .filter(|p| p.len() >= 2)
                .map(|p| {
                    let xs = p.iter().map(|i| i % w);
                    let (lo, hi) = (xs.clone().min().unwrap(), xs.max().unwrap());
                    let y = p.iter().map(|i| i / w).sum::<usize>() as f32 / p.len() as f32;
                    (lo, hi, p.len(), y)
                })
                .collect();
            pieces.sort_by_key(|p| p.0);
            // The widest gap is the one between the two brows.
            let widest = pieces.windows(2).enumerate().max_by_key(|(_, p)| p[1].0.saturating_sub(p[0].1)).map(|(k, _)| k);
            let mut broken = 0;
            for (k, pair) in pieces.windows(2).enumerate() {
                let (a, b2) = (pair[0], pair[1]);
                if Some(k) == widest || b2.0 <= a.1 + 1 || b2.0 - a.1 > w / 6 {
                    continue;
                }
                let y = ((a.3 + b2.3) / 2.0).round() as usize;
                let between: Vec<Option<usize>> = (a.1 + 1..b2.0).map(|x| cat[y.min(h - 1) * w + x]).collect();
                let hair = between.iter().filter(|c| find("hair").is_some() && **c == find("hair")).count();
                if hair * 2 < between.len() {
                    broken += 1;
                }
            }
            if broken > 0 {
                issues.push(Issue {
                    level: "hint",
                    code: "brow_broken",
                    t: 0.0,
                    message: format!("{label}: a brow is drawn in pieces ({} gaps with skin, not hair, between them): too thin a brow reads as a dotted line. Thicken it or its outline", broken),
                });
            }
            out.insert("brow_pieces".into(), json!(pieces.iter().map(|p| json!({ "from_x": p.0, "to_x": p.1, "px": p.2 })).collect::<Vec<_>>()));
        }
        // From the side: the profile's front edge per row and its landmarks.
        if shot.angle.abs() >= 80.0 {
            out.insert("profile".into(), profile(&cat, w, h, find("skin"), find("hair")));
        }
        shots.push(json!({ "shot": label, "expression": shot.expression, "angle": shot.angle, "cut": shot.cut, "measures": out }));
        // The frame with each part's edge drawn over it.
        let mut over = crate::preview::Image::from_rgb(w, h, render.rgb.clone());
        for i in 0..w * h {
            let (x, y) = (i % w, i / w);
            let edge = cat[i].is_some() && [(x > 0).then(|| i - 1), (x + 1 < w).then(|| i + 1), (y > 0).then(|| i - w), (y + 1 < h).then(|| i + w)].iter().flatten().any(|j| cat[*j] != cat[i]);
            if edge {
                over.rgb[i * 3..i * 3 + 3].copy_from_slice(&colours[cat[i].unwrap()]);
            }
        }
        columns.push((label, crate::preview::Image::from_rgb(w, h, render.rgb.clone()), over));
    }
    let sheet = (!columns.is_empty()).then(|| crate::preview::pairs_sheet(&columns));
    Ok(Judged { summary: json!({ "shots": shots, "categories": names }), issues, sheet })
}

/// The face's front edge per row, seen from the side, and the brow, glabella, nose tip, lips and
/// chin on it: pixels forward of the face's back, for comparing with the art.
fn profile(cat: &[Option<usize>], w: usize, h: usize, skin: Option<usize>, hair: Option<usize>) -> Value {
    let Some(skin) = skin else { return json!(null) };
    let rows: Vec<usize> = (0..h).filter(|y| (0..w).any(|x| cat[y * w + x] == Some(skin))).collect();
    if rows.len() < 5 {
        return json!(null);
    }
    // The face looks the way its skin reaches further than its hair.
    let mean = |k: Option<usize>| {
        let xs: Vec<usize> = (0..w * h).filter(|i| k.is_some() && cat[*i] == k).map(|i| i % w).collect();
        if xs.is_empty() { w as f32 / 2.0 } else { xs.iter().sum::<usize>() as f32 / xs.len() as f32 }
    };
    let right = mean(Some(skin)) >= mean(hair);
    let front: Vec<(usize, f32)> = rows
        .iter()
        .map(|&y| {
            let xs = (0..w).filter(|x| cat[y * w + x] == Some(skin));
            let edge = if right { xs.max().unwrap() as f32 } else { w as f32 - 1.0 - xs.min().unwrap() as f32 };
            (y, edge)
        })
        .collect();
    let (top, bottom) = (front[0].0, front[front.len() - 1].0);
    let span = (bottom - top).max(1) as f32;
    let best = |from: f32, to: f32, most: bool| {
        front
            .iter()
            .filter(|(y, _)| { let s = (*y - top) as f32 / span; s >= from && s <= to })
            .max_by(|a, b| if most { a.1.total_cmp(&b.1) } else { b.1.total_cmp(&a.1) })
            .map(|(y, x)| json!({ "row": y, "forward_px": x.round() }))
    };
    // Shares of the face's height where each mark is sought.
    let nose = best(0.35, 0.7, true);
    let nose_row = nose.as_ref().and_then(|n| n["row"].as_u64()).unwrap_or(0) as f32;
    let at = (nose_row - top as f32) / span;
    json!({
        "faces": if right { "right" } else { "left" },
        "brow": best(0.1, at - 0.12, true),
        "glabella": best(0.15, at - 0.05, false),
        "nose_tip": nose,
        "lips": best(at + 0.08, 0.9, true),
        "chin": best(0.85, 1.0, true),
        "rows": front.iter().step_by(2).map(|(y, x)| [*y as f32, x.round()]).collect::<Vec<_>>(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preview::Image;

    const SKIN: [u8; 3] = [255, 200, 180];
    const SCLERA: [u8; 3] = [255, 255, 255];
    const BROW: [u8; 3] = [80, 40, 20];
    const HAIR: [u8; 3] = [120, 60, 200];
    const MOUTH: [u8; 3] = [200, 0, 0];
    const TEETH: [u8; 3] = [0, 255, 255];

    fn picture(paint: impl Fn(usize, usize) -> [u8; 3]) -> Image {
        Image::from_rgb(64, 64, (0..64 * 64).flat_map(|i| paint(i % 64, i / 64)).collect())
    }

    fn face(x: usize, y: usize, shut: bool, gap: bool, teeth_out: bool, dashed: bool) -> [u8; 3] {
        let inside = (16..48).contains(&x) && (10..58).contains(&y);
        if !inside {
            return [0, 0, 0];
        }
        if y < 16 {
            return HAIR;
        }
        if (20..30).contains(&x) && y == 22 && !(dashed && (x == 23 || x == 26)) {
            return BROW;
        }
        if (34..44).contains(&x) && y == 22 {
            return BROW;
        }
        if !shut && (y == 28 || y == 29) && ((21..28).contains(&x) || (36..43).contains(&x)) {
            return SCLERA;
        }
        if shut && (y == 28 || y == 29) && (21..24).contains(&x) {
            return SCLERA; // a sliver of white left under the lid, 6 px
        }
        if (28..36).contains(&x) && (44..47).contains(&y) {
            return if gap && y == 45 && (30..34).contains(&x) { [0, 0, 0] } else { MOUTH };
        }
        if teeth_out && (40..43).contains(&x) && (40..42).contains(&y) {
            return TEETH;
        }
        SKIN
    }

    #[test]
    fn eyes_teeth_holes_and_brows_are_read_from_the_parts() {
        let dir = std::env::temp_dir().join("tametsume-face-test");
        std::fs::create_dir_all(&dir).unwrap();
        let save = |name: &str, image: Image| image.save(&dir.join(name)).unwrap();
        save("open.png", picture(|x, y| face(x, y, false, false, false, false)));
        save("shut.png", picture(|x, y| face(x, y, true, false, false, false)));
        save("bad.png", picture(|x, y| face(x, y, false, true, true, true)));
        let probe = json!({
            "categories": { "skin": SKIN, "sclera": SCLERA, "brow": BROW, "hair": HAIR, "mouth": MOUTH, "teeth": TEETH },
            "shots": [
                { "expression": "neutral", "angle": 0, "render": "open.png", "id": "open.png" },
                { "expression": "blink", "angle": 0, "closed": 1.0, "render": "shut.png", "id": "shut.png" },
                { "expression": "wink", "angle": 0, "closed": 1.0, "covered": ["right"], "render": "shut.png", "id": "shut.png" },
                { "expression": "grin", "angle": 0, "render": "bad.png", "id": "bad.png" }
            ]
        });
        let file = dir.join("face.json");
        std::fs::write(&file, probe.to_string()).unwrap();
        let judged = judge(&file).unwrap();
        let of = |shot: &str| judged.issues.iter().filter(|i| i.message.starts_with(shot)).map(|i| i.code).collect::<Vec<_>>();
        assert!(of("neutral 0").is_empty(), "{:?}", judged.issues);
        assert_eq!(of("blink 0"), ["eye_open_when_closed"]);
        assert!(of("wink 0").is_empty(), "the covered eye is the wink's");
        assert_eq!(of("grin 0"), ["teeth_leak", "face_hole", "brow_broken"]);
        assert!(judged.issues.iter().any(|i| i.code == "brow_broken" && i.message.contains("2 gaps")), "{:?}", judged.issues);
        assert_eq!(judged.summary["shots"][1]["measures"]["open_eye_px"], 6);
        assert_eq!(judged.summary["shots"][0]["measures"]["parts"]["sclera"]["bright_px"], 28);
    }

    #[test]
    fn the_profile_finds_the_nose_tip_lips_and_chin_on_the_face_edge() {
        // Seen from her left, facing the picture's right: a face edge at x = 40, the nose out to
        // 46 at rows 30..33, lips to 42 at 40..42, chin to 41 at 48..50; hair behind.
        let mut cat = vec![None; 64 * 64];
        for y in 10..52 {
            let edge = match y {
                30..=33 => 46,
                40..=42 => 42,
                48..=50 => 41,
                _ => 40,
            };
            for x in 20..edge {
                cat[y * 64 + x] = Some(0);
            }
            for x in 12..20 {
                cat[y * 64 + x] = Some(1);
            }
        }
        let p = profile(&cat, 64, 64, Some(0), Some(1));
        assert_eq!(p["faces"], "right");
        assert!((30..=33).contains(&p["nose_tip"]["row"].as_u64().unwrap()), "{p}");
        assert_eq!(p["nose_tip"]["forward_px"], 45.0);
        assert!((40..=42).contains(&p["lips"]["row"].as_u64().unwrap()), "{p}");
        assert_eq!(p["chin"]["forward_px"], 40.0, "{p}");
    }
}
