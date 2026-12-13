//! The game's see-through pass, judged from its own pictures. A character drawn behind a wall
//! by a pass of its own (a silhouette, an x-ray tint) cannot be judged on the plain sheet: the
//! game's materials, outlines and draw order decide what shows. The game takes, from one camera
//! at one tick, the frame with the pass on and with it off, and an ID picture with each part of
//! the character in a flat colour of its category; with a wall between the camera and the
//! character, and without. The pass's own pixels are where on and off differ, whatever colour it
//! draws in: a cyan cloth is not a fault, a pass drawing where nothing hides it is.

use crate::check::Issue;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// A pixel the pass changes by more than this (0..255, the largest channel) is the pass's.
pub const DRAWN: u8 = 12;
/// Changed by more than this and up to `DRAWN`: a blended pixel, reported on its own.
pub const FAINT: u8 = 4;
/// A category behind a wall drawn by the pass over less than this share of it has a gap.
pub const COVER: f32 = 0.9;
/// Pass pixels this far (px) from every category's own are drawn where nothing is.
pub const MARGIN: usize = 3;

#[derive(Deserialize, Clone, Debug)]
pub struct Probe {
    /// Each category's flat colour in the ID pictures: `body`, `clothing`, `prop`, `outline`, and
    /// any of the game's own. Pixels of none are background.
    pub categories: BTreeMap<String, [u8; 3]>,
    /// Categories the pass leaves out on purpose (a glowing effect, a sheer cloth): not counted
    /// as gaps, still counted when the pass draws them without a wall.
    #[serde(default)]
    pub excluded: Vec<String>,
    pub shots: Vec<Shot>,
}

#[derive(Deserialize, Clone, Debug)]
pub struct Shot {
    pub tick: usize,
    #[serde(default)]
    pub camera: String,
    /// The wall's distance from the camera, m; absent: no wall.
    #[serde(default)]
    pub wall: Option<f32>,
    /// The frame with the pass, without it, and the ID picture, as PNG files beside the probe.
    pub on: String,
    pub off: String,
    pub id: String,
    /// The ticks the bones and the skin were last updated for, when the game knows them: a shot
    /// whose two clocks differ is held, not judged.
    #[serde(default)]
    pub bones_tick: Option<usize>,
    #[serde(default)]
    pub skin_tick: Option<usize>,
}

pub(crate) struct Picture {
    pub(crate) w: usize,
    pub(crate) h: usize,
    pub(crate) rgb: Vec<u8>,
}

pub(crate) fn load(path: &Path) -> Result<Picture, String> {
    let file = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut decoder = png::Decoder::new(std::io::BufReader::new(file));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().map_err(|e| format!("{}: {e}", path.display()))?;
    let mut buf = vec![0; reader.output_buffer_size().ok_or("too large")?];
    let info = reader.next_frame(&mut buf).map_err(|e| format!("{}: {e}", path.display()))?;
    let channels = info.color_type.samples();
    let (w, h) = (info.width as usize, info.height as usize);
    let mut rgb = Vec::with_capacity(w * h * 3);
    for px in buf[..w * h * channels].chunks(channels) {
        match channels {
            1 | 2 => rgb.extend([px[0]; 3]),
            _ => rgb.extend(&px[..3]),
        }
    }
    Ok(Picture { w, h, rgb })
}

/// The category of each pixel of an ID picture (an index into `names`), or none.
pub(crate) fn categories(id: &Picture, colours: &[[u8; 3]]) -> Vec<Option<usize>> {
    id.rgb
        .chunks(3)
        .map(|p| {
            colours
                .iter()
                .enumerate()
                .map(|(k, c)| (k, (0..3).map(|i| (p[i] as i32 - c[i] as i32).abs()).max().unwrap()))
                .filter(|(_, d)| *d <= 10)
                .min_by_key(|(_, d)| *d)
                .map(|(k, _)| k)
        })
        .collect()
}

