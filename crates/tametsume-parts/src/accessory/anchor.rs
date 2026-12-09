//! Named places on a body, all found by casting rays onto the mannequin's own surface, so they
//! follow every body type. The mannequin has no face and no ears; those landmarks are placed in
//! head heights (chin 0, crown 1) as an anime head has them.

use crate::Wearer;
use glam::{Vec3, vec3};

pub const HIPS: usize = 0;
pub const SPINE: usize = 1;
pub const CHEST: usize = 2;
pub const NECK: usize = 3;
pub const HEAD: usize = 4;
pub const L_UPPER_ARM: usize = 5;
pub const L_LOWER_ARM: usize = 6;
pub const R_UPPER_ARM: usize = 8;
pub const R_LOWER_ARM: usize = 9;
pub const L_UPPER_LEG: usize = 11;
pub const R_UPPER_LEG: usize = 15;

/// Face landmarks in head heights above the chin, and half widths.
pub const EYE_Y: f32 = 0.40;
pub const EYE_X: f32 = 0.17;
pub const EYE_HALF: [f32; 2] = [0.095, 0.062];
pub const NOSE_Y: f32 = 0.28;
pub const MOUTH_Y: f32 = 0.18;
pub const LOBE_Y: f32 = 0.27;

/// The point anchors and the ring anchors, with what each is.
pub const ANCHORS: [(&str, &str); 17] = [
    ("eyes", "on the face at the eye line"),
    ("head_top", "the crown, lifted by `hair`"),
    ("head_side", "upper side of the skull, 38 degrees from the crown, lifted by `hair` (pair)"),
    ("forehead", "high on the forehead, lifted by `hair` (pair)"),
    ("head_back", "back of the skull, lifted by `hair`"),
    ("ear", "ear lobe on the side of the head (pair)"),
    ("collar", "on the collarbones (pair, or both joined)"),
    ("chest", "middle of the upper chest"),
    ("back", "between the shoulder blades"),
    ("shoulder", "the shoulder cap (pair)"),
    ("neck", "ring round the middle of the neck"),
    ("neck_base", "ring round the foot of the neck, resting on the shoulders"),
    ("waist", "ring round the narrow of the waist"),
    ("hips", "ring low on the hips"),
    ("wrist", "ring above the wrist (pair)"),
    ("upper_arm", "ring round the upper arm (pair)"),
    ("thigh", "ring round the thigh (pair)"),
];

/// A point on the body: where, the way out, up along the skin, the bone it rides.
#[derive(Clone, Copy)]
pub struct Spot {
    pub at: Vec3,
    pub out: Vec3,
    pub up: Vec3,
    pub bone: usize,
    /// Metres of hair the item is meant to sit on.
    pub lift: f32,
}

/// A ring round a part of the body: the middle of it, the axis it goes round, the bone.
#[derive(Clone, Copy)]
pub struct Ring {
    pub centre: Vec3,
    pub axis: Vec3,
    pub front: Vec3,
    pub bone: usize,
    /// Which loft the ring wraps: 0 trunk, 1 arm, 2 leg.
    pub loft: usize,
    /// A ring that lies where the neck meets the slope of the shoulders: its skin is found by
    /// going down beside the neck, since a level ray there runs out along the top of the shoulder.
    pub slope: bool,
}

/// The measures of a wearer that the anchors and the items are made from.
#[derive(Clone, Copy)]
pub struct Body<'a> {
    pub wearer: &'a Wearer,
    pub head: f32,
    pub chin: f32,
    pub skull: Vec3,
    /// Times the 1.6 m figure.
    pub k: f32,
    pub hair: f32,
    /// How far from the middle line the skin still turns with the neck: the widest radius of
    /// the ring at the foot of the neck, a little over.
    pub neck_reach: f32,
}

