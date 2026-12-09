//! Expressions of a generated head. Named expressions are data (`expressions.toml`, and a
//! character's `[expressions]` table): amounts of a few fine parts. Here the parts move the
//! face surface, so the painted eyes, brows and mouth line go with it, and open the one thing
//! the painting does not have: the inside of the mouth, a piece that is folded flat at rest.
//! Each expression becomes one morph target.

use crate::curve::{lerp, smooth};
use crate::head::{Head, Layout};
use crate::mesh::{Image, Mesh, Part, Primitive};
use crate::paint::{Eye, brow_line, mouth_half, mouth_line};
use crate::registry::Character;
use crate::sliders::{self, Warp};
use glam::{Vec2, Vec3, vec2, vec3};
use std::collections::BTreeMap;
use std::sync::LazyLock;

/// The expression names every VRM 1.0 player knows.
pub const PRESETS: &[&str] =
    &["happy", "angry", "sad", "relaxed", "surprised", "aa", "ih", "ou", "ee", "oh", "blink", "blinkLeft", "blinkRight"];

/// `(part, lowest, highest, sided, meaning)`. A sided part may be given `_l` or `_r` for the
/// character's own left or right only.
pub const PARTS: &[(&str, f32, f32, bool, &str)] = &[
    ("brow_y", -1.0, 1.0, true, "whole brow up (+) or down"),
    ("brow_inner", -1.0, 1.0, true, "inner end up (+, worried) or down (-, angry)"),
    ("brow_outer", -1.0, 1.0, true, "outer end up (+) or down"),
    ("brow_arch", -1.0, 1.0, true, "middle bowed up (+) or flattened"),
    ("brow_pinch", 0.0, 1.0, true, "inner ends drawn together"),
    ("brow_bold", 0.0, 1.0, true, "brows drawn heavier, so a slant still reads on a small face"),
    ("eye_close", 0.0, 1.0, true, "upper lid down; 1 is shut"),
    ("eye_curve", 0.0, 1.0, true, "the shut line arches upward, as smiling eyes do"),
    ("eye_wide", 0.0, 1.0, true, "upper lid raised"),
    ("eye_lower", 0.0, 1.0, true, "lower lid raised"),
    ("eye_slant", -1.0, 1.0, true, "the upper lid lowered toward the nose (+, a glare) or toward the temple (-, sorrow)"),
    ("eye_gloss", 0.0, 1.0, true, "eyes wet with tears: a larger highlight low in the iris"),
    ("eye_squeeze", 0.0, 1.0, true, "a shut eye squeezed into a > < shape: the lid line slants down to the nose over a second stroke"),
    ("iris_size", -1.0, 1.0, true, "iris larger or smaller (shock)"),
    ("gaze_x", -1.0, 1.0, true, "look toward the character's left (+) or right"),
    ("gaze_y", -1.0, 1.0, true, "look up (+) or down"),
    ("mouth_open", 0.0, 1.0, false, "how far the mouth opens"),
    ("mouth_wide", -1.0, 1.0, false, "wider (+) or pursed"),
    ("mouth_round", 0.0, 1.0, false, "an O shape instead of a D shape"),
    ("mouth_corner", -1.0, 1.0, false, "corners up (+) or down"),
    ("mouth_y", -1.0, 1.0, false, "mouth up or down"),
    ("mouth_teeth", 0.0, 1.0, false, "upper teeth showing in an open mouth"),
    ("mouth_grit", 0.0, 1.0, false, "teeth clenched and bared across the mouth, as in strain"),
    ("cheek_puff", 0.0, 1.0, true, "cheeks blown out"),
    ("cheek_press", 0.0, 1.0, true, "cheek pushed in, bulging round the spot, as by a finger or hand"),
    ("nose_wrinkle", 0.0, 1.0, false, "creases across the bridge of the nose, as in strain"),
    ("squash", -1.0, 1.0, false, "the whole head squashed (+) or stretched (-)"),
];

/// Values of the parts of one expression, with `[0]` the character's left and `[1]` the right.
pub type Parts = BTreeMap<String, f32>;

#[derive(serde::Deserialize)]
struct File {
    expression: Vec<Entry>,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    name: String,
    parts: Parts,
}

fn defaults() -> &'static [Entry] {
    static ALL: LazyLock<Vec<Entry>> =
        LazyLock::new(|| toml::from_str::<File>(include_str!("../expressions.toml")).expect("expressions.toml").expression);
    &ALL
}

/// A part's name without its side.
fn base_name(key: &str) -> (&str, Option<usize>) {
    match key.rsplit_once('_') {
        Some((name, "l")) => (name, Some(0)),
        Some((name, "r")) => (name, Some(1)),
        _ => (key, None),
    }
}

fn check_part(key: &str, value: f32) -> Result<(), String> {
    let (name, side) = base_name(key);
    let Some(&(_, low, high, sided, _)) = PARTS.iter().find(|p| p.0 == name) else {
        return Err(format!("unknown expression part `{key}`; `tametsume-character params` lists them"));
    };
    if side.is_some() && !sided {
        return Err(format!("expression part `{name}` has no sides"));
    }
    if !(low..=high).contains(&value) {
        return Err(format!("expression part `{key}` = {value} is out of range {low}..{high}"));
    }
    Ok(())
}

/// Read a character's `[expressions]` table.
pub fn parse(table: &toml::Value) -> Result<BTreeMap<String, Parts>, String> {
    let table = table.as_table().ok_or("`expressions` must be a table of tables")?;
    let mut out = BTreeMap::new();
    for (name, parts) in table {
        // The motion side tells a made-up name from a preset by the underscore.
        if !PRESETS.contains(&name.as_str()) && !name.contains('_') {
            return Err(format!("`expressions.{name}` is not a VRM preset, so its name needs an underscore, as in `{name}_face`"));
        }
        let parts = parts.as_table().ok_or_else(|| format!("`expressions.{name}` must be a table of part = value"))?;
        let mut values = Parts::new();
        for (key, value) in parts {
            let value = value
                .as_float()
                .or_else(|| value.as_integer().map(|i| i as f64))
                .ok_or_else(|| format!("`expressions.{name}.{key}` must be a number"))? as f32;
            check_part(key, value)?;
            values.insert(key.clone(), value);
        }
        out.insert(name.clone(), values);
    }
    Ok(out)
}

/// Every expression of a character: the built-in ones with the character's values laid over
/// them, then its own.
pub fn of(c: &Character) -> Vec<(String, Parts)> {
    let mut out: Vec<(String, Parts)> = defaults().iter().map(|e| (e.name.clone(), e.parts.clone())).collect();
    for (name, parts) in &c.expressions {
        match out.iter_mut().find(|e| &e.0 == name) {
            Some(found) => found.1.extend(parts.clone()),
            None => out.push((name.clone(), parts.clone())),
        }
    }
    out
}

/// The part values for one side.
struct Side<'a>(&'a Parts, usize);