/// Every pixel within `r` of one that is set.
pub(crate) fn grow(mask: &[bool], w: usize, h: usize, r: usize) -> Vec<bool> {
    let mut out = mask.to_vec();
    for y in 0..h {
        for x in 0..w {
            if mask[y * w + x] {
                for yy in y.saturating_sub(r)..(y + r + 1).min(h) {
                    for xx in x.saturating_sub(r)..(x + r + 1).min(w) {
                        out[yy * w + xx] = true;
                    }
                }
            }
        }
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
    let mut issues = Vec::new();
    let mut shots = Vec::new();
    let mut columns = Vec::new();
    for shot in &probe.shots {
        let label = format!("tick {} {}{}", shot.tick, shot.camera, shot.wall.map_or(String::new(), |d| format!(" wall {d} m")));
        if let (Some(b), Some(s)) = (shot.bones_tick, shot.skin_tick) {
            if b != s {
                issues.push(Issue { level: "hint", code: "xray_clock", t: shot.tick as f32 / 60.0, message: format!("{label}: the bones are of tick {b} and the skin of tick {s}; the shot is held, not judged. Take it after both are updated") });
                shots.push(json!({ "shot": label, "held": "the bones and the skin are of different ticks" }));
                continue;
            }
        }
        let (on, off, id) = (load(&dir.join(&shot.on))?, load(&dir.join(&shot.off))?, load(&dir.join(&shot.id))?);
        if (on.w, on.h) != (off.w, off.h) || (on.w, on.h) != (id.w, id.h) {
            return Err(format!("{label}: the three pictures are not the same size"));
        }
        let (w, h) = (on.w, on.h);
        let cat = categories(&id, &colours);
        let change: Vec<u8> = on.rgb.chunks(3).zip(off.rgb.chunks(3)).map(|(a, b)| (0..3).map(|i| a[i].abs_diff(b[i])).max().unwrap()).collect();
        let drawn: Vec<bool> = change.iter().map(|c| *c > DRAWN).collect();
        let faint = change.iter().filter(|c| **c > FAINT && **c <= DRAWN).count();
        let near = grow(&cat.iter().map(Option::is_some).collect::<Vec<_>>(), w, h, MARGIN);
        let mut per = serde_json::Map::new();
        let mut gaps = Vec::new();
        for (k, name) in names.iter().enumerate() {
            let own = cat.iter().filter(|c| **c == Some(k)).count();
            let hit = cat.iter().zip(&drawn).filter(|(c, d)| **c == Some(k) && **d).count();
            per.insert(name.to_string(), json!({ "pixels": own, "drawn": hit, "share": if own > 0 { (hit as f32 / own as f32 * 1000.0).round() / 1000.0 } else { 0.0 } }));
            if shot.wall.is_some() && own > 0 && !probe.excluded.contains(name) && (hit as f32) < COVER * own as f32 {
                gaps.push(format!("{name} {:.0}% of {own} px", hit as f32 / own as f32 * 100.0));
            }
        }
        let outside = drawn.iter().zip(&near).filter(|(d, n)| **d && !**n).count();
        let total = drawn.iter().filter(|d| **d).count();
        let silhouette = cat.iter().filter(|c| c.is_some()).count();
        match shot.wall {
            None if total > 0 => {
                let on_what: Vec<String> = names.iter().enumerate().filter_map(|(k, n)| {
                    let hit = cat.iter().zip(&drawn).filter(|(c, d)| **c == Some(k) && **d).count();
                    (hit > 0).then(|| format!("{n} {hit} px"))
                }).collect();
                issues.push(Issue {
                    level: "warning",
                    code: "xray_without_wall",
                    t: shot.tick as f32 / 60.0,
                    message: format!("{label}: with nothing in front, the see-through pass draws {total} px ({}{} outside every part): it shows through the character's own surfaces. Mask the pass by the parts that hide it (outlines and two-sided cloth too)", on_what.join(", "), if outside > 0 { format!(", {outside}") } else { ", none".into() }),
                });
            }
            Some(_) if total == 0 => issues.push(Issue {
                level: "error",
                code: "xray_probe_failed",
                t: shot.tick as f32 / 60.0,
                message: format!("{label}: behind the wall the pass draws nothing: the pass is off or the wall is missing, so this shot judges nothing"),
            }),
            Some(_) => {
                if !gaps.is_empty() {
                    issues.push(Issue {
                        level: "warning",
                        code: "xray_gap",
                        t: shot.tick as f32 / 60.0,
                        message: format!("{label}: behind the wall the pass draws only {}: those parts vanish behind it. Put their materials in the pass, or exclude them on purpose", gaps.join(", ")),
                    });
                }
                if outside as f32 > 0.02 * silhouette as f32 {
                    issues.push(Issue {
                        level: "warning",
                        code: "xray_excess",
                        t: shot.tick as f32 / 60.0,
                        message: format!("{label}: behind the wall the pass draws {outside} px more than {MARGIN} px from every part of the character ({:.0}% of its {silhouette} px): the pass spreads past the silhouette (an outline or an effect's own mask)", outside as f32 / silhouette.max(1) as f32 * 100.0),
                    });
                }
            }
            None => {}
        }
        shots.push(json!({ "shot": label, "tick": shot.tick, "camera": shot.camera, "wall_m": shot.wall, "silhouette_px": silhouette, "drawn_px": total, "faint_px": faint, "outside_px": outside, "categories": per }));
        // The mask: green where the pass draws on a part, red where a part behind the wall has no
        // pass, magenta where it draws on nothing; the frame darkened beneath.
        let mut mask = crate::preview::Image::blank(w, h);
        for i in 0..w * h {
            let base = [on.rgb[i * 3] / 3, on.rgb[i * 3 + 1] / 3, on.rgb[i * 3 + 2] / 3];
            let c = match (drawn[i], cat[i], near[i]) {
                (true, Some(_), _) | (true, None, true) => [60, 220, 90],
                (true, None, false) => [230, 60, 220],
                (false, Some(k), _) if shot.wall.is_some() && !probe.excluded.contains(names[k]) => [230, 60, 50],
                _ => base,
            };
            mask.rgb[i * 3..i * 3 + 3].copy_from_slice(&c);
        }
        columns.push((label, crate::preview::Image::from_rgb(w, h, on.rgb.clone()), mask));
    }
    let sheet = (!columns.is_empty()).then(|| crate::preview::pairs_sheet(&columns));
    let summary = json!({ "shots": shots, "excluded": probe.excluded, "categories": names });
    Ok(Judged { summary, issues, sheet })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preview::Image;

    const BODY: [u8; 3] = [255, 0, 0];
    const CLOTH: [u8; 3] = [0, 0, 255];
    const GLOW: [u8; 3] = [0, 255, 0];

    fn picture(paint: impl Fn(usize, usize) -> [u8; 3]) -> Image {
        let (w, h) = (64, 64);
        Image::from_rgb(w, h, (0..w * h).flat_map(|i| paint(i % w, i / w)).collect())
    }

    fn id(x: usize, y: usize) -> [u8; 3] {
        if (20..44).contains(&x) && (30..50).contains(&y) {
            CLOTH
        } else if (20..44).contains(&x) && (10..50).contains(&y) {
            BODY
        } else if (46..52).contains(&x) && (10..16).contains(&y) {
            GLOW
        } else {
            [0, 0, 0]
        }
    }

    #[test]
    fn the_pass_is_judged_by_its_own_pixels_with_and_without_a_wall() {
        let dir = std::env::temp_dir().join("tametsume-xray-test");
        std::fs::create_dir_all(&dir).unwrap();
        let save = |name: &str, image: Image| image.save(&dir.join(name)).unwrap();
        // The character in cyan cloth, which is no fault; the wall grey.
        let open = |x, y| match id(x, y) { BODY => [200, 170, 150], CLOTH => [0, 200, 200], GLOW => [0, 255, 255], _ => [30, 30, 40] };
        save("id.png", picture(id));
        save("open_off.png", picture(open));
        // Without a wall the pass leaks through the cloth in a 5 by 6 patch.
        save("open_on.png", picture(|x, y| if (25..30).contains(&x) && (35..41).contains(&y) { [120, 255, 120] } else { open(x, y) }));
        let wall = |_, _| [90, 90, 90];
        save("wall_off.png", picture(wall));
        // Behind the wall: everything drawn but the glow, left out on purpose.
        let tint = |x, y| if matches!(id(x, y), BODY | CLOTH) { [60, 160, 255] } else { wall(x, y) };
        save("wall_on.png", picture(tint));
        // A version that leaves the cloth out and spills a blob far off.
        save("bad_on.png", picture(|x, y| if id(x, y) == BODY || ((2..9).contains(&x) && (55..62).contains(&y)) { [60, 160, 255] } else { wall(x, y) }));
        let probe = json!({
            "categories": { "body": BODY, "clothing": CLOTH, "glow": GLOW },
            "excluded": ["glow"],
            "shots": [
                { "tick": 62, "camera": "field", "on": "open_on.png", "off": "open_off.png", "id": "id.png" },
                { "tick": 200, "camera": "field", "wall": 0.4, "on": "wall_on.png", "off": "wall_off.png", "id": "id.png" },
                { "tick": 201, "camera": "field", "wall": 0.4, "on": "bad_on.png", "off": "wall_off.png", "id": "id.png" },
                { "tick": 202, "camera": "field", "wall": 0.4, "on": "wall_off.png", "off": "wall_off.png", "id": "id.png" },
                { "tick": 203, "camera": "field", "wall": 0.4, "on": "wall_on.png", "off": "wall_off.png", "id": "id.png", "bones_tick": 203, "skin_tick": 202 }
            ]
        });
        let file = dir.join("probe.json");
        std::fs::write(&file, probe.to_string()).unwrap();
        let judged = judge(&file).unwrap();
        let at = |tick: f32| judged.issues.iter().filter(move |i| (i.t * 60.0 - tick).abs() < 0.01).map(|i| i.code).collect::<Vec<_>>();
        assert_eq!(at(62.0), ["xray_without_wall"]);
        assert!(judged.issues[0].message.contains("clothing 30 px"), "{}", judged.issues[0].message);
        assert!(at(200.0).is_empty(), "{:?}", at(200.0));
        assert_eq!(at(201.0), ["xray_gap", "xray_excess"]);
        assert!(judged.issues.iter().any(|i| i.code == "xray_gap" && i.message.contains("clothing 0%") && !i.message.contains("glow")));
        assert_eq!(at(202.0), ["xray_probe_failed"]);
        assert_eq!(at(203.0), ["xray_clock"]);
        assert_eq!(judged.summary["shots"][1]["categories"]["clothing"]["share"], 1.0);
        let sheet = judged.sheet.unwrap();
        assert_eq!(sheet.w, 260 * 4);
    }
}
