//! The parts of a weapon, in the grip's frame: the right hand holds at the origin, the blade or
//! barrel runs along -Z, the edge faces -Y and the flats face ±X.

use super::solid::{Group, Solid, ball, bezier, gem, loft, oval, sweep, torus, tube, turned};
use super::spec::Spec;
use glam::{Vec2, Vec3, vec2, vec3};

const STEEL: f32 = 7850.0;
const BRASS: f32 = 8500.0;
const GRIP: f32 = 850.0;
const WOOD: f32 = 720.0;
const CLOTH: f32 = 400.0;
const CRYSTAL: f32 = 2600.0;
const POLYMER: f32 = 1200.0;

#[derive(Default)]
pub struct Made {
    pub solids: Vec<Solid>,
    /// Mass inside other solids, as `(kg, centre)`: a tang inside its grip.
    pub hidden_mass: Vec<(f32, Vec3)>,
    /// Length of what the first hand closes round.
    pub hold: f32,
    /// Haft behind the hand, bare of any cap.
    pub behind: f32,
    /// Where along Z a second hand may lie, if the weapon has a place for one.
    pub second_span: Option<(f32, f32)>,
    pub second: Option<Vec3>,
    pub muzzle: Option<Vec3>,
    /// Named places on the weapon, in the grip frame.
    pub sockets: Vec<(&'static str, Vec3)>,
}

impl Made {
    fn add(&mut self, solid: Solid) {
        self.solids.push(solid);
    }
}

/// `1 + share * anime`: how much the setting widens something.
fn wider(spec: &Spec, share: f32) -> f32 {
    1.0 + share * spec.num("", "anime")
}

struct Blade {
    origin: Vec3,
    forward: Vec3,
    length: f32,
    width: f32,
    thickness: f32,
    curve: f32,
}

/// Width factor along a blade.
fn profile(name: &str, s: f32) -> f32 {
    match name {
        "leaf" => 0.78 + 0.5 * (-((s - 0.62) / 0.3).powi(2)).exp(),
        "flare" => 1.0 + 0.6 * s * s,
        "waist" => 1.0 - 0.28 * (s * std::f32::consts::PI).sin(),
        _ => 1.0,
    }
}

/// One cross-section of a blade: where along the path, its lower and upper edge across the
/// blade, and its thickness.
struct Station {
    at: Vec3,
    low: f32,
    high: f32,
    thick: f32,
    s: f32,
}

impl Blade {
    /// A point on the blade half way along it.
    fn middle(&self, spec: &Spec) -> Vec3 {
        let (stations, _) = self.stations(spec);
        let s = stations.iter().min_by(|a, b| (a.s - 0.5).abs().total_cmp(&(b.s - 0.5).abs())).unwrap();
        s.at + Vec3::X.cross(self.forward) * (s.low + s.high) / 2.0
    }

    fn stations(&self, spec: &Spec) -> (Vec<Station>, Option<Vec3>) {
        let up = Vec3::X.cross(self.forward);
        let tip = spec.word("blade", "tip");
        let tip_length = if tip == "flat" { 0.0 } else { (spec.num("blade", "tip_length") / self.length).min(0.9) };
        let from = 1.0 - tip_length;
        let path = |s: f32| self.origin + self.forward * (s * self.length) + up * (self.curve * s * s);
        let mut all: Vec<f32> = (0..=16).map(|i| from * i as f32 / 16.0).collect();
        if tip != "flat" {
            all.extend((1..=12).map(|i| from + tip_length * (i as f32 / 12.0 * std::f32::consts::FRAC_PI_2).sin() * 0.985));
        }
        let shape = |s: f32| {
            let k = if tip == "flat" { 0.0 } else { ((s - from) / tip_length.max(1e-4)).clamp(0.0, 1.0) };
            let half = self.width / 2.0 * profile(spec.word("blade", "profile"), s) * (1.0 - spec.num("blade", "taper") * s);
            let (mut low, mut high) = (-half, half);
            match tip {
                "kissaki" => {
                    high -= 0.16 * half * k;
                    low += (high - low) * (1.0 - (1.0 - k * k).max(0.0).sqrt());
                }
                "clip" => {
                    let end = -0.55 * half;
                    high += (end - high) * k.powf(0.85);
                    low += (end - low) * k.powf(2.5);
                }
                "round" => {
                    let m = (1.0 - k * k).max(0.0).sqrt();
                    (low, high) = (low * m, high * m);
                }
                _ => {
                    let m = 1.0 - k.powf(1.6);
                    (low, high) = (low * m, high * m);
                }
            }
            let thick = (self.thickness * (1.0 - 0.35 * s) * (1.0 - 0.7 * k * k)).max(0.0006);
            (low, high.max(low + 0.0006), thick)
        };
        let stations = all
            .iter()
            .map(|&s| {
                let (low, high, thick) = shape(s);
                Station { at: path(s), low, high, thick, s }
            })
            .collect();
        let end = (tip != "flat").then(|| {
            let (low, high, _) = shape(1.0);
            path(1.0) + up * (low + high) / 2.0
        });
        (stations, end)
    }