impl Side<'_> {
    fn n(&self, name: &str) -> f32 {
        let tag = ["l", "r"][self.1];
        let sided = self.0.iter().find(|(key, _)| key.strip_prefix(name).and_then(|rest| rest.strip_prefix('_')) == Some(tag));
        sided.map(|(_, v)| *v).or_else(|| self.0.get(name).copied()).unwrap_or(0.0)
    }

    /// Whether any part of this family is set, to skip work.
    fn any(&self, families: &[&str]) -> bool {
        self.0.iter().any(|(key, v)| *v != 0.0 && families.iter().any(|f| key.starts_with(f)))
    }
}

/// An eye's lids as heights over x, sampled from its drawn lines.
struct Lids {
    upper: Vec<Vec2>,
    lower: Vec<Vec2>,
    from: f32,
    to: f32,
}

fn height_at(line: &[Vec2], x: f32) -> f32 {
    let i = line.partition_point(|p| p.x < x).clamp(1, line.len() - 1);
    let (a, b) = (line[i - 1], line[i]);
    lerp(a.y, b.y, ((x - a.x) / (b.x - a.x).max(1e-6)).clamp(0.0, 1.0))
}

impl Lids {
    /// The top and bottom of the drawn opening at each x. Taken from the outline, not from the
    /// two lid lines sorted by x: on a tilted eye a line turns back on itself at a corner, and
    /// the sorted points then zig-zag, leaving a sliver of the white outside the closed lid.
    fn new(eye: &Eye) -> Lids {
        let outline = &eye.opening;
        let (from, to) = outline.iter().fold((f32::MAX, f32::MIN), |(a, b), p| (a.min(p.x), b.max(p.x)));
        let (mut upper, mut lower) = (Vec::new(), Vec::new());
        const STEPS: usize = 64;
        for k in 0..=STEPS {
            let x = lerp(from, to, k as f32 / STEPS as f32);
            let (mut high, mut low) = (f32::MIN, f32::MAX);
            for (i, &a) in outline.iter().enumerate() {
                let b = outline[(i + 1) % outline.len()];
                if (a.x - x) * (b.x - x) > 0.0 {
                    continue;
                }
                let y = if (b.x - a.x).abs() < 1e-9 { a.y.max(b.y) } else { lerp(a.y, b.y, (x - a.x) / (b.x - a.x)) };
                let y_low = if (b.x - a.x).abs() < 1e-9 { a.y.min(b.y) } else { y };
                high = high.max(y);
                low = low.min(y_low);
            }
            if high >= low {
                upper.push(vec2(x, high));
                lower.push(vec2(x, low));
            }
        }
        Lids { upper, lower, from, to }
    }
}

/// Everything needed to move a point of one character's face.
struct Face {
    head_y: (f32, f32),
    layout: Layout,
    eyes: [Eye; 2],
    lids: [Lids; 2],
    lash: f32,
    /// Each brow's line, from the inner end, and the same points ordered by x.
    brows: [(Vec2, Vec2, Vec<Vec2>); 2],
    line: Box<dyn Fn(f32) -> f32>,
    half: f32,
    cheek: Vec3,
    brow_weight: f32,
    /// How far each resting brow falls from its inner end to its outer, 0 for level or rising
    /// up to 1 for ten degrees down or more.
    droop: [f32; 2],
    /// How far each brow rises toward its outer end at rest, the same way round.
    rise: [f32; 2],
}

/// Where the lids of one eye end up at `x`.
#[derive(Clone, Copy)]
struct Opening {
    upper: f32,
    lower: f32,
    was_upper: f32,
    was_lower: f32,
}

impl Face {
    fn new(c: &Character, head: &Head) -> Face {
        let layout = head.layout();
        // The character's left is +x.
        let eyes = [Eye::new(c, &layout, 1.0), Eye::new(c, &layout, -1.0)];
        let lids = [Lids::new(&eyes[0]), Lids::new(&eyes[1])];
        let lash = eyes[0].lash_width(c);
        let brows = [1.0, -1.0].map(|side| {
            let mut line = brow_line(c, &layout, side);
            let (inner, outer) = (line[0], line[line.len() - 1]);
            line.sort_by(|a, b| a.x.total_cmp(&b.x));
            (inner, outer, line)
        });
        let line = Box::new(mouth_line(c, &layout));
        let cheek = sliders::anchor(head, "cheek").expect("cheek anchor").0;
        let droop = [&brows[0], &brows[1]].map(|(inner, outer, _)| {
            let deg = ((outer.y - inner.y) / (outer.x - inner.x).abs().max(1e-6)).atan().to_degrees();
            (-deg / 10.0).clamp(0.0, 1.0)
        });
        let rise = [&brows[0], &brows[1]].map(|(inner, outer, _)| {
            let deg = ((outer.y - inner.y) / (outer.x - inner.x).abs().max(1e-6)).atan().to_degrees();
            (deg / 10.0).clamp(0.0, 1.5)
        });
        Face {
            head_y: (layout.chin_y, head.y(1.0)),
            layout,
            eyes,
            lids,
            lash,
            brows,
            line,
            half: mouth_half(c),
            cheek,
            brow_weight: crate::paint::brow_weight(c),
            droop,
            rise,
        }
    }

    fn opening(&self, i: usize, x: f32, s: &Side) -> Opening {
        let (lids, eye) = (&self.lids[i], &self.eyes[i]);
        let x = x.clamp(lids.from, lids.to);
        // A little outside the drawn lines, so closing leaves no white or lower lashes behind.
        let (up, low) = (height_at(&lids.upper, x) + 0.002, height_at(&lids.lower, x) - 0.007);
        let u = ((x - eye.centre.x) / (eye.width / 2.0)).clamp(-1.0, 1.0);
        let bow = 1.0 - u * u;
        // The shut line: low along the bottom lid, or arched upward for smiling eyes.
        let shut = low + 0.22 * (up - low);
        let arched = eye.centre.y + eye.height * (0.30 * bow - 0.20);
        let line = lerp(shut, arched, s.n("eye_curve"));
        // Squeezed: the shut line runs from the inner corner up to the outer end, the upper
        // stroke of a `>` whose lower stroke is drawn by the mouth piece (`squeeze_stroke`).
        let line = lerp(line, squeeze_line(eye, lids, x, 1.0), s.n("eye_squeeze"));
        let close = s.n("eye_close");
        // A slanted lid closes further at one end: down to the nose in a glare, down to the
        // temple in sorrow. It reads as a straight diagonal over the iris even at game size.
        let t = along(lids, x);
        let slant = s.n("eye_slant");
        let tilt = 0.6 * (slant.max(0.0) * (1.0 - t).powf(1.3) + (-slant).max(0.0) * t.powf(1.3));
        let upper = lerp(up + 0.17 * eye.height * s.n("eye_wide") * bow.sqrt(), line, close + (1.0 - close) * tilt);
        let lower = lerp(low + 0.36 * eye.height * s.n("eye_lower") * bow, line, close);
        Opening { upper, lower: lower.min(upper), was_upper: up, was_lower: low }
    }