impl<'a> Body<'a> {
    pub fn new(wearer: &'a Wearer, hair: f32) -> Body<'a> {
        let height = wearer.preset.height;
        let head = height / wearer.preset.heads;
        let mut body = Body { wearer, head, chin: height - head, skull: vec3(0.0, height - head * 0.5, -0.004), k: height / 1.6, hair, neck_reach: 0.13 * height / 1.6 };
        let ring = body.ring("neck_base", -1.0).expect("neck ring");
        body.neck_reach = [-1.0, 1.0].iter().map(|s| body.around(&ring, s * std::f32::consts::FRAC_PI_2, 0.0).0.x.abs()).fold(0.0, f32::max) + 0.012;
        body
    }

    pub fn joint(&self, name: &str) -> Vec3 {
        self.wearer.joint(name).unwrap_or_else(|| panic!("no joint {name}"))
    }

    /// Distance to the skin, negative inside. The mannequin's own is a radial one that grows too
    /// fast near the domed ends of a limb; dividing by its slope corrects that.
    pub fn skin(&self, p: Vec3) -> f32 {
        let d = self.wearer.distance(p);
        if d.abs() > 0.08 {
            return d;
        }
        let h = 0.0015;
        let slope = Vec3::from_array(std::array::from_fn(|k| {
            let mut e = Vec3::ZERO;
            e[k] = h;
            self.wearer.distance(p + e) - self.wearer.distance(p - e)
        })) / (2.0 * h);
        d / slope.length().clamp(1.0, 2.5)
    }

    /// The head alone, as the mannequin makes it.
    pub fn head_distance(&self, p: Vec3) -> f32 {
        let h = self.head;
        let ellipsoid = |centre: Vec3, radii: Vec3| {
            let q = (p - centre) / radii;
            let l = q.length();
            if l < 1e-6 { -radii.min_element() } else { l * (l - 1.0) / (q / radii).length() }
        };
        let skull = ellipsoid(self.skull, vec3(h * 0.355, h * 0.5, h * 0.42));
        let jaw = ellipsoid(self.skull + vec3(0.0, -h * 0.2, -h * 0.07), vec3(h * 0.25, h * 0.27, h * 0.30));
        skull.min(jaw)
    }

    /// Where a ray from inside first leaves the surface given by `field`.
    pub fn exit(field: impl Fn(Vec3) -> f32, from: Vec3, toward: Vec3) -> f32 {
        let step = 0.004;
        let mut t = 0.0;
        // A start just outside (a gap in a ball joint, say) first walks in.
        while t < 0.12 && field(from + toward * t) > 0.0 {
            t += step;
        }
        if t >= 0.12 {
            return 0.0;
        }
        while t < 0.6 && field(from + toward * t) <= 0.0 {
            t += step;
        }
        let (mut low, mut high) = (t - step, t);
        for _ in 0..14 {
            let mid = (low + high) / 2.0;
            if field(from + toward * mid) <= 0.0 {
                low = mid;
            } else {
                high = mid;
            }
        }
        (low + high) / 2.0
    }

    pub fn cast(&self, from: Vec3, toward: Vec3) -> Vec3 {
        let toward = toward.normalize();
        from + toward * Self::exit(|p| self.wearer.distance(p), from, toward)
    }

    /// The skin of the face at a place seen from the front.
    pub fn face(&self, x: f32, y: f32) -> Vec3 {
        self.cast(vec3(x, y, 0.0), -Vec3::Z)
    }

    /// The rear skin at a place seen from behind, if the body is there.
    pub fn rear(&self, x: f32, y: f32) -> Option<f32> {
        (self.wearer.distance(vec3(x, y, 0.0)) < 0.0).then(|| self.cast(vec3(x, y, 0.0), Vec3::Z).z)
    }

    /// A point of the face given in head heights from the middle and the chin.
    pub fn at_face(&self, x: f32, y: f32) -> Vec3 {
        self.face(x * self.head, self.chin + y * self.head)
    }

    fn arm(&self, side: f32) -> (Vec3, Vec3, Vec3) {
        let name = |n: &str| format!("{}{n}", if side < 0.0 { "left" } else { "right" });
        (self.joint(&name("UpperArm")), self.joint(&name("LowerArm")), self.joint(&name("Hand")))
    }

    /// Distance to one loft, the arm or leg of the side asked for. On a cage: the armless body
    /// for the trunk and legs, the arms alone for an arm.
    pub fn loft(&self, loft: usize, p: Vec3) -> f32 {
        let q = if loft == 0 { p } else { vec3(-p.x.abs(), p.y, p.z) };
        let cage = if loft == 1 { self.wearer.arm_distance(q) } else { self.wearer.bare_distance(q) };
        cage.unwrap_or_else(|| self.wearer.body.lofts[loft].distance(q))
    }

    /// What a ring wraps: the trunk, or the one limb it is round (on a cage the leg stops at
    /// the middle line, so a ray toward the other thigh ends where they meet).
    fn wrapped(&self, ring: &Ring, p: Vec3) -> f32 {
        match ring.loft {
            0 => self.trunk(p),
            2 if self.wearer.cage.is_some() => self.loft(2, p).max(if ring.centre.x < 0.0 { p.x } else { -p.x }),
            _ => self.loft(ring.loft, p),
        }
    }

    /// Whether the skin at a rest point inside the body is carried by the arm on its side; `None`
    /// on the mannequin, where the lofts decide.
    pub fn on_arm(&self, p: Vec3) -> Option<bool> {
        let skin = self.wearer.cage.as_ref()?;
        // The armhole's own ring carries a third to a half of the arm: it goes with the arm,
        // as the deltoid does.
        Some(skin.arm_share(p, 0.2).is_some_and(|s| s >= 0.3))
    }

    fn skull_spot(&self, toward: Vec3, lift: f32) -> Spot {
        let at = self.cast(self.skull, toward);
        let out = self.wearer.normal(at);
        let hint = if out.y.abs() > 0.9 { Vec3::Z } else { Vec3::Y };
        let up = (hint - out * hint.dot(out)).normalize();
        Spot { at: at + out * lift, out, up, bone: HEAD, lift }
    }

    /// A point anchor; `side` is -1 for the character's left, 1 for the right, 0 the middle.
    pub fn spot(&self, name: &str, side: f32) -> Option<Spot> {
        let surface = |at: Vec3, bone: usize| {
            let out = self.wearer.normal(at);
            let up = (Vec3::Y - out * out.y).normalize_or(-Vec3::Z);
            Spot { at, out, up, bone, lift: 0.0 }
        };
        let shoulder_y = self.joint("leftUpperArm").y;
        Some(match name {
            "eyes" => surface(self.at_face(side * EYE_X, EYE_Y), HEAD),
            "head_top" => self.skull_spot(Vec3::Y, self.hair),
            "head_side" => {
                let (s, c) = 38f32.to_radians().sin_cos();
                self.skull_spot(vec3(side * s, c, 0.0), self.hair)
            }
            "forehead" => self.skull_spot(vec3(side * 0.34, 0.66, -0.67), self.hair),
            "head_back" => self.skull_spot(vec3(0.0, 0.15, 1.0), self.hair),
            "ear" => {
                let from = vec3(0.0, self.chin + LOBE_Y * self.head, 0.012 * self.head);
                surface(self.cast(from, Vec3::X * side), HEAD)
            }
            "collar" => surface(self.cast(vec3(side * 0.062 * self.k, shoulder_y - 0.012 * self.k, 0.0), -Vec3::Z), CHEST),
            "chest" => surface(self.cast(vec3(0.0, shoulder_y - 0.05 * self.k, 0.0), -Vec3::Z), CHEST),
            "back" => surface(self.cast(vec3(0.0, shoulder_y - 0.09 * self.k, 0.0), Vec3::Z), CHEST),
            "shoulder" => {
                let from = self.arm(side).0;
                let toward = vec3(side * 0.7, 0.72, 0.0).normalize();
                surface(from + toward * Self::exit(|p| self.wearer.distance(p), from, toward), if side < 0.0 { L_UPPER_ARM } else { R_UPPER_ARM })
            }
            _ => return None,
        })
    }

    pub fn ring(&self, name: &str, side: f32) -> Option<Ring> {
        let (shoulder, elbow, wrist) = self.arm(if side == 0.0 { -1.0 } else { side });
        let trunk = |y: f32, bone: usize| Ring { centre: vec3(0.0, y, 0.0), axis: Vec3::Y, front: -Vec3::Z, bone, loft: 0, slope: false };
        let limb = |a: Vec3, b: Vec3, at: f32, bone: usize, loft: usize| Ring { centre: a.lerp(b, at), axis: (a - b).normalize(), front: -Vec3::Z, bone, loft, slope: false };
        let left = side < 0.0;
        let neck = self.joint("neck").y;
        Some(match name {
            "neck" => trunk(neck + (self.chin - neck) * 0.58, NECK),
            "neck_base" => Ring { slope: true, ..trunk(neck + (self.chin - neck) * 0.30, CHEST) },
            "waist" => trunk(self.joint("spine").y.lerp_to(self.joint("chest").y, 0.4), SPINE),
            "hips" => trunk(self.joint("hips").y.lerp_to(self.joint("spine").y, 0.35), HIPS),
            "wrist" => limb(elbow, wrist, 0.84, if left { L_LOWER_ARM } else { R_LOWER_ARM }, 1),
            "upper_arm" => limb(shoulder, elbow, 0.55, if left { L_UPPER_ARM } else { R_UPPER_ARM }, 1),
            "thigh" => {
                let name = |n: &str| format!("{}{n}", if left { "left" } else { "right" });
                limb(self.joint(&name("UpperLeg")), self.joint(&name("LowerLeg")), 0.5, if left { L_UPPER_LEG } else { R_UPPER_LEG }, 2)
            }
            _ => return None,
        })
    }

    /// The skin around a ring: `angle` from the front toward the character's right, `along` the
    /// axis in metres. Returns the skin point and the way out.
    pub fn around(&self, ring: &Ring, angle: f32, along: f32) -> (Vec3, Vec3) {
        let front = (ring.front - ring.axis * ring.axis.dot(ring.front)).normalize();
        let mut right = ring.axis.cross(front);
        if right.x * front.z.signum() > 0.0 {
            right = -right;
        }
        let out = front * angle.cos() + right * angle.sin();
        let from = ring.centre + ring.axis * along;
        if ring.slope {
            // The neck's own radius there, then down beside it to the first skin.
            let neck = Self::exit(|p| self.trunk(p), from + ring.axis * 0.03, out);
            // From under the jaw: on a skin with the head in it, starting higher lands on the jaw.
            let rise = (self.chin - 0.012 * self.k - from.y).clamp(0.0, 0.08);
            let top = from + out * (neck + 0.004) + ring.axis * rise;
            let mut t = 0.0;
            while t < 0.2 && self.trunk(top - ring.axis * t) > 0.0 {
                t += 0.002;
            }
            let (mut low, mut high) = ((t - 0.002).max(0.0), t);
            for _ in 0..12 {
                let mid = (low + high) / 2.0;
                if self.trunk(top - ring.axis * mid) > 0.0 { low = mid } else { high = mid }
            }
            let at = top - ring.axis * high;
            // Moved up the neck, it rides there: the neck is straight, the slope is not.
            let nominal = self.joint("neck").y + (self.chin - self.joint("neck").y) * 0.30;
            let lift = (ring.centre.y - nominal).max(0.0);
            return (at + ring.axis * lift, self.wearer.normal(at));
        }
        // Round the trunk the ray stops at the trunk or the chest, never at an arm hanging by it.
        let t = Self::exit(|p| self.wrapped(ring, p), from, out);
        (from + out * t, out)
    }

    /// The trunk alone, with the chest volume the mannequin adds to it, and no arm.
    pub fn trunk(&self, p: Vec3) -> f32 {
        if let Some(d) = self.wearer.bare_distance(p) {
            return d;
        }
        let trunk = self.loft(0, p);
        let c = self.wearer.preset.chest;
        if !c.iter().all(|&v| v > 0.0) {
            return trunk;
        }
        let k = self.k;
        let radii = vec3(0.058, 0.060, 0.050) * Vec3::from(c) * k;
        let out = 0.058 * k * (0.5 + 0.5 * c[0]);
        let centre = vec3(-out, self.joint("chest").y + 0.058 * k, -k * (0.040 + 0.020 * c[2].min(1.4)));
        let q = (vec3(-p.x.abs(), p.y, p.z) - centre) / radii;
        let l = q.length();
        let ellipsoid = if l < 1e-6 { -radii.min_element() } else { l * (l - 1.0) / (q / radii).length() };
        trunk.min(ellipsoid)
    }
}

trait LerpTo {
    fn lerp_to(self, b: f32, t: f32) -> f32;
}

impl LerpTo for f32 {
    fn lerp_to(self, b: f32, t: f32) -> f32 {
        self + (b - self) * t
    }
}