    /// The blade as its flat and its bright bevelled edge or edges.
    fn make(&self, spec: &Spec, made: &mut Made) {
        let (stations, end) = self.stations(spec);
        let path: Vec<Vec3> = stations.iter().map(|s| s.at).collect();
        let one = spec.int("blade", "edges") == 1;
        let sections = |f: &dyn Fn(&Station) -> Vec<Vec2>| stations.iter().map(f).collect::<Vec<_>>();
        let lower = |s: &Station| s.low + (s.high - s.low) * if one { 0.42 } else { 0.24 };
        let upper = |s: &Station| s.high - (s.high - s.low) * 0.24;
        let side = |s: &Station| s.thick * if one { 0.5 } else { 0.42 };
        let mut strips: Vec<(&str, Vec<Vec<Vec2>>)> = vec![("edge", sections(&|s| vec![vec2(s.low, 0.0), vec2(lower(s), side(s)), vec2(lower(s), -side(s))]))];
        if one {
            strips.push(("blade", sections(&|s| vec![vec2(lower(s), s.thick / 2.0), vec2(s.high, 0.38 * s.thick), vec2(s.high, -0.38 * s.thick), vec2(lower(s), -s.thick / 2.0)])));
        } else {
            let mid = |s: &Station| (s.low + s.high) / 2.0;
            strips.push(("blade", sections(&|s| {
                let t = side(s);
                vec![vec2(lower(s), t), vec2(mid(s), s.thick / 2.0), vec2(upper(s), t), vec2(upper(s), -t), vec2(mid(s), -s.thick / 2.0), vec2(lower(s), -t)]
            })));
            strips.push(("edge", sections(&|s| vec![vec2(upper(s), side(s)), vec2(s.high, 0.0), vec2(upper(s), -side(s))])));
        }
        // The faces where strips meet are inside the blade.
        let seam: f32 = stations.windows(2).map(|w| w[0].at.distance(w[1].at) * (w[0].thick + w[1].thick) / 2.0 * if one { 1.0 } else { 0.84 }).sum();
        for (i, (color, sections)) in strips.iter().enumerate() {
            let mut solid = sweep(&path, Vec3::X, sections, None, end).is("blade", color, STEEL);
            if i == 0 {
                solid.hidden = seam * if one { 2.0 } else { 4.0 };
            }
            made.add(solid);
        }
        if spec.flag("blade", "fuller") {
            let up = Vec3::X.cross(self.forward);
            let part: Vec<&Station> = stations.iter().filter(|s| s.s > 0.02 && s.s < 0.68).collect();
            for face in [-1.0, 1.0] {
                let path: Vec<Vec3> = part.iter().map(|s| s.at + up * (s.low + s.high) / 2.0 + Vec3::X * face * s.thick / 2.0).collect();
                let sections: Vec<Vec<Vec2>> = part.iter().map(|s| oval((s.high - s.low) * 0.09, 0.0009, 4.0, 8)).collect();
                if path.len() > 1 {
                    made.add(sweep(&path, Vec3::X, &sections, None, None).is("inlay", "accent", 0.0).detail());
                }
            }
        }
    }
}

/// Cords with a bead and a tuft, hanging from `at`.
fn tassel(spec: &Spec, at: Vec3, made: &mut Made) {
    let length = spec.num("ornament", "tassel");
    if length <= 0.0 {
        return;
    }
    let wire = spec.num("ornament", "cord") * wider(spec, 0.7) / 2.0;
    let knot = at + vec3(0.0, -length * 0.55, length * 0.2);
    made.add(tube(&bezier(at, at + vec3(0.0, -length * 0.1, length * 0.22), knot, 14), |_| wire, 8).is("cord", "accent", CLOTH).soft());
    made.add(ball(knot, Vec3::splat(wire * 2.4)).is("bead", "metal", BRASS * 0.4).soft());
    let down = |f: f32| knot + vec3(0.0, -length * f, length * 0.05 * f);
    let tuft = [down(0.0), down(0.16), down(0.45)];
    made.add(tube(&tuft, |s| wire * (1.6 + 1.8 * s), 10).is("tuft", "accent", CLOTH).soft());
}

#[allow(clippy::needless_late_init)]
fn guard(spec: &Spec, z: f32, collar: (f32, f32), made: &mut Made) -> f32 {
    let style = spec.word("guard", "style");
    if style == "none" {
        return 0.0;
    }
    let span = spec.num("guard", "span") * wider(spec, 0.2);
    let thick = spec.num("guard", "thickness") * wider(spec, 0.4);
    let centre = vec3(0.0, 0.0, z - thick / 2.0);
    made.sockets.push(("guard", centre));
    // Half the guard's depth across the flats, where gems sit.
    let face;
    match style {
        "disc" | "square" => {
            let (e, wide) = if style == "disc" { (2.0, 0.86) } else { (4.5, 0.9) };
            let (y, x) = (span / 2.0, span / 2.0 * wide);
            let h = thick / 2.0;
            made.add(turned(&[(centre.z - h, x * 0.92, y * 0.92), (centre.z - h * 0.5, x, y), (centre.z + h * 0.5, x, y), (centre.z + h, x * 0.92, y * 0.92)], e, 28).is("guard", "metal", BRASS * 0.6));
            face = x * 0.5;
        }
        "cross" => {
            let path: Vec<Vec3> = (0..=12).map(|i| centre + vec3(0.0, (i as f32 / 12.0 - 0.5) * span, 0.0)).collect();
            let sections: Vec<Vec<Vec2>> = (0..=12)
                .map(|i| {
                    let out = (i as f32 / 6.0 - 1.0).abs();
                    oval(thick / 2.0 * (1.0 - 0.25 * out), thick * 0.6 * (1.0 - 0.35 * out), 3.0, 12)
                })
                .collect();
            made.add(sweep(&path, Vec3::X, &sections, None, None).is("guard", "metal", BRASS));
            for end in [path[0], path[12]] {
                made.add(ball(end, Vec3::splat(thick * 0.62)).is("guard", "metal", BRASS * 0.7));
            }
            made.add(ball(centre, vec3(thick * 0.85, thick * 1.2, thick * 0.8)).is("guard", "metal", BRASS));
            face = thick * 0.82;
        }
        _ => {
            let wing = style == "wing";
            for side in [-1.0, 1.0] {
                let feathers: &[(f32, f32, f32)] = if wing { &[(1.0, 0.30, 1.0), (0.66, -0.06, 0.7)] } else { &[(1.0, 0.36, 1.0)] };
                for &(reach, lift, size) in feathers {
                    let out = side * span / 2.0 * reach;
                    let mid = centre + vec3(0.0, out * if wing { 0.55 } else { 1.1 }, if wing { thick * 0.4 } else { 0.0 });
                    let tip = centre + vec3(0.0, out, -span * lift);
                    let path = bezier(centre, mid, tip, 14);
                    let sections: Vec<Vec<Vec2>> = (0..=14)
                        .map(|i| {
                            let s = i as f32 / 14.0 * 0.93;
                            oval(thick * 0.72 * size * (1.0 - s * s * 0.85), thick * 0.5 * size * (1.0 - 0.6 * s), 2.6, 10)
                        })
                        .collect();
                    made.add(sweep(&path, Vec3::X, &sections, None, None).is("guard", if size < 1.0 { "accent" } else { "metal" }, BRASS * 0.35));
                }
            }
            made.add(ball(centre, vec3(thick * 0.85, thick * 1.25, thick * 1.0)).is("guard", "metal", BRASS * 0.7));
            face = thick * 0.82;
        }
    }
    // The collar round the root of the blade.
    let (cx, cy) = collar;
    let top = z - thick;
    made.add(turned(&[(top - 0.028, cx, cy), (top + thick * 0.3, cx * 1.1, cy * 1.05)], 3.0, 16).is("collar", "metal", BRASS * 0.5));
    if spec.has("ornament") && spec.flag("ornament", "gems") {
        let size = (thick * 0.7).max(0.01) * wider(spec, 0.2);
        for side in [-1.0, 1.0] {
            made.add(gem(centre + Vec3::X * side * face, Vec3::X * side, size * 0.75, size, 6).is("gem", "gem", CRYSTAL));
        }
    }
    thick
}

/// Sword, katana, greatsword and dagger.
fn bladed(spec: &Spec, hand: f32, made: &mut Made) {
    let length = spec.num("grip", "length");
    // The right hand sits against the guard.
    let front = (hand / 2.0 + 0.008).min(length / 2.0);
    let back = length - front;
    let radius = spec.num("grip", "radius") * wider(spec, 0.08);
    let blade_width = spec.num("blade", "width") * wider(spec, 0.35);
    let blade_thick = spec.num("blade", "thickness") * wider(spec, 0.7);
    let collar = (blade_thick / 2.0 + 0.0025, blade_width / 2.0 * profile(spec.word("blade", "profile"), 0.0) + 0.0015);
    let guard_thick = guard(spec, -front, collar, made);

    let blade = Blade {
        origin: vec3(0.0, 0.0, -front - guard_thick + 0.006),
        forward: Vec3::NEG_Z,
        length: spec.num("blade", "length") + 0.006,
        width: blade_width,
        thickness: blade_thick,
        curve: spec.num("blade", "curve"),
    };
    blade.make(spec, made);

    // A katana's grip is oval; the others are nearly round.
    let (x, y) = if spec.kind == "katana" { (radius * 0.86, radius * 1.16) } else { (radius * 0.94, radius * 1.04) };
    made.add(turned(&[(-front - 0.004, x, y), (-front + length * 0.12, x * 0.95, y * 0.95), (back - length * 0.4, x * 0.9, y * 0.9), (back, x * 1.02, y * 1.02)], 2.4, 20).is("grip", "grip", GRIP));
    made.hold = length;
    made.behind = back;
    made.second_span = Some((-front, back));
    let wraps = spec.int("grip", "wraps");
    let step = length / wraps.max(1) as f32;
    for i in 0..wraps {
        let z = -front + (i as f32 + 0.5) * step;
        match spec.word("grip", "wrap") {
            "diamonds" => {
                for side in [-1.0, 1.0] {
                    let at = vec3(side * x * 0.9, 0.0, z);
                    let mut s = gem(at, Vec3::Z, step * 0.42, y * 0.62, 4);
                    s.map(|p| at + (p - at) * vec3(0.3, 1.0, 1.0));
                    made.add(s.is("wrap", "wrap", 0.0).detail());
                }
            }
            "bands" => {
                let mut s = torus(vec3(0.0, 0.0, z), Vec3::Z, 1.0, 0.14);
                s.map(|p| vec3(p.x * x * 0.93, p.y * y * 0.93, z + (p.z - z) * radius));
                made.add(s.is("wrap", "wrap", 0.0).detail());
            }
            _ => {}
        }
    }

    let size = spec.num("pommel", "size") * wider(spec, 0.25);
    let end = match spec.word("pommel", "style") {
        "cap" => {
            made.add(turned(&[(back - 0.006, x * 1.1, y * 1.1), (back + size * 0.6, x * 1.12, y * 1.12), (back + size, x * 0.75, y * 0.75)], 2.4, 20).is("pommel", "metal", BRASS * 0.6));
            back + size
        }
        "ball" => {
            made.add(turned(&[(back - 0.006, x * 0.9, y * 0.9), (back + size * 0.5, x * 0.8, y * 0.8)], 2.0, 16).is("pommel", "metal", BRASS));
            made.add(ball(vec3(0.0, 0.0, back + size), vec3(size * 0.85, size, size)).is("pommel", "metal", BRASS * 0.5));
            back + size * 2.0
        }
        "gem" => {
            made.add(turned(&[(back - 0.006, x * 1.1, y * 1.1), (back + size * 0.5, x * 1.35, y * 1.35), (back + size * 0.7, x * 0.9, y * 0.9)], 2.4, 20).is("pommel", "metal", BRASS));
            made.add(gem(vec3(0.0, 0.0, back + size * 1.35), Vec3::Z, size, size * 0.75, 6).is("pommel", "gem", CRYSTAL));
            back + size * 2.35
        }
        "ring" => {
            let wire = size * 0.26;
            made.add(turned(&[(back - 0.006, x * 1.05, y * 1.05), (back + size * 0.4, x * 0.8, y * 0.8)], 2.4, 16).is("pommel", "metal", BRASS));
            made.add(torus(vec3(0.0, 0.0, back + size * 1.15), Vec3::X, size, wire).is("pommel", "metal", STEEL * 0.5));
            back + size * 2.15 + wire
        }
        "spike" => {
            made.add(turned(&[(back - 0.006, x * 1.1, y * 1.1), (back + size * 0.5, x * 1.15, y * 1.15), (back + size * 2.4, 0.001, 0.001)], 2.0, 16).is("pommel", "metal", STEEL * 0.7));
            back + size * 2.4
        }
        _ => back,
    };
    // The tang runs inside the grip.
    let tang = length * 0.8 * blade.width * 0.6 * blade.thickness * 0.85;
    made.hidden_mass.push((tang * (STEEL - GRIP), vec3(0.0, 0.0, -front + length * 0.4)));
    tassel(spec, vec3(0.0, 0.0, (end - 0.006).min(back + size * 0.2)), made);
}

/// The haft of a pole weapon; returns where its far end is.
fn haft(spec: &Spec, hand: f32, made: &mut Made) -> f32 {
    let (length, butt) = (spec.num("haft", "length"), spec.num("haft", "butt"));
    let top = -(length - butt);
    let r = spec.num("haft", "radius") * wider(spec, 0.2);
    made.add(turned(&[(top, r * 0.94, r * 0.94), (0.0_f32.clamp(top + 0.001, butt - 0.001), r, r), (butt, r, r)], 2.0, 16).is("haft", "haft", WOOD));
    made.hold = length;
    made.behind = butt;
    made.second_span = Some((top, butt));
    let gap = spec.num("haft", "gap");
    for z in [0.0, gap] {
        let (a, b) = ((z - hand * 0.75).max(top), (z + hand * 0.75).min(butt));
        if b > a {
            made.add(turned(&[(a, r * 1.04, r * 1.04), (a + 0.006, r * 1.14, r * 1.14), (b - 0.006, r * 1.14, r * 1.14), (b, r * 1.04, r * 1.04)], 2.0, 16).is("wrap", "grip", 0.0).detail());
        }
    }
    let bands = spec.int("haft", "wraps");
    for i in 0..bands {
        let z = top + (length * (i as f32 + 1.0) / (bands as f32 + 1.0));
        made.add(turned(&[(z - 0.016, r * 1.05, r * 1.05), (z - 0.01, r * 1.25, r * 1.25), (z + 0.01, r * 1.25, r * 1.25), (z + 0.016, r * 1.05, r * 1.05)], 2.0, 16).is("band", "metal", BRASS * 0.12).detail());
    }
    match spec.word("haft", "cap") {
        "spike" => made.add(turned(&[(butt - 0.02, r * 1.2, r * 1.2), (butt + 0.02, r * 1.35, r * 1.35), (butt + 0.11, 0.001, 0.001)], 2.0, 14).is("cap", "metal", STEEL * 0.2)),
        "cap" => made.add(turned(&[(butt - 0.03, r * 1.25, r * 1.25), (butt + 0.012, r * 1.35, r * 1.35), (butt + 0.022, r, r)], 2.0, 14).is("cap", "metal", BRASS * 0.2)),
        "ball" => made.add(ball(vec3(0.0, 0.0, butt + r * 1.1), Vec3::splat(r * 1.6)).is("cap", "metal", BRASS * 0.2)),
        _ => {}
    }
    top
}

fn socket(spec: &Spec, top: f32, made: &mut Made) -> f32 {
    let r = spec.num("haft", "radius") * wider(spec, 0.2);
    made.add(turned(&[(top - 0.025, r * 0.8, r * 0.95), (top - 0.005, r * 1.35, r * 1.35), (top + 0.05, r * 1.15, r * 1.15), (top + 0.09, r * 1.28, r * 1.28), (top + 0.1, r, r)], 2.0, 16).is("socket", "metal", BRASS * 0.12));
    r
}

fn spear(spec: &Spec, hand: f32, made: &mut Made) {
    let top = haft(spec, hand, made);
    socket(spec, top, made);
    let blade = Blade {
        origin: vec3(0.0, 0.0, top - 0.015),
        forward: Vec3::NEG_Z,
        length: spec.num("blade", "length"),
        width: spec.num("blade", "width") * wider(spec, 0.35),
        thickness: spec.num("blade", "thickness") * wider(spec, 0.7),
        curve: spec.num("blade", "curve"),
    };
    blade.make(spec, made);
    made.sockets.push(("head", blade.middle(spec)));
    tassel(spec, vec3(0.0, 0.0, top + 0.06), made);
}

fn scythe(spec: &Spec, hand: f32, made: &mut Made) {
    let top = haft(spec, hand, made);
    let r = socket(spec, top, made);
    // Out to the edge side of the haft and hooking back toward the wielder.
    let blade = Blade {
        origin: vec3(0.0, r * 0.9, top + 0.025),
        forward: Vec3::NEG_Y,
        length: spec.num("blade", "length"),
        width: spec.num("blade", "width") * wider(spec, 0.3),
        thickness: spec.num("blade", "thickness") * wider(spec, 0.7),
        curve: -spec.num("blade", "curve"),
    };
    blade.make(spec, made);
    made.sockets.push(("head", blade.middle(spec)));
    let k = wider(spec, 0.25);
    let spike = bezier(vec3(0.0, 0.0, top + 0.02), vec3(0.0, 0.08 * k, top + 0.02), vec3(0.0, 0.15 * k, top + 0.09), 10);
    made.add(tube(&spike, |s| 0.016 * k * (1.0 - 0.93 * s), 10).is("spike", "metal", STEEL * 0.35));
    made.add(ball(vec3(0.0, 0.0, top + 0.015), Vec3::splat(r * 1.9)).is("boss", "metal", BRASS * 0.1));
    if spec.flag("ornament", "gems") {
        for side in [-1.0, 1.0] {
            made.add(gem(vec3(side * r * 1.85, 0.0, top + 0.015), Vec3::X * side, r * 0.8, r * 1.1, 6).is("gem", "gem", CRYSTAL));
        }
    }
    tassel(spec, vec3(0.0, 0.0, top + 0.08), made);
}

fn warhammer(spec: &Spec, hand: f32, made: &mut Made) {
    let top = haft(spec, hand, made);
    let k = wider(spec, 0.25);
    let width = spec.num("hammer", "width") * k;
    let face = spec.num("hammer", "face") * k / 2.0;
    let fill = spec.num("hammer", "fill");
    let style = spec.word("hammer", "style");
    let back = spec.word("hammer", "back");
    let z = top - face * 0.4;
    made.sockets.push(("head", vec3(0.0, 0.0, z)));
    // The head lies across the haft: its axis is Y, the striking face at -Y, the swing's way.
    // Stations: (fraction of the width along Y, scale across the swing, scale along the haft).
    let block = |stations: &[(f32, f32, f32)], round: f32| {
        let rings: Vec<Vec<Vec3>> = stations.iter().map(|&(y, sx, sz)| oval(face * 0.85 * sx, face * sz, round, 18).iter().map(|q| vec3(q.x, y * width, z + q.y)).collect()).collect();
        loft(&rings, None, None)
    };
    let (stations, round, bands): (Vec<(f32, f32, f32)>, f32, Vec<f32>) = match style {
        "mallet" => (vec![(-0.5, 0.9, 0.9), (-0.47, 1.0, 1.0), (0.47, 1.0, 1.0), (0.5, 0.9, 0.9)], 2.6, vec![-0.4, 0.0, 0.4]),
        "drum" => {
            let mut v = vec![(-0.5, 0.92, 0.92), (-0.47, 1.08, 1.08), (-0.36, 1.08, 1.08), (-0.33, 0.86, 0.86), (-0.17, 0.8, 0.8), (-0.13, 1.0, 1.0), (0.13, 1.0, 1.0), (0.17, 0.8, 0.8)];
            v.extend([(0.33, 0.86, 0.86), (0.36, 1.08, 1.08), (0.47, 1.08, 1.08), (0.5, 0.92, 0.92)]);
            (v, 4.0, vec![-0.415, -0.15, 0.15])
        }
        _ => {
            // A broad flat face, slightly proud at its rim, a waist where the haft passes, then the back.
            let mut v = vec![(-0.5, 0.94, 0.94), (-0.47, 1.0, 1.0), (-0.36, 1.0, 1.0), (-0.3, 0.86, 0.9), (-0.08, 0.78, 0.82), (0.08, 0.78, 0.82)];
            match back {
                "flat" => v.extend([(0.3, 0.86, 0.9), (0.36, 1.0, 1.0), (0.47, 1.0, 1.0), (0.5, 0.94, 0.94)]),
                "spike" => v.extend([(0.2, 0.6, 0.7), (0.36, 0.36, 0.42), (0.5, 0.2, 0.2), (0.8, 0.07, 0.07)]),
                _ => v.extend([(0.16, 0.8, 0.9), (0.3, 0.6, 0.7), (0.42, 0.4, 0.45), (0.52, 0.2, 0.22)]),
            }
            (v, 4.0, vec![-0.4, -0.2])
        }
    };
    made.add(block(&stations, round).is("hammer", "head", STEEL * fill));
    for y in bands {
        let s = if y < -0.3 { 1.1 } else { 1.04 };
        made.add(block(&[(y - 0.022, s, s), (y + 0.022, s, s)], round).is("trim", "metal", 0.0).detail());
    }
    made.add(turned(&[(top + 0.07, 0.017 * k, 0.017 * k), (top + 0.05, 0.027 * k, 0.027 * k), (z + face * 0.5, 0.027 * k, 0.027 * k)], 2.0, 14).is("socket", "metal", BRASS * 0.12));
    let spike = spec.num("hammer", "top_spike") * k;
    if spike > 0.0 {
        made.add(turned(&[(z - face - spike, 0.001, 0.001), (z - face - spike * 0.25, face * 0.2, face * 0.2), (z - face * 0.8, face * 0.34, face * 0.34)], 2.0, 12).is("spike", "metal", STEEL * 0.3));
    }
    if spec.flag("ornament", "gems") {
        for side in [-1.0, 1.0] {
            made.add(gem(vec3(side * face * 0.85, 0.0, z), Vec3::X * side, face * 0.28, face * 0.5, 6).is("gem", "gem", CRYSTAL));
        }
    }
    tassel(spec, vec3(0.0, 0.0, top + 0.06), made);
}

fn staff(spec: &Spec, hand: f32, made: &mut Made) {
    let top = haft(spec, hand, made);
    let r = socket(spec, top, made);
    let k = wider(spec, 0.25);
    let size = spec.num("head", "size") * k;
    let fill = spec.num("head", "fill");
    let wire = (0.006 * wider(spec, 0.6)).min(size * 0.25).max(0.003);
    let base = vec3(0.0, 0.0, top - 0.015);
    let prongs = spec.int("head", "prongs");
    let claws = |made: &mut Made, centre: Vec3, reach: f32, high: f32| {
        for i in 0..prongs {
            let (s, c) = (i as f32 / prongs as f32 * std::f32::consts::TAU).sin_cos();
            let out = vec3(c, s, 0.0);
            let path = bezier(base + vec3(0.0, 0.0, 0.01), vec3(0.0, 0.0, centre.z + reach * 0.9) + out * reach * 1.7, centre + out * reach * 0.82 - Vec3::Z * high, 14);
            made.add(tube(&path, |t| wire * (1.7 - 1.2 * t), 8).is("prong", "metal", BRASS * 0.4));
        }
    };
    match spec.word("head", "style") {
        "orb" => {
            let centre = base - Vec3::Z * size * 0.9;
            made.sockets.push(("head", centre));
            made.add(ball(centre, Vec3::splat(size)).is("orb", "gem", CRYSTAL * fill));
            claws(made, centre, size, size * 0.65);
        }
        "crystal" => {
            let centre = base - Vec3::Z * size * 1.7;
            made.sockets.push(("head", centre));
            made.add(gem(centre, Vec3::Z, size * 1.9, size * 0.75, 6).is("orb", "gem", CRYSTAL * fill));
            claws(made, centre, size, 0.0);
        }
        style => {
            let radius = size * 1.5;
            let centre = base - Vec3::Z * radius;
            made.sockets.push(("head", centre));
            if style == "crescent" {
                let path: Vec<Vec3> = (0..=40)
                    .map(|i| {
                        let a = (i as f32 / 40.0 * 2.0 - 1.0) * 2.55;
                        centre + vec3(0.0, a.sin() * radius, a.cos() * radius)
                    })
                    .collect();
                made.add(tube(&path, |t| (wire * 2.8 * (1.0 - (t * 2.0 - 1.0).powi(2))).max(wire * 0.25), 10).is("crescent", "metal", BRASS * 0.5));
            } else {
                made.add(torus(centre, Vec3::X, radius, wire * 1.4).is("ring", "metal", BRASS * 0.6));
            }
            made.add(tube(&[base, centre], |_| wire, 8).is("stem", "metal", BRASS));
            made.add(gem(centre, Vec3::Z, size * 0.85, size * 0.55, 6).is("orb", "gem", CRYSTAL * fill));
        }
    }
    // Loose rings threaded on the head, as on a pilgrim's staff.
    let rings = spec.int("head", "rings");
    for i in 0..rings {
        let side = if i % 2 == 0 { 1.0 } else { -1.0 };
        let a: f32 = side * (1.15 + 0.36 * (i / 2) as f32);
        let radius = size * 1.5;
        let on_head = matches!(spec.word("head", "style"), "ring" | "crescent");
        let (hook, out) = if on_head {
            (base - Vec3::Z * radius + vec3(0.0, a.sin() * radius, a.cos() * radius), vec3(0.0, a.sin(), a.cos()))
        } else {
            let (s, c) = (i as f32 / rings as f32 * std::f32::consts::TAU).sin_cos();
            (vec3(c * r * 1.2, s * r * 1.2, top + 0.02), vec3(c, s, 0.0))
        };
        let small = size * 0.36;
        let axis = out.cross(if on_head { Vec3::X } else { Vec3::Z });
        made.add(torus(hook + out * small * 0.9, axis, small, wire * 0.8).is("loose", "metal", BRASS).soft());
    }
    tassel(spec, vec3(0.0, 0.0, top + 0.08), made);
}

/// A box with rounded corners running along Z: `(z, y of its middle, half height, half width)`.
fn slab(stations: &[(f32, f32, f32, f32)], exponent: f32) -> Solid {
    let rings: Vec<Vec<Vec3>> = stations.iter().map(|&(z, y, h, w)| oval(w, h, exponent, 20).iter().map(|q| vec3(q.x, y + q.y, z)).collect()).collect();
    loft(&rings, None, None)
}

fn gun(spec: &Spec, made: &mut Made) {
    let k = wider(spec, 0.3);
    let num = |key: &str| spec.num("gun", key);
    let long = spec.kind == "rifle";
    let (tall, wide) = (num("body_height") * wider(spec, 0.15), num("body_width") * wider(spec, 0.35) / 2.0);
    let grip = num("grip_height");
    let lean = num("grip_angle").to_radians().tan();
    let fill = num("fill");
    // The frame's underside, and the back and front of the body.
    let base = grip * 0.42;
    let back = if long { 0.09 } else { 0.05 };
    let front = back - num("body_length");
    let line = base + tall * 0.68;

    let low = base + tall * 0.4;
    let mut frame = slab(&[(front + 0.006, (base + low) / 2.0, (low - base) / 2.0, wide * 0.8), (front + 0.02, (base + low) / 2.0, (low - base) / 2.0, wide * 0.92), (back - 0.004, (base + low) / 2.0, (low - base) / 2.0, wide * 0.92)], 5.0)
        .is("body", "metal", STEEL * fill);
    frame.hidden = (back - front) * wide * 1.84 * 2.0;
    made.add(frame);
    let top = base + tall;
    made.add(slab(&[(front, (low + top) / 2.0, (top - low) / 2.0 * 0.9, wide * 0.9), (front + 0.012, (low + top) / 2.0, (top - low) / 2.0, wide), (back - 0.012, (low + top) / 2.0, (top - low) / 2.0, wide), (back, (low + top) / 2.0, (top - low) / 2.0 * 0.82, wide * 0.84)], 5.0).is("body", "head", STEEL * fill));
    for side in [-1.0, 1.0] {
        let y = (low + top) / 2.0;
        let mut stripe = slab(&[(front + 0.02, y, tall * 0.05, 0.0012), (front + (back - front) * 0.55, y, tall * 0.05, 0.0012)], 4.0);
        stripe.map(|p| p + Vec3::X * side * wide);
        made.add(stripe.is("inlay", "accent", 0.0).detail());
    }

    let bore = num("bore") * k;
    let muzzle = front - num("barrel");
    made.add(turned(&[(muzzle, bore, bore), (front + 0.015, bore, bore)], 2.0, 16).map_to(vec3(0.0, line, 0.0)).is("barrel", "metal", STEEL * 0.8));
    made.add(torus(vec3(0.0, line, muzzle + bore * 0.35), Vec3::Z, bore * 0.95, bore * 0.35).is("muzzle", "accent", STEEL * 0.6));
    made.muzzle = Some(vec3(0.0, line, muzzle));

    // The pistol grip, slanting back as it goes down.
    let at = |y: f32| vec3(0.0, y, -y * lean);
    let path: Vec<Vec3> = (0..=8).map(|i| at(base + 0.012 - (grip + 0.012) * i as f32 / 8.0)).collect();
    let depth = if long { 0.021 } else { 0.025 };
    let sections: Vec<Vec<Vec2>> = (0..=8).map(|i| oval(depth * (1.0 + 0.08 * (i as f32 / 8.0 - 0.5).abs()), wide * 0.9, 3.0, 16)).collect();
    made.add(sweep(&path, Vec3::X, &sections, None, None).is("grip", "grip", POLYMER));
    made.hold = grip;
    made.behind = back;
    let bottom = base - grip;
    let plate = if long { 0.006 } else { num("magazine") * k };
    if plate > 0.0 {
        let path = [at(bottom + 0.004), at(bottom - plate)];
        let section = oval(depth * 1.14, wide * 0.98, 4.0, 16);
        made.add(sweep(&path, Vec3::X, &[section.clone(), section], None, None).is("base_plate", "metal", STEEL * 0.4));
    }

    // Trigger and its guard, ahead of the grip.
    let reach = depth + base * lean;
    let wire = 0.0032 * k;
    let start = (-reach - 0.05).max(front + 0.012);
    let guard = [vec3(0.0, base + 0.003, start), vec3(0.0, base - 0.026, start + 0.002), vec3(0.0, base - 0.038, start + 0.014), vec3(0.0, base - 0.04, -reach * 0.7), vec3(0.0, base - 0.04, -depth * 0.5 - (base - 0.04) * lean)];
    made.add(tube(&guard, |_| wire, 8).is("trigger_guard", "metal", STEEL * 0.6));
    let at_z = |z: f32| z.max(front + 0.01);
    let pull = bezier(vec3(0.0, base + 0.004, at_z(-reach - 0.018)), vec3(0.0, base - 0.012, at_z(-reach - 0.026)), vec3(0.0, base - 0.024, at_z(-reach - 0.014)), 8);
    made.add(tube(&pull, |_| wire * 1.1, 8).is("trigger", "accent", STEEL * 0.6).detail());

    if num("stock") > 0.0 {
        let end = back + num("stock");
        let mid = base + tall * 0.45;
        made.add(slab(&[(back - 0.012, mid + tall * 0.05, tall * 0.36, wide * 0.7), (back + num("stock") * 0.35, mid - tall * 0.12, tall * 0.36, wide * 0.62), (end - 0.07, mid - tall * 0.4, tall * 0.74, wide * 0.78), (end, mid - tall * 0.46, tall * 0.82, wide * 0.8)], 4.0).is("stock", "haft", WOOD * 0.9));
        made.add(slab(&[(end - 0.002, mid - tall * 0.46, tall * 0.84, wide * 0.84), (end + 0.016, mid - tall * 0.46, tall * 0.8, wide * 0.78)], 4.0).is("butt_plate", "metal", POLYMER));
    }
    if num("foregrip") > 0.0 {
        let end = front - num("foregrip");
        let y = line - tall * 0.18;
        made.add(slab(&[(end, y, tall * 0.27, wide * 0.72), (end + 0.02, y, tall * 0.36, wide * 0.86), (front - 0.01, y - tall * 0.04, tall * 0.42, wide * 0.94), (front + 0.008, y - tall * 0.04, tall * 0.42, wide * 0.94)], 3.5).is("foregrip", "haft", WOOD * 0.6));
        for i in 0..3 {
            let z = end + 0.035 + i as f32 * 0.025;
            made.add(slab(&[(z, y, tall * 0.2, wide * 0.9), (z + 0.008, y, tall * 0.2, wide * 0.9)], 4.0).is("vent", "accent", 0.0).detail());
        }
        made.second_span = Some((end, front));
    }
    if long && num("magazine") > 0.0 {
        let long = num("magazine");
        let z = (front - reach - 0.03) / 2.0;
        let path = bezier(vec3(0.0, base + 0.01, z), vec3(0.0, base - long * 0.55, z - 0.004), vec3(0.0, base - long, z - long * 0.28), 12);
        let sections: Vec<Vec<Vec2>> = (0..=12).map(|_| oval(0.027, wide * 0.62, 5.0, 16)).collect();
        made.add(sweep(&path, Vec3::X, &sections, None, None).is("magazine", "metal", STEEL * fill * 0.8));
    }
    if spec.flag("gun", "scope") {
        let y = top + 0.028 * k;
        let r = 0.016 * k;
        let (a, b) = (front + 0.05, back - 0.02);
        made.add(turned(&[(a - 0.03, r * 1.35, r * 1.35), (a + 0.01, r * 1.3, r * 1.3), (a + 0.03, r, r), (b - 0.02, r, r), (b, r * 1.2, r * 1.2), (b + 0.025, r * 1.2, r * 1.2)], 2.0, 18).map_to(vec3(0.0, y, 0.0)).is("scope", "metal", STEEL * 0.2));
        made.add(torus(vec3(0.0, y, a - 0.028), Vec3::Z, r * 1.12, r * 0.28).is("lens", "accent", CRYSTAL * 0.5));
        for z in [a + 0.045, b - 0.04] {
            made.add(slab(&[(z - 0.01, (top + y) / 2.0, (y - top) / 2.0 + 0.002, wide * 0.45), (z + 0.01, (top + y) / 2.0, (y - top) / 2.0 + 0.002, wide * 0.45)], 4.0).is("mount", "metal", STEEL * 0.5));
        }
    } else {
        let h = 0.006 * k;
        for (z, w) in [(front + 0.014, wide * 0.28), (back - 0.018, wide * 0.62)] {
            made.add(slab(&[(z - 0.007, top + h * 0.5, h, w), (z + 0.007, top + h * 0.5, h, w)], 4.0).is("sight", "metal", STEEL * 0.8).detail());
        }
    }
    made.second = Some(vec3(0.0, if num("foregrip") > 0.0 { line - tall * 0.6 } else { 0.0 }, num("gap")));
    tassel(spec, vec3(0.0, bottom + 0.012, -bottom * lean), made);
}

impl Solid {
    fn map_to(mut self, offset: Vec3) -> Solid {
        self.map(|p| p + offset);
        self
    }
}

/// A scabbard fitted to the blade, in the same frame as the blade (before it is put on).
pub fn scabbard(spec: &Spec) -> Vec<Solid> {
    let blade = Blade {
        origin: Vec3::ZERO,
        forward: Vec3::NEG_Z,
        length: spec.num("blade", "length") + 0.025,
        width: spec.num("blade", "width") * wider(spec, 0.35),
        thickness: spec.num("blade", "thickness") * wider(spec, 0.7),
        curve: spec.num("blade", "curve") * (1.0 + 0.025 / spec.num("blade", "length")).powi(2),
    };
    let up = Vec3::X.cross(blade.forward);
    let kind = spec.word("blade", "profile");
    let section = |s: f32, grow: f32| {
        let half = blade.width / 2.0 * profile(kind, s) * (1.0 - spec.num("blade", "taper") * s * 0.5);
        oval((half + 0.004) * grow, (blade.thickness / 2.0 + 0.0045) * grow, 2.8, 20)
    };
    let part = |from: f32, to: f32, grow: f32| {
        let at: Vec<f32> = (0..=16).map(|i| from + (to - from) * i as f32 / 16.0).collect();
        let path: Vec<Vec3> = at.iter().map(|&s| blade.origin + blade.forward * (s * blade.length) + up * (blade.curve * s * s)).collect();
        let sections: Vec<Vec<Vec2>> = at.iter().map(|&s| section(s, grow)).collect();
        sweep(&path, Vec3::X, &sections, None, None)
    };
    let mut all = vec![
        part(0.0, 1.0, 1.0).is("scabbard", "scabbard", WOOD * 0.7),
        part(0.0, 0.045, 1.14).is("scabbard", "metal", BRASS * 0.2),
        part(0.93, 1.005, 1.1).is("scabbard", "metal", BRASS * 0.2),
        part(0.13, 0.155, 1.22).is("scabbard", "accent", CLOTH),
        part(0.17, 0.185, 1.18).is("scabbard", "accent", CLOTH),
    ];
    for s in &mut all {
        s.group = Group::Worn;
    }
    all
}

/// The weapon in the grip frame. `hand` is the width of the wearer's hand.
pub fn make(spec: &Spec, hand: f32) -> Made {
    let mut made = Made::default();
    match spec.kind {
        "katana" | "greatsword" | "sword" | "daggers" => {
            bladed(spec, hand, &mut made);
            made.second = Some(vec3(0.0, 0.0, spec.num("grip", "gap")));
        }
        "spear" => spear(spec, hand, &mut made),
        "scythe" => scythe(spec, hand, &mut made),
        "warhammer" => warhammer(spec, hand, &mut made),
        "staff" => staff(spec, hand, &mut made),
        _ => gun(spec, &mut made),
    }
    if spec.has("haft") {
        made.second = Some(vec3(0.0, 0.0, spec.num("haft", "gap")));
    }
    if !spec.flag("", "two_handed") {
        made.second = None;
    }
    made
}