    /// Room from the lash line up to the underside of the brow.
    fn brow_room(&self, i: usize, x: f32, o: &Opening) -> f32 {
        (height_at(&self.brows[i].2, x) - self.brow_weight * 0.8 - o.was_upper).max(0.008)
    }

    /// How much of the lash a widened eye lifts whole. Only a widened eye: a squeezed shut lid
    /// also rises at its outer end, and lifting the lash whole there folded the skin above.
    fn rigid_lash(&self, s: &Side) -> f32 {
        self.lash * 1.6 * WIDE_LASH * s.n("eye_wide").min(1.0)
    }

    /// The opening as drawn: a widened eye pushes the skin above the lash into the room under
    /// the brow, no further than that room takes without folding over (see `brow`).
    fn open(&self, i: usize, x: f32, s: &Side) -> Opening {
        let mut o = self.opening(i, x, s);
        if o.upper > o.was_upper {
            let room = (self.brow_room(i, x, &o) - self.rigid_lash(s)).max(0.0);
            o.upper = o.was_upper + (o.upper - o.was_upper).min(room / 2.5);
            o.lower = o.lower.min(o.upper);
        }
        o
    }

}

/// Where `x` lies across the eye, 0 at the inner corner and 1 at the outer.
fn along(lids: &Lids, x: f32) -> f32 {
    let (inner, outer) = if lids.from.abs() < lids.to.abs() { (lids.from, lids.to) } else { (lids.to, lids.from) };
    ((x - inner) / (outer - inner)).clamp(0.0, 1.0)
}

/// The strokes of a squeezed shut eye, `>` or `<` pointing at the nose: `up` 1 for the upper
/// one, the lid line, and -1 for the lower one.
fn squeeze_line(eye: &Eye, lids: &Lids, x: f32, up: f32) -> f32 {
    let t = along(lids, x);
    eye.centre.y + eye.height * (-0.08 + up * 0.36 * t.powf(0.9))
}

impl Face {
    /// The eye: first what it looks at, then what the lids leave of it.
    fn eye(&self, i: usize, p: Vec2, s: &Side) -> Vec2 {
        let (lids, eye) = (&self.lids[i], &self.eyes[i]);
        let beyond = (lids.from - p.x).max(p.x - lids.to).max(0.0);
        let beside = 1.0 - smooth(0.025, 0.055, beyond);
        if beside <= 0.0 || !s.any(&["eye_", "iris_", "gaze_"]) {
            return p;
        }
        let o = self.open(i, p.x, s);
        let brow = self.brow_room(i, p.x, &o);
        let mut q = p;
        // Inside the opening the iris slides and resizes; the white around it takes up the
        // difference unseen.
        let inside = smooth(0.0, 0.006, (o.was_upper - p.y).min(p.y - o.was_lower - 0.006)) * (1.0 - smooth(0.0, 0.008, beyond));
        if inside > 0.0 {
            let from = p - eye.iris_centre;
            let r = (from / eye.iris_radius).length();
            let gaze = vec2(0.13 * eye.width * s.n("gaze_x"), 0.10 * eye.height * s.n("gaze_y"));
            q += gaze * inside * (1.0 - smooth(1.05, 1.75, r));
            // Grown about its lower part, which rests on the lid. A shrunk iris is drawn by the
            // mouth piece (see `strokes`): moved here, the iris held under the lids stays put
            // and draws dark streaks to the smaller one.
            let size = s.n("iris_size");
            let from_rest = from + vec2(0.0, 0.45 * eye.iris_radius.y);
            q += from_rest * vec2(0.34, 0.24) * size.max(0.0) * inside * (1.0 - smooth(1.0, 1.7, r));
        }
        let y = if p.y >= o.was_upper {
            // The lash line and the lid above it come down with the lid; the skin stretches
            // back up to rest before the brow, so the brow keeps its shape.
            // A low brow (common on male faces) leaves little room. The lash points and the lid
            // crease then all come down with the lid, and only the bare skin just under the brow
            // stretches: stretching them drew grey zig-zags over the closed eye.
            if o.upper > o.was_upper {
                // Widened: the lash goes up whole and the skin above it, up to the brow, gives
                // way evenly. Squeezed from the lash up, the crease over the lash joined it in a
                // dark clump under a low brow.
                let rigid = self.rigid_lash(s);
                return p.lerp(vec2(q.x, q.y + (o.upper - o.was_upper) * (1.0 - smooth(rigid, brow, p.y - o.was_upper))), beside);
            }
            let lid = self.lash * 1.6 + 0.008;
            // Blended, not switched: a switch made a hard step across the eye wherever an arched
            // brow crossed the limit, and dragged the middle of the brow down as a block.
            let tight = brow - (brow * 0.15).max(0.004);
            let band = lerp(tight, lid, smooth(1.5 * lid, 2.5 * lid, brow));
            let reach = (brow - band).clamp(0.003, 0.07);
            q.y + (o.upper - o.was_upper) * (1.0 - smooth(band, band + reach, p.y - o.was_upper))
        } else if p.y <= o.was_lower {
            q.y + (o.lower - o.was_lower) * (1.0 - smooth(0.012, 0.065, o.was_lower - p.y))
        } else if o.upper - o.lower >= o.was_upper - o.was_lower {
            o.lower + (q.y - o.was_lower) * (o.upper - o.lower) / (o.was_upper - o.was_lower).max(1e-4)
        } else {
            q.y.clamp(o.lower, o.upper)
        };
        p.lerp(vec2(q.x, y), beside)
    }

    fn brow(&self, i: usize, p: Vec2, s: &Side) -> Vec2 {
        if !s.any(&["brow_"]) {
            return Vec2::ZERO;
        }
        let (inner, outer, by_x) = &self.brows[i];
        let t = ((p.x - inner.x) / (outer.x - inner.x)).clamp(0.0, 1.0);
        let by_x = height_at(by_x, p.x);
        let beyond = (inner.x.min(outer.x) - p.x).max(p.x - inner.x.max(outer.x)).max(0.0);
        // A brow that droops at rest reads as worried, and an angry slant only levels it: the
        // slant asked for raises its outer end further.
        let slant = (0.032 * s.n("brow_outer") - 0.040 * s.n("brow_inner")).max(0.0);
        // The same the other way: a brow that rises outward at rest (common on male faces) is
        // only levelled by a worried slant, so its inner end goes up further.
        let worry = (0.040 * s.n("brow_inner") - 0.032 * s.n("brow_outer")).max(0.0);
        // Lowered, a brow comes down toward the lash: a brow set high above the eye travels
        // further, or an angry look on a high-browed face stays a mild one.
        let lids = &self.lids[i];
        let lash_top = height_at(&lids.upper, p.x.clamp(lids.from, lids.to)) + self.lash * 1.6 + 0.008;
        let gap = by_x - self.brow_weight * 0.8 - lash_top;
        let y = s.n("brow_y");
        let mut up = if y < 0.0 { y * (0.45 * gap).max(0.034) } else { 0.034 * y }
            + (0.040 * s.n("brow_inner") + 0.7 * worry * self.rise[i]) * (1.0 - t).powf(1.3)
            + (0.032 * s.n("brow_outer") + 0.7 * slant * self.droop[i]) * t
            + 0.022 * s.n("brow_arch") * 4.0 * t * (1.0 - t);
        // The skin the brow moves toward is squeezed over the fall-off: a fall-off shorter than
        // about two and a half times the move folds it over, and the brow smears into a dark
        // blob with kinks. So the fall-off grows with the move, down only as far as the lash,
        // and a move with no room for it is made smaller.
        const PLATEAU: f32 = 0.012;
        const SQUEEZE: f32 = 2.5;
        let room = gap.max(0.048);
        let (down, top) = (
            (PLATEAU + SQUEEZE * (-up).max(0.0)).clamp(0.048, room),
            (PLATEAU + SQUEEZE * up.max(0.0)).clamp(0.085, 0.14),
        );
        up = up.clamp(-(down - PLATEAU) / SQUEEZE, (top - PLATEAU) / SQUEEZE);
        let away = p.y - by_x;
        // Raised, the skin below stretches after it only down to the lash: reaching further
        // under a low brow, it stretched the lash itself into a thick dark clump.
        // The stretch is kept just under the brow, on bare skin: spread down to the lash it drew
        // the shade painted on the lid up into a grey smudge.
        let under = if up > 0.0 { (PLATEAU + 0.008 + 1.2 * up).min(down).min(gap + self.brow_weight * 0.8).max(PLATEAU + 0.006) } else { down };
        let reach = if away < 0.0 { under } else { top };
        // Sideways the same: the pinch squeezes the skin past the inner end.
        let pinch = 0.022 * s.n("brow_pinch");
        let side_reach = (3.5 * pinch).max(0.055);
        let weight = (1.0 - smooth(PLATEAU, reach, away.abs())) * (1.0 - smooth(0.0, side_reach, beyond));
        if weight <= 0.0 {
            return Vec2::ZERO;
        }
        let side = if i == 0 { 1.0 } else { -1.0 };
        vec2(-side * pinch * (1.0 - t), up) * weight
    }

    /// Half the width of the mouth in this expression.
    fn mouth_width(&self, parts: &Parts) -> f32 {
        let s = Side(parts, 0);
        self.half * (1.0 + 0.38 * s.n("mouth_wide")) * (1.0 - 0.28 * s.n("mouth_round"))
    }

    /// The mouth line at `u` (-1..1 across), as `(x, y)`.
    fn mouth_at(&self, u: f32, parts: &Parts) -> Vec2 {
        let s = Side(parts, 0);
        let y = (self.line)(u * self.half) + 0.028 * s.n("mouth_corner") * (u * u - 0.25) + 0.022 * s.n("mouth_y");
        vec2(u * self.mouth_width(parts), y)
    }

    /// The drawn mouth line and lips.
    fn mouth(&self, p: Vec2, parts: &Parts) -> Vec2 {
        let s = Side(parts, 0);
        if !s.any(&["mouth_"]) {
            return Vec2::ZERO;
        }
        let middle = self.layout.mouth_y;
        let u = (p.x / self.half).clamp(-1.0, 1.0);
        let wide = 1.0 - smooth(self.half * 1.15, self.half * 2.4, p.x.abs());
        let near = wide * (1.0 - smooth(0.022, 0.075, (p.y - middle).abs()));
        let mut out = Vec2::ZERO;
        if near > 0.0 {
            let was = (self.line)(u * self.half);
            let now = self.mouth_at(u, parts);
            out += vec2((now.x - u * self.half) * (p.x / self.half).abs().min(1.0), now.y - was) * near;
        }
        out
    }

    /// Where a point of the face surface goes.
    fn point(&self, head: &Head, p: Vec3, parts: &Parts) -> Vec3 {
        let mut out = p;
        if p.z > 0.02 && p.y < 0.78 && p.x.abs() < 0.45 {
            let at = vec2(p.x, p.y);
            let i = usize::from(p.x < 0.0);
            let s = Side(parts, i);
            let mut to = self.eye(i, at, &s);
            to += self.brow(i, at, &s);
            to += self.mouth(at, parts);
            let moved = to - at;
            if moved.length_squared() > 1e-10 {
                // Slide along the surface, so the features stay on the skin.
                let depth = head.depth_at(to.x, to.y) - head.depth_at(at.x, at.y);
                out += vec3(moved.x, moved.y, depth * smooth(0.02, 0.12, p.z));
            }
        }
        // The jaw drops: lower lip and chin go straight down with it, the underside too.
        let open = Side(parts, 0).n("mouth_open");
        if open > 0.0 {
            let below = smooth(0.0, 0.06, self.layout.mouth_y - p.y);
            let chin = (1.0 - smooth(0.10, 0.34, p.x.abs())) * smooth(-0.08, 0.20, p.z);
            out.y -= open * 0.022 * below * chin;
        }
        // Cheeks, from either side.
        for i in 0..2 {
            let s = Side(parts, i);
            let (puff, press) = (s.n("cheek_puff"), s.n("cheek_press"));
            if puff == 0.0 && press == 0.0 {
                continue;
            }
            let spot = self.cheek * vec3(if i == 0 { 1.0 } else { -1.0 }, 1.0, 1.0);
            let away = vec3(spot.x.signum() * 0.8, -0.1, 0.6).normalize();
            let d = (p - spot).length();
            out += away * (0.042 * puff * (1.0 - smooth(0.0, 0.18, d)));
            // Pushed in at the spot and bulging in a ring round it.
            let dent = 1.0 - smooth(0.0, 0.085, d);
            let ring = (1.0 - smooth(0.0, 0.065, (d - 0.11).abs())) * smooth(0.04, 0.09, d);
            out += away * (press * (0.015 * ring - 0.040 * dent));
        }
        out
    }

    /// Squash and stretch of everything on the head, about the chin, keeping the volume.
    fn squash(&self, p: Vec3, parts: &Parts) -> Vec3 {
        let s = Side(parts, 0).n("squash");
        if s == 0.0 {
            return p;
        }
        let tall = 1.0 - 0.13 * s;
        let wide = 1.0 / tall.sqrt();
        let (chin, top) = self.head_y;
        // Long hair below the chin stays.
        let weight = smooth(chin - 0.4, chin, p.y);
        let middle = (chin + top) / 2.0;
        let to = vec3(p.x * wide, middle + (p.y - middle) * tall, p.z * wide);
        p.lerp(to, weight)
    }
}

/// The share of the lash's height that a widened eye lifts whole.
const WIDE_LASH: f32 = 0.6;

const COLUMNS: usize = 21;
/// Rows of the mouth piece from the top: `(depth through the opening, texture v)`.
const ROWS: usize = 8;

/// The inside of the mouth for these parts, folded flat along the lips when shut.
fn mouth_points(face: &Face, head: &Head, parts: &Parts) -> Vec<Vec3> {
    let s = Side(parts, 0);
    let (open, round, teeth) = (s.n("mouth_open"), s.n("mouth_round"), s.n("mouth_teeth"));
    let mut out = Vec::with_capacity(COLUMNS * ROWS);
    // Row by row from the bottom, as `Mesh::grid` wants.
    for r in (0..ROWS).rev() {
        for col in 0..COLUMNS {
            let u = col as f32 / (COLUMNS - 1) as f32 * 2.0 - 1.0;
            let line = face.mouth_at(u, parts);
            let bow = (1.0 - u * u).max(0.0);
            let shape = lerp(bow.powf(0.8), bow.sqrt(), round);
            let top = line.y + open * (0.006 + 0.022 * round) * shape + 0.0045 * open.min(0.2) * 5.0 * bow.sqrt();
            let bottom = line.y - open * 0.078 * shape - 0.0025 * open.min(0.2) * 5.0 * bow.sqrt();
            let height = top - bottom;
            let edge = (0.0042 * open.min(0.2) * 5.0).min(height / 2.0);
            let bite = teeth * (0.26 * height).min(0.016);
            let y = match r {
                0 => top,
                1 | 2 => top - edge,
                3 => top - edge - bite,
                4 => top - edge - bite,
                5 => lerp(top - edge - bite, bottom + edge, 0.62),
                6 => bottom + edge,
                _ => bottom,
            };
            let y = if r == 7 { bottom } else { y };
            out.push(vec3(line.x, y, head.depth_at(line.x, y).max(head.depth_at(line.x, y + 0.024 * open)) + 0.0065));
        }
    }
    out.extend(strokes(face, head, parts));
    out
}

/// The strokes after the mouth, as the points along each: the lower stroke of each squeezed
/// eye, two creases on the nose, a line along each shut lid, a ring of white round each shrunk
/// iris, a wet highlight on each iris, a heavier line along each brow, then the clenched teeth.
const STROKES: [usize; 13] = [3, 3, 5, 5, 9, 9, RING, RING, GLOSS, GLOSS, BOLD, BOLD, 17];
/// Points round an iris ring, the first repeated last to close it.
const RING: usize = 25;
/// Where the rings start among the strokes.
const RINGS_AT: usize = 6;
/// Points round a wet highlight, the first repeated last, and where they start.
const GLOSS: usize = 17;
const GLOSS_AT: usize = 8;
/// Points along a heavier brow, and where they start.
const BOLD: usize = 15;
const BOLD_AT: usize = 10;
/// The mouth texture: the mouth's bands, the lash colour, the clenched teeth across, then the
/// white of a shrunk iris's ring.
const MOUTH_TEXELS: usize = 120;
const MOUTH_U: f32 = 4.0 / MOUTH_TEXELS as f32;
pub const LASH_U: f32 = 12.0 / MOUTH_TEXELS as f32;
/// The teeth run across texels 16 to 80, from one corner of the mouth to the other.
const TEETH_FROM: f32 = 16.5 / MOUTH_TEXELS as f32;
const TEETH_TO: f32 = 79.5 / MOUTH_TEXELS as f32;
/// The ring runs round texels 80 to 104, its shading by the angle round the iris.
const RING_FROM: f32 = 80.5 / MOUTH_TEXELS as f32;
const RING_TO: f32 = 103.5 / MOUTH_TEXELS as f32;
const GLOSS_U: f32 = 108.0 / MOUTH_TEXELS as f32;
const BROW_U: f32 = 116.0 / MOUTH_TEXELS as f32;
/// Texture v of the lines along shut lids, and of the other strokes.
pub const LID_LINE_V: f32 = 0.3;
pub const STROKE_V: f32 = 0.7;

/// Lines the face does not draw at rest, each a strip folded flat to nothing until its part is
/// set: per strip a first row and a second row of points.
fn strokes(face: &Face, head: &Head, parts: &Parts) -> Vec<Vec3> {
    let mut out = Vec::with_capacity(2 * STROKES.iter().sum::<usize>());
    let mut index = 0;
    let mut rows = |out: &mut Vec<Vec3>, at: &dyn Fn(f32, usize) -> Vec2| {
        let n = STROKES[index];
        index += 1;
        for row in [0, 1] {
            for k in 0..n {
                let p = at(k as f32 / (n - 1) as f32, row);
                // As far off the skin as the mouth piece: the mesh between its rows stands
                // proud of the true surface by more than a stroke's offset near the eye corners.
                out.push(vec3(p.x, p.y, head.depth_at(p.x, p.y) + 0.0065));
            }
        }
    };
    // A line about `centre`, `below` and `above` thick.
    let band = |centre: Vec2, (below, above): (f32, f32), row: usize| centre + vec2(0.0, if row == 0 { -below } else { above });
    let even = |t: f32| (t / 2.0, t / 2.0);
    for i in 0..2 {
        let (eye, lids) = (&face.eyes[i], &face.lids[i]);
        let s = Side(parts, i);
        let amount = s.n("eye_squeeze") * s.n("eye_close");
        let (inner, outer) = if lids.from.abs() < lids.to.abs() { (lids.from, lids.to) } else { (lids.to, lids.from) };
        let x = |u: f32| lerp(inner, outer, 0.04 + 0.90 * u);
        // At rest it lies along the lower lid and rises with it, so a part weight never draws it
        // across an eye still open.
        rows(&mut out, &|u, row| {
            let centre = vec2(x(u), lerp(height_at(&lids.lower, x(u)) - 0.004, squeeze_line(eye, lids, x(u), -1.0) + 0.5 * face.lash, amount));
            band(centre, (face.lash * 1.5 * (1.0 - 0.55 * u) * amount, 0.0), row)
        });
    }
    let wrinkle = Side(parts, 0).n("nose_wrinkle");
    let eye = &face.eyes[0];
    let lids = &face.lids[0];
    // Short and fine, low on the bridge between the inner corners.
    let half = 0.32 * lids.from.abs().min(lids.to.abs());
    for (level, arch, long) in [(-0.12, 0.06, 1.0), (0.14, 0.07, 0.8)] {
        let y = eye.centre.y + eye.height * level;
        rows(&mut out, &|u, row| {
            let centre = vec2(long * half * (2.0 * u - 1.0), y + eye.height * arch * (1.0 - (2.0 * u - 1.0).powi(2)));
            band(centre, even(face.lash * 0.75 * (1.0 - (2.0 * u - 1.0).powi(2)).sqrt() * wrinkle), row)
        });
    }
    // The face's rows are coarser than a shut lid is thin: a triangle reaching from the closed
    // line to the skin below shows the bottom of the eye squeezed into it, a sliver of white
    // under the lash, worst at the corners where the lids run steeply across the rows. A line of
    // lash along the bottom of the shut lid covers it.
    for i in 0..2 {
        let s = Side(parts, i);
        let shut = smooth(0.75, 1.0, s.n("eye_close"));
        let lids = &face.lids[i];
        let x = |u: f32| lerp(lids.from, lids.to, u);
        rows(&mut out, &|u, row| {
            // Deeper toward the corners, where the lids cross the rows steeply.
            let w = (2.0 * u - 1.0).abs();
            let ends = (1.0 - w.powi(16)).sqrt();
            let thick = (face.lash * (0.3 + 0.85 * w.powi(3)) * ends * shut, face.lash * (0.12 + 0.45 * w.powi(4)) * ends * shut);
            band(vec2(x(u), face.opening(i, x(u), &s).upper), thick, row)
        });
    }
    // A shrunk iris, as shock draws it: the iris is painted on the face from lid to lid, and
    // pulling it in leaves the part held under the lids behind as streaks. A ring of white
    // round a small dot covers it instead, its outer row on the iris's edge and its inner row
    // closing in to the dot, everything kept inside the open eye. At rest both rows lie on the
    // edge.
    for i in 0..2 {
        let (eye, lids) = (&face.eyes[i], &face.lids[i]);
        let s = Side(parts, i);
        let shrink = (-s.n("iris_size")).max(0.0);
        let gaze = vec2(0.13 * eye.width * s.n("gaze_x"), 0.10 * eye.height * s.n("gaze_y"));
        let centre = eye.iris_centre + gaze;
        rows(&mut out, &|u, row| {
            let turn = u * std::f32::consts::TAU;
            let round = vec2(turn.cos(), turn.sin());
            let size = if row == 0 { 1.04 } else { 1.04 - 0.76 * shrink };
            let p = centre + round * eye.iris_radius * size;
            let x = p.x.clamp(lids.from.min(lids.to), lids.from.max(lids.to));
            let o = face.open(i, x, &s);
            vec2(x, p.y.clamp(o.lower + 0.003, (o.upper - 0.002).max(o.lower + 0.003)))
        });
    }
    // Wet eyes, as sorrow draws them: a larger highlight low in the iris, where tears gather.
    // Its edge, then its middle; at rest both rows are the middle.
    let wet = out.len();
    for i in 0..2 {
        let (eye, lids) = (&face.eyes[i], &face.lids[i]);
        let s = Side(parts, i);
        let gloss = s.n("eye_gloss");
        let gaze = vec2(0.13 * eye.width * s.n("gaze_x"), 0.10 * eye.height * s.n("gaze_y"));
        let side = if eye.centre.x > 0.0 { 1.0 } else { -1.0 };
        let centre = eye.iris_centre + gaze + eye.iris_radius * vec2(0.12 * side, -0.42);
        rows(&mut out, &|u, row| {
            let turn = u * std::f32::consts::TAU;
            let size = if row == 0 { gloss } else { 0.0 };
            let p = centre + vec2(turn.cos(), turn.sin()) * eye.iris_radius * vec2(0.30, 0.17) * size;
            let x = p.x.clamp(lids.from.min(lids.to), lids.from.max(lids.to));
            let o = face.open(i, x, &s);
            vec2(x, p.y.clamp(o.lower + 0.004, (o.upper - 0.004).max(o.lower + 0.004)))
        });
    }
    // Over the ring, should the iris be shrunk too.
    for p in &mut out[wet..] {
        p.z += 0.001;
    }
    // Heavier brows: a line of the brow's colour drawn along the brow wherever the expression
    // moves it, thickest at the inner end. Thin brows (most female ones) all but vanish on a
    // 50-pixel face, and with them the slant that says sad or angry; stretching the skin across
    // the brow thickens it little, the face's rows being coarser than the brow is thin. A brow
    // already heavy (most male ones) gets none.
    for i in 0..2 {
        let (inner, outer, by_x) = &face.brows[i];
        let s = Side(parts, i);
        let bold = s.n("brow_bold") * ((0.016 - face.brow_weight) / 0.006).clamp(0.0, 1.0);
        rows(&mut out, &|u, row| {
            let x = lerp(inner.x, outer.x, lerp(0.02, 0.97, u));
            let y = height_at(by_x, x);
            let q = face.point(head, vec3(x, y, head.depth_at(x, y)), parts);
            let taper = (1.0 - u).powf(0.5) * smooth(0.0, 0.12, u) + 0.25 * (1.0 - smooth(0.85, 1.0, u)) * smooth(0.0, 0.12, u);
            let thick = face.brow_weight * 1.25 * bold * taper.min(1.0);
            band(vec2(q.x, q.y), (thick, thick), row)
        });
    }
    // Clenched teeth, the whole picture (lip, upper teeth, bite, lower teeth, lip) drawn across
    // one strip in front of the mouth.
    let grit = Side(parts, 0).n("mouth_grit");
    rows(&mut out, &|u, row| {
        let across = (1.0 - (2.0 * u - 1.0).powi(2)).max(0.0).powf(0.3);
        band(face.mouth_at(2.0 * u - 1.0, parts) * vec2(1.0 + 0.25 * grit, 1.0), (0.028 * across * grit, 0.015 * across * grit), row)
    });
    // In front of the inside of the mouth, should that be open too.
    let teeth = out.len() - 2 * STROKES[STROKES.len() - 1];
    for p in &mut out[teeth..] {
        p.z += 0.005;
    }
    out
}

/// The picture the mouth piece shows: lip line, teeth, dark, tongue, lip line.
pub fn mouth_texture(c: &Character, shaded: bool) -> Image {
    let lip = crate::paint::rgb(c.color("mouth.lip_color"));
    let ink = crate::paint::mix(lip, [0.12, 0.02, 0.04], 0.82);
    // The inside of a mouth reads as dark at any size: a deep maroon, the tongue only at the
    // bottom.
    let dark = crate::paint::mix(lip, [0.16, 0.02, 0.05], 0.85);
    let tongue = crate::paint::mix(lip, [0.80, 0.36, 0.40], 0.55);
    let tooth = [0.99, 0.97, 0.96];
    let dim = |color: [f32; 3]| if shaded { crate::paint::mix(color, [0.35, 0.18, 0.22], 0.22) } else { color };
    let lash = dim(crate::paint::rgb(c.color("eyes.lash.color")));
    let rim = crate::paint::scale(crate::paint::rgb(c.color("eyes.iris.top_color")), 0.32);
    let white = [0.995, 0.98, 0.955];
    let brow = dim(crate::paint::rgb(c.color("brows.color")));
    let mix = crate::paint::mix;
    let mut image = Image::new(MOUTH_TEXELS, 64, [0; 3]);
    for y in 0..64 {
        let v = (y as f32 + 0.5) / 64.0;
        let color = match v {
            v if v < 0.125 => ink,
            v if v < 0.375 => tooth,
            v if v < 0.625 => dark,
            v if v < 0.875 => crate::paint::mix(dark, tongue, smooth(0.66, 0.76, v)),
            _ => ink,
        };
        for x in 0..8 {
            image.put(x, y, crate::paint::bytes(dim(color)));
            image.put(x + 8, y, crate::paint::bytes(lash));
        }
        // Clenched teeth as drawn: two rows of white teeth with a thin cel shadow under the
        // lips, a dark bite between them and fine gaps between the teeth, staggered. Kept
        // white: at game size gaps and shadow average into the teeth, and a grey band does
        // not read as teeth. The shadow does not darken the corners, where a cool grey read as
        // notches cut into the mouth.
        let shade = crate::paint::mix(tooth, [0.80, 0.70, 0.70], 0.5);
        let gap = crate::paint::mix(tooth, ink, 0.35);
        for x in 0..64 {
            let across = (x as f32 + 0.5) / 64.0;
            let upper = v < 0.47;
            // Tooth gaps: the front teeth widest, every eighth of the way, staggered below.
            let at = if upper { across } else { across + 1.0 / 16.0 };
            let in_gap = ((at * 8.0).fract() - 0.5).abs() > 0.43 && (0.12..0.88).contains(&across);
            let color = match v {
                // The ends close in ink, a corner of the mouth: open, the white ran past the
                // lips' outline at each end in a stepped wedge.
                _ if across.min(1.0 - across) < 0.045 => ink,
                v if v < 0.13 => ink,
                v if v < 0.47 => {
                    let lit = if v < 0.20 { shade } else { tooth };
                    if in_gap && v > 0.20 { gap } else { lit }
                }
                v if v < 0.55 => ink,
                v if v < 0.86 => {
                    let lit = if v > 0.80 { shade } else { tooth };
                    if in_gap && v < 0.80 { gap } else { lit }
                }
                _ => ink,
            };
            image.put(16 + x, y, crate::paint::bytes(dim(color)));
        }
        // A shrunk iris's ring, round the dot (v 0) out to the iris's edge (v 0.9): its dark rim,
        // then the white. Kept hard: blind judges preferred it to a fade through the iris's
        // colour (read as blurred), to a coloured band (read as a target) and to a lid shadow
        // across its top (read as a pasted patch). The texel's place round the iris is unused.
        for x in 80..104 {
            let color = if v < 0.16 { rim } else { white };
            image.put(x, y, crate::paint::bytes(dim(color)));
        }
        // A wet highlight: white with a soft blue edge.
        for x in 104..112 {
            image.put(x, y, crate::paint::bytes(dim(mix([1.0, 1.0, 1.0], [0.80, 0.90, 1.0], smooth(0.6, 0.95, v)))));
        }
        for x in 112..120 {
            image.put(x, y, crate::paint::bytes(brow));
        }
    }
    image
}

/// Texture v of each row, matching the bands of `mouth_texture`.
const ROW_V: [f32; ROWS] = [0.02, 0.09, 0.15, 0.35, 0.42, 0.62, 0.86, 0.98];

/// The mouth piece at rest: every triangle has no area, so nothing of it shows.
pub fn mouth_mesh(c: &Character, head: &Head) -> Mesh {
    let face = Face::new(c, head);
    let warp = Warp::new(c);
    let mut mesh = Mesh::default();
    let points = mouth_points(&face, head, &Parts::new());
    let grit = points.len() - 2 * STROKES[STROKES.len() - 1];
    let last = STROKES[STROKES.len() - 1];
    let rings = ROWS * COLUMNS + 2 * STROKES[..RINGS_AT].iter().sum::<usize>();
    let glosses = ROWS * COLUMNS + 2 * STROKES[..GLOSS_AT].iter().sum::<usize>();
    let bolds = ROWS * COLUMNS + 2 * STROKES[..BOLD_AT].iter().sum::<usize>();
    for (i, p) in points.into_iter().enumerate() {
        let uv = if i < ROWS * COLUMNS {
            vec2(MOUTH_U, ROW_V[ROWS - 1 - i / COLUMNS])
        } else if (rings..rings + 4 * RING).contains(&i) {
            // Outer row (white) then inner (the rim), per eye, round from the outer side.
            let (row, k) = ((i - rings) / RING % 2, (i - rings) % RING);
            vec2(lerp(RING_FROM, RING_TO, k as f32 / (RING - 1) as f32), if row == 0 { 0.9 } else { 0.02 })
        } else if (bolds..bolds + 4 * BOLD).contains(&i) {
            vec2(BROW_U, 0.5)
        } else if (glosses..glosses + 4 * GLOSS).contains(&i) {
            // The edge, then the middle.
            vec2(GLOSS_U, if (i - glosses) / GLOSS % 2 == 0 { 0.98 } else { 0.02 })
        } else if i >= grit {
            // Bottom row, then top, each from one corner to the other.
            let k = (i - grit) % last;
            let u = lerp(TEETH_FROM, TEETH_TO, k as f32 / (last - 1) as f32);
            vec2(u, if i - grit < last { 0.985 } else { 0.015 })
        } else {
            // The lash colour is the same all down its column: v tells the lines along shut lids
            // (which only thicken the lash) from the strokes drawn on the face.
            let lid_lines = ROWS * COLUMNS + 2 * STROKES[..4].iter().sum::<usize>();
            vec2(LASH_U, if i >= lid_lines { LID_LINE_V } else { STROKE_V })
        };
        mesh.push(warp.point(Part::Face, p), uv, 0.0);
    }
    // `Mesh::grid` would drop the folded triangles.
    for r in 0..ROWS - 1 {
        for c in 0..COLUMNS - 1 {
            let at = |r: usize, c: usize| (r * COLUMNS + c) as u32;
            let [a, b, d, e] = [at(r, c), at(r, c + 1), at(r + 1, c + 1), at(r + 1, c)];
            mesh.indices.extend([a, b, d, a, d, e]);
        }
    }
    let mut first = (ROWS * COLUMNS) as u32;
    for n in STROKES.map(|n| n as u32) {
        for k in 0..n - 1 {
            let [a, b, d, e] = [first + k, first + k + 1, first + n + k + 1, first + n + k];
            mesh.indices.extend([a, b, d, a, d, e]);
        }
        first += 2 * n;
    }
    mesh
}

/// One expression as offsets of vertices, ready to be a morph target.
pub struct Expression {
    pub name: String,
    /// `(primitive, offset of each of its vertices)`, only for primitives that move.
    pub targets: Vec<(usize, Vec<Vec3>)>,
    /// Whether the eyes are mostly shut, and whether the mouth opens: for VRM's overrides.
    pub shuts_eyes: bool,
    pub opens_mouth: bool,
}

/// How far an expression moves the brows and lids from rest, in eye heights, on the
/// character's left (both sides move alike unless a part is sided).
#[derive(Clone, Copy, Debug)]
pub struct Strength {
    /// The inner end of the brow, up (+) or down.
    pub brow_inner: f32,
    /// The brow's middle, up (+) or down.
    pub brow_middle: f32,
    /// The brow's slant, in degrees: + when the inner end comes down against the outer, as in anger.
    pub brow_slant_deg: f32,
    /// The upper lid at the eye's middle, down (+) or up.
    pub lid: f32,
    /// After the expression, how the brow runs from its inner end: degrees up toward the outer
    /// end, over the whole brow and over its inner half. An angry brow rises from the nose.
    pub brow_angle_deg: f32,
    pub inner_half_deg: f32,
}

pub fn strength(c: &Character, parts: &Parts) -> Strength {
    let head = Head::new(c);
    let face = Face::new(c, &head);
    let moved = |p: Vec2| {
        let q = face.point(&head, vec3(p.x, p.y, head.depth_at(p.x, p.y)), parts);
        vec2(q.x, q.y)
    };
    let (inner, outer, line) = &face.brows[0];
    let middle = line[line.len() / 2];
    let (inner2, outer2, middle2) = (moved(*inner), moved(*outer), moved(middle));
    let eye = &face.eyes[0];
    let slant = |a: Vec2, b: Vec2| ((b.y - a.y) / (b.x - a.x).abs().max(1e-6)).atan().to_degrees();
    let centre = eye.centre;
    let o = face.opening(0, centre.x, &Side(parts, 0));
    Strength {
        brow_inner: (inner2.y - inner.y) / eye.height,
        brow_middle: (middle2.y - middle.y) / eye.height,
        brow_slant_deg: slant(inner2, outer2) - slant(*inner, *outer),
        lid: (o.was_upper - o.upper) / eye.height,
        brow_angle_deg: slant(inner2, outer2),
        inner_half_deg: slant(inner2, middle2),
    }
}

/// For each expression, the share of skin triangles round the brows that the morph folds over
/// or squeezes to under a third of their area. A folded brow region draws the brow as a dark
/// smear with kinks at both ends.
pub fn brow_folds(c: &Character, extra: &[(String, Parts)]) -> Vec<(String, f32)> {
    let head = Head::new(c);
    let face = Face::new(c, &head);
    let mesh = head.unposed_mesh();
    let area = |a: Vec3, b: Vec3, c: Vec3| ((b.x - a.x) * (c.y - a.y) - (c.x - a.x) * (b.y - a.y)) * 0.5;
    // Above the lash: the opening below closes on purpose.
    let above_lash = |p: Vec3| {
        face.lids.iter().all(|lids| {
            p.x < lids.from - 0.01 || p.x > lids.to + 0.01 || p.y > height_at(&lids.upper, p.x.clamp(lids.from, lids.to)) + face.lash * 1.6 + 0.008
        })
    };
    let near_brow = |p: Vec3| {
        p.z > 0.02
            && above_lash(p)
            && face.brows.iter().any(|(inner, outer, by_x)| {
                let (low, high) = (inner.x.min(outer.x) - 0.02, inner.x.max(outer.x) + 0.02);
                p.x > low && p.x < high && (p.y - height_at(by_x, p.x)).abs() < 0.07
            })
    };
    of(c)
        .into_iter()
        .chain(extra.iter().cloned())
        .map(|(name, parts)| {
            let moved: Vec<Vec3> = mesh.positions.iter().map(|&p| face.point(&head, p, &parts)).collect();
            let (mut all, mut folded) = (0usize, 0usize);
            for t in mesh.indices.chunks_exact(3) {
                let [a, b, d] = [t[0], t[1], t[2]].map(|i| i as usize);
                let centre = (mesh.positions[a] + mesh.positions[b] + mesh.positions[d]) / 3.0;
                let rest = area(mesh.positions[a], mesh.positions[b], mesh.positions[d]);
                if !near_brow(centre) || rest.abs() < 1e-9 {
                    continue;
                }
                all += 1;
                let now = area(moved[a], moved[b], moved[d]);
                folded += usize::from(now / rest < 0.33);
            }
            (name, folded as f32 / all.max(1) as f32)
        })
        .collect()
}

/// The morph targets of every expression of `c` on its built primitives.
pub fn build(c: &Character, head: &Head, primitives: &[Primitive]) -> Vec<Expression> {
    build_list(c, head, primitives, of(c))
}

/// The morph targets of the given expressions.
pub fn build_list(c: &Character, head: &Head, primitives: &[Primitive], list: Vec<(String, Parts)>) -> Vec<Expression> {
    let face = Face::new(c, head);
    let warp = Warp::new(c);
    let skin = head.unposed_mesh().positions;
    let mouth_rest = mouth_points(&face, head, &Parts::new());
    list
        .into_iter()
        .map(|(name, parts)| {
            let mut targets = Vec::new();
            for (index, primitive) in primitives.iter().enumerate() {
                let now = &primitive.mesh.positions;
                let moved = |from: Vec3, to: Vec3| warp.point(Part::Face, to) - warp.point(Part::Face, from);
                let offsets: Vec<Vec3> = match (primitive.part, primitive.group) {
                    (Part::Face, "head") => skin
                        .iter()
                        .map(|&p| moved(p, face.squash(face.point(head, p, &parts), &parts)))
                        .collect(),
                    (Part::Face, "mouth") => mouth_points(&face, head, &parts)
                        .into_iter()
                        .zip(&mouth_rest)
                        .map(|(to, &from)| moved(from, face.squash(to, &parts)))
                        .collect(),
                    (Part::Ear | Part::Hair, _) => now.iter().map(|&p| face.squash(p, &parts) - p).collect(),
                    _ => continue,
                };
                if offsets.iter().any(|d| d.length_squared() > 1e-8) {
                    targets.push((index, offsets));
                }
            }
            let side = |i, name| Side(&parts, i).n(name);
            let shuts_eyes = (0..2).any(|i| side(i, "eye_close") >= 0.5);
            let opens_mouth = side(0, "mouth_open") > 0.1;
            Expression { name, targets, shuts_eyes, opens_mouth }
        })
        .collect()
}

/// The parts and the built-in expressions, for `params` and the guide.
pub fn document() -> String {
    let mut out = String::from(
        "\n## [expressions]\n\nEach expression is amounts of the parts below and is exported as a VRM expression (one morph target). \
         `[expressions.happy]` lays its values over the built-in ones; a new name (it needs an underscore) adds an expression. \
         `_l` / `_r` after a sided part means the character's own left / right only.\n\n| part | range | sided | meaning |\n|---|---|---|---|\n",
    );
    for (name, low, high, sided, doc) in PARTS {
        out += &format!("| `{name}` | {low}..{high} | {} | {doc} |\n", if *sided { "yes" } else { "" });
    }
    out += "\n| built-in expression | parts |\n|---|---|\n";
    for e in defaults() {
        let parts: Vec<String> = e.parts.iter().map(|(k, v)| format!("{k} {v}")).collect();
        out += &format!("| `{}` | {} |\n", e.name, parts.join(", "));
    }
    out
}
