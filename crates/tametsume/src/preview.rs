//! A tiny CPU renderer: enough to judge poses, arcs and timing, in milliseconds.

use crate::spec::Kind;
use crate::compile::{Clip, FPS, TAIL};
use crate::skeleton::{Bone, finger};
use crate::solve::Solved;
use glam::{Vec2, Vec3};
use std::path::Path;

pub struct Image {
    pub w: usize,
    pub h: usize,
    pub rgb: Vec<u8>,
}

const BACK: [u8; 3] = [22, 24, 32];

impl Image {
    fn new(w: usize, h: usize) -> Self {
        Self { w, h, rgb: BACK.repeat(w * h) }
    }

    fn put(&mut self, x: usize, y: usize, c: [u8; 3], a: f32) {
        let i = (y * self.w + x) * 3;
        for k in 0..3 {
            self.rgb[i + k] = (self.rgb[i + k] as f32 * (1.0 - a) + c[k] as f32 * a) as u8;
        }
    }

    fn span(&self, lo: f32, hi: f32, limit: usize) -> std::ops::Range<usize> {
        (lo.floor().max(0.0) as usize)..((hi.ceil().max(0.0) as usize).min(limit))
    }

    /// A thick rounded segment with a darker rim, which reads as a 3D capsule.
    fn capsule(&mut self, a: Vec2, b: Vec2, radius: f32, c: [u8; 3]) {
        let d = b - a;
        for y in self.span(a.y.min(b.y) - radius - 1.0, a.y.max(b.y) + radius + 1.0, self.h) {
            for x in self.span(a.x.min(b.x) - radius - 1.0, a.x.max(b.x) + radius + 1.0, self.w) {
                let p = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
                let t = ((p - a).dot(d) / d.length_squared().max(1e-6)).clamp(0.0, 1.0);
                let dist = p.distance(a + d * t);
                let cover = (radius - dist + 0.5).clamp(0.0, 1.0);
                if cover > 0.0 {
                    let shade = 1.0 - 0.45 * (dist / radius.max(0.5)).powi(3);
                    self.put(x, y, c.map(|v| (v as f32 * shade) as u8), cover);
                }
            }
        }
    }

    fn triangle(&mut self, p: [Vec2; 3], c: [u8; 3], alpha: f32) {
        let area = (p[1] - p[0]).perp_dot(p[2] - p[0]);
        if area.abs() < 1e-3 {
            return;
        }
        let (lo, hi) = (p[0].min(p[1]).min(p[2]), p[0].max(p[1]).max(p[2]));
        for y in self.span(lo.y, hi.y, self.h) {
            for x in self.span(lo.x, hi.x, self.w) {
                let q = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
                let inside = (0..3).all(|i| (p[(i + 1) % 3] - p[i]).perp_dot(q - p[i]) * area >= 0.0);
                if inside {
                    self.put(x, y, c, alpha);
                }
            }
        }
    }

    /// Digits, dot and 's' in a 3x5 font.
    fn text(&mut self, x: usize, y: usize, text: &str, scale: usize, c: [u8; 3]) {
        for (i, ch) in text.chars().enumerate() {
            let bits: u16 = match ch {
                '0' => 0b111_101_101_101_111,
                '1' => 0b010_110_010_010_111,
                '2' => 0b111_001_111_100_111,
                '3' => 0b111_001_111_001_111,
                '4' => 0b101_101_111_001_001,
                '5' => 0b111_100_111_001_111,
                '6' => 0b111_100_111_101_111,
                '7' => 0b111_001_001_001_001,
                '8' => 0b111_101_111_101_111,
                '9' => 0b111_101_111_001_111,
                '.' => 0b000_000_000_000_010,
                'H' => 0b101_101_111_101_101,
                'I' => 0b111_010_010_010_111,
                'T' => 0b111_010_010_010_010,
                'A' => 0b010_101_111_101_101,
                'B' => 0b110_101_110_101_110,
                'C' => 0b011_100_100_100_011,
                'D' => 0b110_101_101_101_110,
                'E' => 0b111_100_110_100_111,
                'F' => 0b111_100_110_100_100,
                'G' => 0b011_100_101_101_011,
                'K' => 0b101_101_110_101_101,
                'L' => 0b100_100_100_100_111,
                'M' => 0b101_111_111_101_101,
                'N' => 0b110_101_101_101_101,
                'O' => 0b010_101_101_101_010,
                'P' => 0b110_101_110_100_100,
                'R' => 0b110_101_110_101_101,
                'S' => 0b011_100_010_001_110,
                'U' => 0b101_101_101_101_111,
                'V' => 0b101_101_101_101_010,
                'W' => 0b101_101_111_111_101,
                'Y' => 0b101_101_010_010_010,
                '-' => 0b000_000_111_000_000,
                ':' => 0b000_010_000_010_000,
                '/' => 0b001_001_010_100_100,
                'J' => 0b001_001_001_101_010,
                'Q' => 0b010_101_101_110_011,
                'X' => 0b101_101_010_101_101,
                'Z' => 0b111_001_010_100_111,
                '_' => 0b000_000_000_000_111,
                '@' => 0b010_101_111_100_011,
                '(' => 0b001_010_010_010_001,
                ')' => 0b100_010_010_010_100,
                '>' => 0b100_010_001_010_100,
                '+' => 0b000_010_111_010_000,
                _ => 0,
            };
            for row in 0..5 {
                for col in 0..3 {
                    if bits >> (14 - (row * 3 + col)) & 1 == 1 {
                        for dy in 0..scale {
                            for dx in 0..scale {
                                let px = x + i * 4 * scale + col * scale + dx;
                                let py = y + row * scale + dy;
                                if px < self.w && py < self.h {
                                    self.put(px, py, c, 1.0);
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    fn blit(&mut self, src: &Image, x: usize, y: usize) {
        // 2x downsample for smooth edges.
        for sy in 0..src.h / 2 {
            for sx in 0..src.w / 2 {
                for k in 0..3 {
                    let at = |dx, dy| src.rgb[((sy * 2 + dy) * src.w + sx * 2 + dx) * 3 + k] as u32;
                    self.rgb[((y + sy) * self.w + x + sx) * 3 + k] =
                        ((at(0, 0) + at(1, 0) + at(0, 1) + at(1, 1)) / 4) as u8;
                }
            }
        }
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        std::fs::write(path, self.png()?).map_err(|e| format!("{}: {e}", path.display()))
    }

    /// Each pixel as a `k` by `k` block, so a small picture can be judged by eye.
    fn grow(&self, k: usize) -> Image {
        let mut out = Image::new(self.w * k, self.h * k);
        for y in 0..out.h {
            for x in 0..out.w {
                let i = ((y / k) * self.w + x / k) * 3;
                out.rgb[(y * out.w + x) * 3..][..3].copy_from_slice(&self.rgb[i..i + 3]);
            }
        }
        out
    }

    /// Half the size each way, averaging, for sending over a wire.
    pub fn half(&self) -> Image {
        let mut out = Image::new(self.w / 2, self.h / 2);
        for y in 0..out.h {
            for x in 0..out.w {
                for k in 0..3 {
                    let at = |dx: usize, dy: usize| self.rgb[((2 * y + dy) * self.w + 2 * x + dx) * 3 + k] as u16;
                    out.rgb[(y * out.w + x) * 3 + k] = ((at(0, 0) + at(1, 0) + at(0, 1) + at(1, 1)) / 4) as u8;
                }
            }
        }
        out
    }

    pub fn png(&self) -> Result<Vec<u8>, String> {
        let mut bytes = Vec::new();
        let mut encoder = png::Encoder::new(&mut bytes, self.w as u32, self.h as u32);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_compression(png::Compression::Fast);
        encoder
            .write_header()
            .and_then(|mut w| w.write_image_data(&self.rgb))
            .map_err(|e| e.to_string())?;
        Ok(bytes)
    }
}

#[derive(Clone, Copy)]
pub struct View {
    /// Camera azimuth around the character, degrees. 0 looks at her front.
    pub yaw: f32,
    pub pitch: f32,
}

pub const THREE_QUARTER: View = View { yaw: 35.0, pitch: 12.0 };
pub const SIDE: View = View { yaw: 90.0, pitch: 0.0 };
/// How an action game sees the character: from above, as she attacks across the screen.
pub const GAME: View = View { yaw: 90.0, pitch: 36.0 };
pub const TOP: View = View { yaw: 0.0, pitch: 89.0 };
/// The game-size row draws the game view this many times smaller.
const GAME_SHRINK: usize = 3;

struct Camera {
    right: Vec3,
    up: Vec3,
    toward: Vec3,
    scale: f32,
    center: Vec2,
    look: Vec3,
}

impl Camera {
    fn new(view: View, w: usize, h: usize, look: Vec3) -> Self {
        let (sy, cy) = view.yaw.to_radians().sin_cos();
        let (sp, cp) = view.pitch.to_radians().sin_cos();
        // She faces -Z, so a camera in front of her sits on the -Z side.
        let toward = Vec3::new(sy * cp, sp, -cy * cp);
        let right = Vec3::new(-cy, 0.0, -sy);
        let up = toward.cross(right).normalize();
        let up = if up.y < -0.01 { -up } else { up };
        Self {
            right,
            up,
            toward,
            scale: h as f32 / 2.75,
            center: Vec2::new(w as f32 * 0.5, h as f32 * 0.5),
            look,
        }
    }

    fn project(&self, p: Vec3) -> (Vec2, f32) {
        let q = p - self.look;
        (
            self.center + Vec2::new(q.dot(self.right), -q.dot(self.up)) * self.scale,
            q.dot(self.toward),
        )
    }
}

/// The usual camera, moved or drawn back only as far as it takes to keep the whole clip in the
/// picture: a lunge with a long blade would otherwise lose its point.
fn framing(clip: &Clip, view: View, w: usize, h: usize) -> Camera {
    let mut camera = Camera::new(view, w, h, Vec3::new(0.0, 1.05, -0.15));
    let size = Vec2::new(w as f32, h as f32);
    let (mut low, mut high) = (Vec2::MAX, Vec2::MIN);
    for f in clip.shown() {
        let ends = [f.tip, f.pommel].into_iter().chain(f.off.into_iter().flatten());
        for p in f.position.iter().copied().chain(ends) {
            let at = camera.project(p).0;
            (low, high) = (low.min(at), high.max(at));
        }
    }
    let margin = Vec2::splat(h as f32 * 0.03);
    let (low, high) = (low - margin, high + margin);
    if low.cmpge(Vec2::ZERO).all() && high.cmple(size).all() {
        return camera;
    }
    let shrink = (size / (high - low)).min_element().min(1.0);
    // Along each axis, recentre only where it does not fit as it is.
    let middle = (low + high) * 0.5;
    let fits = |axis: usize| {
        let reach = |v: f32| size[axis] * 0.5 + (v - size[axis] * 0.5) * shrink;
        reach(low[axis]) >= 0.0 && reach(high[axis]) <= size[axis]
    };
    let shift = Vec2::new(
        if fits(0) { 0.0 } else { middle.x - size.x * 0.5 },
        if fits(1) { 0.0 } else { middle.y - size.y * 0.5 },
    );
    camera.look += (camera.right * shift.x - camera.up * shift.y) / camera.scale;
    camera.scale *= shrink;
    camera
}

enum Prim {
    Capsule(Vec3, Vec3, f32, [u8; 3]),
    Ribbon([Vec3; 3], [u8; 3], f32),
}

/// Palm and fifteen finger segments. The thumb is drawn lighter so its side reads, and the
/// palm carries a dark mark on its inner face, so the palm and the back of the hand tell apart.
fn hand_shape(out: &mut Vec<Prim>, f: &Solved, side: usize, wrist: Vec3, color: [u8; 3]) {
    let light = color.map(|c| c / 2 + 125);
    // The palm: a plate from the wrist to the knuckles of the four fingers. At rest (the
    // T-pose) the palms face down, so the hand bone's -Y is the way the palm faces.
    let hand = f.rotation[[Bone::LHand, Bone::RHand][side] as usize];
    let base = |digit: usize| f.position[finger(side, digit, 0)];
    let knuckles = (base(1) + base(2) + base(3) + base(4)) / 4.0;
    let middle = wrist.lerp(knuckles, 0.55);
    out.push(Prim::Capsule(base(1).lerp(wrist, 0.3), base(4).lerp(wrist, 0.3), 0.017, color));
    out.push(Prim::Capsule(middle, middle, 0.02, color));
    let inner = hand * Vec3::NEG_Y;
    out.push(Prim::Capsule(middle + inner * 0.016, middle + inner * 0.016, 0.012, [40, 40, 55]));
    for digit in 0..5 {
        let [a, b, c] = [0, 1, 2].map(|j| finger(side, digit, j));
        let color = if digit == 0 { light } else { color };
        // The last joint has no child bone: continue the finger a little past it.
        let outward = if side == 0 { -1.0 } else { 1.0 };
        let along = if digit == 0 { Vec3::new(outward * 0.75, 0.0, -0.66) } else { Vec3::X * outward };
        let end = f.position[c] + f.rotation[c] * along * 0.02;
        out.push(Prim::Capsule(wrist, f.position[a], 0.014, color));
        out.push(Prim::Capsule(f.position[a], f.position[b], 0.0105, color));
        out.push(Prim::Capsule(f.position[b], f.position[c], 0.0095, color));
        out.push(Prim::Capsule(f.position[c], end, 0.0085, color));
    }
}

fn primitives(clip: &Clip, frame: usize) -> Vec<Prim> {
    use Bone::*;
    // A weapon that floats by the hand: a flat slab, its front marked.
    let float = crate::compile::floated(clip).get(frame).copied();
    let f = &clip.shown()[frame];
    let p = |b: Bone| f.position[b as usize];
    let head = p(Head) + f.rotation[Head as usize] * Vec3::new(0.0, 0.08, 0.0);
    let face = f.rotation[Head as usize] * Vec3::new(0.0, 0.0, -1.0);
    let rib = f.rotation[UpperChest as usize];
    const BODY: [u8; 3] = [214, 218, 228];
    const LEFT: [u8; 3] = [80, 150, 240];
    const RIGHT: [u8; 3] = [245, 140, 70];
    const HAIR: [u8; 3] = [150, 110, 200];
    let mut out = Vec::new();
    if let Some((at, front, up)) = float {
        let side = up.cross(front).normalize_or_zero();
        let up = up.normalize_or_zero();
        let corner = |a: f32, b: f32| at + side * a * 0.08 + up * b * 0.11;
        const BOOK: [u8; 3] = [120, 200, 170];
        for (a, b) in [((-1.0, -1.0), (1.0, -1.0)), ((1.0, -1.0), (1.0, 1.0)), ((1.0, 1.0), (-1.0, 1.0)), ((-1.0, 1.0), (-1.0, -1.0))] {
            out.push(Prim::Capsule(corner(a.0, a.1), corner(b.0, b.1), 0.012, BOOK));
        }
        out.push(Prim::Capsule(corner(0.0, -0.8), corner(0.0, 0.8), 0.02, BOOK));
        out.push(Prim::Capsule(at + front * 0.02, at + front * 0.02, 0.015, [40, 40, 55]));
    }
    out.extend([
        // A slim waist under a wide ribcage, with a mark down the breastbone: two round blobs
        // hid how far the spine curved and which way the chest faced.
        Prim::Capsule(p(Hips), p(Chest), 0.078, BODY),
        Prim::Capsule(p(Chest), p(UpperChest), 0.09, BODY),
        Prim::Capsule(p(UpperChest) + rib * Vec3::new(-0.075, -0.03, 0.0), p(UpperChest) + rib * Vec3::new(0.075, -0.03, 0.0), 0.095, BODY),
        Prim::Capsule(p(UpperChest) + rib * Vec3::new(0.0, -0.01, -0.1), p(UpperChest) + rib * Vec3::new(0.0, -0.11, -0.085), 0.016, [40, 40, 55]),
        Prim::Capsule(p(LShoulder), p(LUpperArm), 0.05, BODY),
        Prim::Capsule(p(RShoulder), p(RUpperArm), 0.05, BODY),
        Prim::Capsule(p(UpperChest), p(Head), 0.035, BODY),
        Prim::Capsule(head, head, 0.095, BODY),
        Prim::Capsule(head + face * 0.085, head + face * 0.115, 0.025, [40, 40, 55]),
        Prim::Capsule(p(LUpperLeg), p(RUpperLeg), 0.07, BODY),
    ]);
    for (side, color) in [
        ([LUpperArm, LLowerArm, LHand, LUpperLeg, LLowerLeg, LFoot, LToe], LEFT),
        ([RUpperArm, RLowerArm, RHand, RUpperLeg, RLowerLeg, RFoot, RToe], RIGHT),
    ] {
        let [ua, la, hand, ul, ll, foot, toe] = side.map(p);
        out.push(Prim::Capsule(ua, la, 0.042, color));
        out.push(Prim::Capsule(la, hand, 0.034, color));
        hand_shape(&mut out, f, usize::from(color == RIGHT), hand, color);
        out.push(Prim::Capsule(ul, ll, 0.065, color));
        out.push(Prim::Capsule(ll, foot, 0.045, color));
        out.push(Prim::Capsule(foot, toe, 0.036, color));
    }
    for i in 1..TAIL {
        let t = &clip.tail[frame];
        out.push(Prim::Capsule(t[i - 1], t[i], 0.045 * (1.0 - i as f32 / TAIL as f32) + 0.008, HAIR));
    }
    let sword = |out: &mut Vec<Prim>, pommel: Vec3, grip: Vec3, tip: Vec3| {
        let guard = grip.lerp(tip, 0.04);
        out.push(Prim::Capsule(pommel, guard, 0.018, [90, 70, 60]));
        out.push(Prim::Capsule(guard, tip, 0.011, [235, 245, 255]));
    };
    match f.kind {
        Kind::Sword | Kind::Dual => sword(&mut out, f.pommel, f.grip, f.tip),
        Kind::Hammer => {
            out.push(Prim::Capsule(f.pommel, f.tip, 0.022, [150, 120, 100]));
            out.push(Prim::Capsule(f.grip.lerp(f.tip, 0.82), f.tip, 0.085, [225, 150, 200]));
        }
        Kind::Staff => {
            out.push(Prim::Capsule(f.pommel, f.tip, 0.022, [150, 130, 170]));
            out.push(Prim::Capsule(f.grip.lerp(f.tip, 0.93), f.tip, 0.07, [190, 150, 255]));
        }
        Kind::Pistol => out.push(Prim::Capsule(f.grip, f.tip, 0.028, [150, 160, 190])),
        Kind::Empty => {}
    }
    if let Some([grip, tip]) = f.off {
        sword(&mut out, grip.lerp(tip, -0.18), grip, tip);
    }
    // Blade trail over the last few frames.
    let reach = if matches!(f.kind, Kind::Pistol | Kind::Empty) { 0 } else { 6.min(frame) };
    for k in 0..reach {
        let (a, b) = (&clip.shown()[frame - k], &clip.shown()[frame - k - 1]);
        if a.tip.distance(b.tip) < 0.03 {
            continue;
        }
        let alpha = 0.45 * (1.0 - k as f32 / 6.0);
        let (ia, ib) = (a.grip.lerp(a.tip, 0.45), b.grip.lerp(b.tip, 0.45));
        out.push(Prim::Ribbon([ia, a.tip, b.tip], [120, 235, 220], alpha));
        out.push(Prim::Ribbon([ia, b.tip, ib], [120, 235, 220], alpha));
    }
    out
}

pub fn render(clip: &Clip, frame: usize, view: View, w: usize, h: usize) -> Image {
    render_shaken(clip, frame, view, w, h, Vec3::ZERO)
}

/// `render` with the camera moved by `shake` (metres, world space), as a game shakes it.
fn render_shaken(clip: &Clip, frame: usize, view: View, w: usize, h: usize, shake: Vec3) -> Image {
    let mut img = Image::new(w * 2, h * 2);
    let mut camera = framing(clip, view, w * 2, h * 2);
    camera.look += shake;
    // Floor grid, 25 cm.
    for i in -6..=6 {
        let k = i as f32 * 0.25;
        let c = if i == 0 { [90, 96, 120] } else { [48, 52, 68] };
        for (a, b) in [
            (Vec3::new(k, 0.0, -1.5), Vec3::new(k, 0.0, 1.5)),
            (Vec3::new(-1.5, 0.0, k), Vec3::new(1.5, 0.0, k)),
        ] {
            img.capsule(camera.project(a).0, camera.project(b).0, 1.0, c);
        }
    }
    paint(&mut img, &camera, primitives(clip, frame));
    orientation(&mut img, &camera, &clip.shown()[frame]);
    img
}

/// One hand up close, from a camera that keeps the character's three-quarter view in every
/// frame (so a turning wrist shows as a turn, not as the same picture): the forearm, the hand,
/// and the weapon's handle with the start of the blade whenever it is within reach of that
/// hand. A second hand meant to hold the haft and off it by more than 3 cm says so in red.
fn hand_closeup(clip: &Clip, frame: usize, side: usize, w: usize, h: usize) -> Image {
    let f = &clip.shown()[frame];
    let hand = [Bone::LHand, Bone::RHand][side] as usize;
    let wrist = f.position[hand];
    let mut img = Image::new(w * 2, h * 2);
    let mut camera = Camera::new(THREE_QUARTER, w * 2, h * 2, wrist);
    camera.scale = h as f32 * 2.0 / 0.42;
    // The palm a little above the middle: the handle runs out below or beside it.
    camera.center = Vec2::new(w as f32, h as f32 * 0.9);
    let color = [[80, 150, 240], [245, 140, 70]][side];
    let elbow = f.position[[Bone::LLowerArm, Bone::RLowerArm][side] as usize];
    let mut prims = vec![Prim::Capsule(wrist.lerp(elbow, 0.45), wrist, 0.02, color)];
    hand_shape(&mut prims, f, side, wrist, color);
    // The handle, pommel to guard, then the first part of the blade, if near this hand.
    if !matches!(f.kind, Kind::Empty) {
        let axis = (f.tip - f.grip).normalize_or(Vec3::Y);
        let guard = f.grip + axis * 0.05;
        let near = crate::check::segment_distance(f.pommel, guard, wrist, wrist) < 0.2;
        if near {
            prims.push(Prim::Capsule(f.pommel, guard, 0.015, [130, 100, 80]));
            prims.push(Prim::Capsule(guard, guard + axis * 0.18, 0.006, [225, 235, 245]));
        }
    }
    paint(&mut img, &camera, prims);
    if side == 0 && f.haft_gap > 0.03 {
        let scale = (h / 50).max(2);
        img.text(6, img.h - 8 * scale, &format!("OFF {:.0}", f.haft_gap * 100.0), scale, [255, 110, 110]);
    }
    img
}

/// Both hands and the handle together, for a two-handed hold, framed on the middle of the handle
/// from the side that keeps the hands apart, so the spacing of the hands on it reads. Captioned with
/// the distance between the wrists along the handle, and `OFF` if the left hand has left it.
fn grip_closeup(clip: &Clip, frame: usize, w: usize, h: usize) -> Image {
    let f = &clip.shown()[frame];
    let (left, right) = (f.position[Bone::LHand as usize], f.position[Bone::RHand as usize]);
    let axis = (f.tip - f.grip).normalize_or(Vec3::Y);
    let guard = f.grip + axis * 0.05;
    let mut img = Image::new(w * 2, h * 2);
    // From whichever side shows the hands furthest apart, so neither hides behind the other.
    let look = (f.pommel + guard + left + right) * 0.25;
    let view = [35.0f32, -35.0, 90.0, -90.0, 145.0, -145.0]
        .map(|yaw| View { yaw, pitch: 12.0 })
        .into_iter()
        .max_by(|a, b| {
            let apart = |v: View| {
                let c = Camera::new(v, w * 2, h * 2, look);
                c.project(left).0.distance(c.project(right).0)
            };
            apart(*a).total_cmp(&apart(*b))
        })
        .unwrap_or(THREE_QUARTER);
    let mut camera = Camera::new(view, w * 2, h * 2, look);
    camera.scale = h as f32 * 2.0 / 0.55;
    // Which side of her the camera is on, in her own frame, for the caption: the camera moves
    // between columns, and without it the sword would seem to flip.
    let across = f.position[Bone::RUpperLeg as usize] - f.position[Bone::LUpperLeg as usize];
    let her_right = Vec3::new(across.x, 0.0, across.z).normalize_or(Vec3::X);
    let forward = Vec3::Y.cross(her_right);
    let seen = Vec3::new(camera.toward.x, 0.0, camera.toward.z).normalize_or(forward);
    let from = format!(
        "FROM {}-{}",
        if seen.dot(her_right) >= 0.0 { "R" } else { "L" },
        if seen.dot(forward) > 0.5 { "FRONT" } else if seen.dot(forward) < -0.5 { "BACK" } else { "SIDE" }
    );
    let mut prims = vec![
        Prim::Capsule(f.pommel, guard, 0.015, [130, 100, 80]),
        Prim::Capsule(guard, guard + axis * 0.15, 0.006, [225, 235, 245]),
    ];
    for side in 0..2 {
        let color = [[80, 150, 240], [245, 140, 70]][side];
        let wrist = [left, right][side];
        let elbow = f.position[[Bone::LLowerArm, Bone::RLowerArm][side] as usize];
        prims.push(Prim::Capsule(wrist.lerp(elbow, 0.35), wrist, 0.02, color));
        hand_shape(&mut prims, f, side, wrist, color);
    }
    paint(&mut img, &camera, prims);
    let scale = (h / 50).max(2);
    // Her L and R beside each wrist, on the side away from the other hand.
    for (letter, wrist, other, c) in [("L", left, right, [80, 150, 240]), ("R", right, left, [245, 140, 70])] {
        let (p, q) = (camera.project(wrist).0, camera.project(other).0);
        let at = p + (p - q).normalize_or(Vec2::X) * 14.0 * scale as f32 - Vec2::new(1.5, 2.5) * scale as f32;
        if at.x >= 0.0 && at.y >= 0.0 {
            img.text(at.x as usize, at.y as usize, letter, scale, c);
        }
    }
    let gap = (right - left).dot(axis).abs();
    img.text(6, 6, &format!("GAP {:.0}", gap * 100.0), scale, [220, 220, 230]);
    img.text(6, 6 + 7 * scale, &from, scale, [235, 215, 120]);
    if f.haft_gap > 0.03 {
        img.text(6, img.h - 8 * scale, &format!("OFF {:.0}", f.haft_gap * 100.0), scale, [255, 110, 110]);
    }
    img
}

/// Which way the character faces and which side is hers: an arrow on the floor from under the
/// pelvis, `L` and `R` at her sides. Drawn over a view so no picture can be read mirrored.
fn orientation(img: &mut Image, camera: &Camera, f: &Solved) {
    let hips = f.position[Bone::Hips as usize];
    let base = Vec3::new(hips.x, 0.0, hips.z);
    let across = f.position[Bone::RUpperLeg as usize] - f.position[Bone::LUpperLeg as usize];
    let right = Vec3::new(across.x, 0.0, across.z).normalize_or(Vec3::X);
    let forward = Vec3::Y.cross(right);
    let colour = [235, 215, 120];
    let width = (img.h as f32 / 300.0).max(1.0);
    let head = base + forward * 0.5;
    for (a, b) in [(base, head), (head, head - forward * 0.12 + right * 0.07), (head, head - forward * 0.12 - right * 0.07)] {
        img.capsule(camera.project(a).0, camera.project(b).0, width, colour);
    }
    // In the colours of her limbs: right orange, left blue.
    let scale = (img.h / 110).max(1);
    for (letter, at, c) in [("R", base + right * 0.5, [245, 140, 70]), ("L", base - right * 0.5, [80, 150, 240])] {
        let p = camera.project(at).0 - Vec2::new(2.0, 3.0) * scale as f32;
        if p.x >= 0.0 && p.y >= 0.0 {
            img.text(p.x as usize, p.y as usize, letter, scale, c);
        }
    }
}

fn paint(img: &mut Image, camera: &Camera, prims: Vec<Prim>) {
    let mut prims: Vec<(f32, Prim)> = prims
        .into_iter()
        .map(|p| {
            let depth = match &p {
                Prim::Capsule(a, b, ..) => camera.project((*a + *b) * 0.5).1,
                Prim::Ribbon(t, ..) => camera.project((t[0] + t[1] + t[2]) / 3.0).1,
            };
            (depth, p)
        })
        .collect();
    prims.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (_, prim) in prims {
        match prim {
            Prim::Capsule(a, b, r, c) => {
                img.capsule(camera.project(a).0, camera.project(b).0, r * camera.scale, c)
            }
            Prim::Ribbon(t, c, a) => img.triangle(t.map(|v| camera.project(v).0), c, a),
        }
    }
}

/// Rows are views, columns are moments: every key, plus the middle of the longer gaps.
/// Below them, the game camera at the size a game shows the character (about 50 pixels
/// tall), blown up so the pixels can be seen; then both hands up close, left then right.
pub fn sheet(clip: &Clip) -> Image {
    let mut times = clip.key_times.clone();
    for w in clip.key_times.windows(2) {
        if w[1] - w[0] > 0.04 {
            times.push((w[0] + w[1]) * 0.5);
        }
    }
    times.sort_by(f32::total_cmp);
    // Densely keyed loops would make a sheet nobody can read: show moments across it instead.
    if times.len() > 24 {
        let end = (clip.shown().len() - 1) as f32 / FPS as f32;
        times = (0..16).map(|i| end * i as f32 / 15.0).chain(clip.hits.iter().copied()).collect();
        times.sort_by(f32::total_cmp);
    }
    let (w, h) = (230, 300);
    let views = [GAME, THREE_QUARTER, SIDE, TOP];
    let (close_w, close_h) = (w / 2, 160);
    let mut out = Image::new(w * times.len(), h * (views.len() + 1) + close_h);
    for (col, &t) in times.iter().enumerate() {
        let frame = ((t * FPS as f32).round() as usize).min(clip.shown().len() - 1);
        for (row, &view) in views.iter().enumerate() {
            out.blit(&render(clip, frame, view, w, h), col * w, row * h);
        }
        let small = render(clip, frame, GAME, w / GAME_SHRINK, h / GAME_SHRINK).half();
        out.blit(&small.grow(GAME_SHRINK * 2), col * w, h * views.len());
        for side in 0..2 {
            let x = col * w + side * close_w;
            // Holding with both hands, the left cell frames both on the handle instead.
            let both = side == 0 && !matches!(clip.shown()[frame].kind, Kind::Empty)
                && clip.poses.get(frame).is_some_and(|p| p.two_handed > 0.5);
            let cell = if both { grip_closeup(clip, frame, close_w, close_h) } else { hand_closeup(clip, frame, side, close_w, close_h) };
            out.blit(&cell, x, h * (views.len() + 1));
        }
        let hit = clip.hits.iter().any(|&x| (x - t).abs() < 1e-3);
        let label = format!("{t:.2}{}", if hit { " HIT" } else { "" });
        out.text(col * w + 6, 6, &label, 3, if hit { [255, 110, 110] } else { [220, 220, 230] });
        for y in 0..out.h {
            out.put(col * w, y, [70, 74, 92], 1.0);
        }
    }
    out
}

/// The weapon hand up close, whole body drawn: a camera `view` aimed at the right wrist,
/// `span` metres tall.
pub fn grip_view(clip: &Clip, frame: usize, view: View, span: f32, w: usize, h: usize) -> Image {
    let mut img = Image::new(w * 2, h * 2);
    let f = &clip.shown()[frame];
    let mut camera = Camera::new(view, w * 2, h * 2, f.position[Bone::RHand as usize]);
    camera.scale = (h * 2) as f32 / span;
    paint(&mut img, &camera, primitives(clip, frame));
    img
}

/// For judging a grip or a tuck by eye: per frame, a column with the game camera above, the
/// weapon hand from the front and from her right below it, each labelled.
pub fn closeups(clip: &Clip, frames: &[usize], labels: &[String]) -> Image {
    let (w, h) = (230, 300);
    let mut out = Image::new(w * frames.len(), h * 3);
    for (col, &frame) in frames.iter().enumerate() {
        let frame = frame.min(clip.shown().len() - 1);
        out.blit(&render(clip, frame, GAME, w, h), col * w, 0);
        out.blit(&grip_view(clip, frame, View { yaw: 0.0, pitch: 10.0 }, 1.0, w, h), col * w, h);
        out.blit(&grip_view(clip, frame, View { yaw: 90.0, pitch: 10.0 }, 1.0, w, h), col * w, h * 2);
        let hit = clip.hits.iter().any(|&x| (x * FPS as f32).round() as usize == frame);
        let text = labels.get(col).cloned().unwrap_or_else(|| format!("F{frame}{}", if hit { " HIT" } else { "" }));
        // Two lines: the frame, then the phase and the grip.
        let off = text.contains("GRIP") || text.contains("TUCK") || hit;
        let colour = if off { [255, 110, 110] } else { [220, 220, 230] };
        let words: Vec<&str> = text.split(' ').collect();
        let cut = words.len().min(if words.get(2) == Some(&"HIT") { 3 } else { 2 });
        out.text(col * w + 6, 6, &words[..cut].join(" "), 2, colour);
        out.text(col * w + 6, 20, &words[cut..].join(" "), 2, colour);
        for y in 0..out.h {
            out.put(col * w, y, [70, 74, 92], 1.0);
        }
    }
    out
}

/// One frame from the three-quarter and side views, side by side.
pub fn moment(clip: &Clip, frame: usize) -> Image {
    moment_played(clip, frame, Vec3::ZERO, 0.0)
}

/// `moment` as the game plays it: the game camera shaken by `shake` and washed white by `flash`
/// (0 to 1).
fn moment_played(clip: &Clip, frame: usize, shake: Vec3, flash: f32) -> Image {
    let (w, h) = (480, 600);
    let mut out = Image::new(w * 3, h);
    // Timing reads where the player sees it: the game camera first.
    let mut game = render_shaken(clip, frame, GAME, w, h, shake);
    if flash > 0.0 {
        for v in &mut game.rgb {
            *v = (*v as f32 + (255.0 - *v as f32) * flash) as u8;
        }
    }
    out.blit(&game, 0, 0);
    out.blit(&render(clip, frame, THREE_QUARTER, w, h), w, 0);
    out.blit(&render(clip, frame, SIDE, w, h), w * 2, 0);
    out
}

/// Game camera, three-quarter and side, one PNG per frame, for encoding to video. Played as the
/// game plays it from clip.json: each hit frame held for its hit-stop, the game camera shaken
/// and flashed by the clip's `accents` (hits and landings).
pub fn frames(clip: &Clip, dir: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let accents = crate::compile::accents(clip);
    let mut written = 0;
    // When (in frames written) each accent's frame was first shown.
    let mut began: Vec<Option<usize>> = vec![None; accents.len()];
    for i in 0..clip.shown().len() {
        // Hold the hit frame for its hit-stop.
        let stop: f32 = clip.hits.iter().zip(&clip.stops)
            .filter(|(t, _)| (**t * FPS as f32).round() as usize == i)
            .map(|(_, s)| *s)
            .sum();
        for (a, b) in accents.iter().zip(&mut began) {
            if a["frame"].as_u64() == Some(i as u64) {
                *b = Some(written);
            }
        }
        for _ in 0..=(stop * FPS as f32).round() as usize {
            let (mut shake, mut flash) = (Vec3::ZERO, 0.0f32);
            for (a, b) in accents.iter().zip(&began) {
                let Some(b) = b else { continue };
                let since = (written - b) as f32 / FPS as f32;
                let s = &a["shake"];
                let num = |v: &serde_json::Value| v.as_f64().unwrap_or(0.0) as f32;
                let d = Vec3::new(num(&s["direction"][0]), num(&s["direction"][1]), -num(&s["direction"][2]));
                shake += d * num(&s["amplitude_m"]) * (-since / num(&s["decay_s"]).max(1e-3)).exp() * (std::f32::consts::TAU * num(&s["hz"]) * since).cos();
                let frames = a["flash"]["frames"].as_u64().unwrap_or(0) as usize;
                if written - b < frames {
                    // Bright on the first frame of the flash, fading over the rest.
                    flash = flash.max(0.7 * (1.0 - (written - b) as f32 / frames as f32));
                }
            }
            moment_played(clip, i, shake, flash).save(&dir.join(format!("{written:04}.png")))?;
            written += 1;
        }
    }
    Ok(())
}


impl Image {
    /// A flat arrow from `a` to `b`, `thick` pixels wide, drawn over whatever is there.
    fn arrow(&mut self, a: Vec2, b: Vec2, thick: f32, c: [u8; 3]) {
        let along = (b - a).normalize_or_zero();
        let side = along.perp();
        let head = (b - a).length().min(18.0) * 0.6;
        let strokes = [(a, b), (b, b - along * head + side * head * 0.5), (b, b - along * head - side * head * 0.5)];
        for (p, q) in strokes {
            let steps = (q - p).length().ceil().max(1.0) as usize;
            for s in 0..=steps {
                let at = p.lerp(q, s as f32 / steps as f32);
                let r = thick * 0.5;
                for y in self.span(at.y - r, at.y + r, self.h) {
                    for x in self.span(at.x - r, at.x + r, self.w) {
                        self.put(x, y, c, 1.0);
                    }
                }
            }
        }
    }
}

/// The edge against the cut, by eye: per frame, the game camera, then the blade seen from
/// beyond its tip down its length, where the edge (yellow) and the way the tip travels (cyan)
/// both lie square to the view. On a cutting frame the yellow arrow points where the cyan does.
pub fn edge_closeups(clip: &Clip, frames: &[usize], labels: &[String]) -> Image {
    let (w, h) = (230, 300);
    let mut out = Image::new(w * frames.len(), h * 2);
    const EDGE: [u8; 3] = [255, 210, 60];
    const TRAVEL: [u8; 3] = [80, 220, 255];
    for (col, &frame) in frames.iter().enumerate() {
        let frame = frame.min(clip.shown().len() - 1);
        let f = &clip.shown()[frame];
        let blade = (f.tip - f.grip).normalize_or_zero();
        let travel = if frame > 0 {
            let hips = |g: &Solved| g.position[Bone::Hips as usize] * Vec3::new(1.0, 0.0, 1.0);
            (f.tip - hips(f)) - (clip.shown()[frame - 1].tip - hips(&clip.shown()[frame - 1]))
        } else {
            Vec3::ZERO
        };
        let across = (travel - blade * travel.dot(blade)).normalize_or_zero();
        let edge = (f.edge - blade * f.edge.dot(blade)).normalize_or_zero();
        // The game camera, the arrows at the tip.
        let mut game = render(clip, frame, GAME, w, h);
        let camera = framing(clip, GAME, w * 2, h * 2);
        let tip = camera.project(f.tip).0;
        game.arrow(tip, camera.project(f.tip + across * 0.3).0, 8.0, TRAVEL);
        game.arrow(tip, camera.project(f.tip + edge * 0.3).0, 4.0, EDGE);
        out.blit(&game, col * w, 0);
        // Down the blade from beyond the tip.
        let pitch = blade.y.clamp(-0.995, 0.995).asin().to_degrees();
        let yaw = blade.x.atan2(-blade.z).to_degrees();
        let middle = f.grip.lerp(f.tip, 0.6);
        let mut camera = Camera::new(View { yaw, pitch }, w * 2, h * 2, middle);
        camera.scale = (h * 2) as f32 / 1.4;
        let mut img = Image::new(w * 2, h * 2);
        paint(&mut img, &camera, primitives(clip, frame));
        let at = camera.project(middle).0;
        img.arrow(at, camera.project(middle + across * 0.45).0, 10.0, TRAVEL);
        img.arrow(at, camera.project(middle + edge * 0.45).0, 4.0, EDGE);
        out.blit(&img, col * w, h);
        let text = labels.get(col).cloned().unwrap_or_else(|| format!("F{frame}"));
        let mut lines = text.splitn(2, " / ");
        let colour = if text.contains("TRAILS") { [255, 110, 110] } else { [220, 220, 230] };
        out.text(col * w + 6, 6, lines.next().unwrap_or_default(), 2, colour);
        out.text(col * w + 6, 20, lines.next().unwrap_or_default(), 2, colour);
        for y in 0..out.h {
            out.put(col * w, y, [70, 74, 92], 1.0);
        }
    }
    out
}

/// Polylines laid out in a grid of cells, one row per view and one column per moment, each
/// cell framed to fit everything drawn in its row: `(row, column, colour index, points)`.
pub fn lines_sheet(title: &str, rows: &[String], columns: &[String], lines: &[(usize, usize, usize, Vec<(f32, f32)>)], colours: usize) -> Image {
    let (cw, ch, top, left) = (150usize, 170usize, 24usize, 0usize);
    let mut out = Image::new(left + cw * columns.len().max(1), top + ch * rows.len().max(1));
    out.text(4, 4, &title.to_uppercase(), 2, [235, 235, 235]);
    for (row, label) in rows.iter().enumerate() {
        let all: Vec<(f32, f32)> = lines.iter().filter(|l| l.0 == row).flat_map(|l| l.3.iter().copied()).collect();
        if all.is_empty() {
            continue;
        }
        let (mut lo, mut hi) = ((f32::MAX, f32::MAX), (f32::MIN, f32::MIN));
        for p in &all {
            lo = (lo.0.min(p.0), lo.1.min(p.1));
            hi = (hi.0.max(p.0), hi.1.max(p.1));
        }
        let span = (hi.0 - lo.0).max(hi.1 - lo.1).max(1e-3);
        let scale = (cw.min(ch) as f32 - 30.0) / span;
        let mid = ((lo.0 + hi.0) / 2.0, (lo.1 + hi.1) / 2.0);
        for (col, name) in columns.iter().enumerate() {
            let (x0, y0) = (left + col * cw, top + row * ch);
            for y in y0..y0 + ch {
                out.put(x0, y, [60, 64, 80], 1.0);
            }
            out.text(x0 + 4, y0 + 4, &format!("{} {}", label.to_uppercase(), name.to_uppercase()), 1, [200, 200, 210]);
            let at = |p: (f32, f32)| Vec2::new(x0 as f32 + cw as f32 / 2.0 + (p.0 - mid.0) * scale, y0 as f32 + ch as f32 / 2.0 + 8.0 - (p.1 - mid.1) * scale);
            for l in lines.iter().filter(|l| l.0 == row && l.1 == col) {
                let hue = l.2 as f32 / colours.max(1) as f32;
                let c = [
                    (128.0 + 127.0 * (6.283 * hue).cos()) as u8,
                    (128.0 + 127.0 * (6.283 * (hue + 0.33)).cos()) as u8,
                    (128.0 + 127.0 * (6.283 * (hue + 0.67)).cos()) as u8,
                ];
                for w in l.3.windows(2) {
                    out.capsule(at(w[0]), at(w[1]), 1.5, c);
                }
                if let Some(tip) = l.3.last() {
                    out.capsule(at(*tip), at(*tip), 3.0, c);
                }
            }
        }
    }
    out
}

impl Image {
    pub fn blank(w: usize, h: usize) -> Image {
        Image::new(w, h)
    }

    pub fn from_rgb(w: usize, h: usize, rgb: Vec<u8>) -> Image {
        Image { w, h, rgb }
    }

    pub fn fill(&mut self, c: [u8; 3]) {
        self.rgb = c.repeat(self.w * self.h);
    }

    /// Copies a `w` by `h` piece of `src` from (`sx`, `sy`) to (`x`, `y`), clipped to both.
    pub fn blit_part(&mut self, src: &Image, sx: usize, sy: usize, w: usize, h: usize, x: usize, y: usize) {
        for dy in 0..h.min(src.h.saturating_sub(sy)).min(self.h.saturating_sub(y)) {
            let n = w.min(src.w.saturating_sub(sx)).min(self.w.saturating_sub(x));
            let from = ((sy + dy) * src.w + sx) * 3;
            let to = ((y + dy) * self.w + x) * 3;
            self.rgb[to..to + n * 3].copy_from_slice(&src.rgb[from..from + n * 3]);
        }
    }

    /// A caption in the sheets' small capitals.
    pub fn label(&mut self, x: usize, y: usize, text: &str, c: [u8; 3]) {
        self.text(x, y, text, 2, c);
    }

    /// Scaled to `w` wide, nearest pixel.
    fn fit(&self, w: usize) -> Image {
        let h = (self.h * w / self.w.max(1)).max(1);
        let mut out = Image::new(w, h);
        for y in 0..h {
            for x in 0..w {
                let i = ((y * self.h / h) * self.w + x * self.w / w) * 3;
                out.rgb[(y * w + x) * 3..][..3].copy_from_slice(&self.rgb[i..i + 3]);
            }
        }
        out
    }
}

/// Each blow's gathered pose above its hit, from the game camera and from three-quarter: the
/// picture the report's `review` questions are answered from. `moments` is (gather, hit) in
/// seconds.
pub fn review(clip: &Clip, moments: &[(f32, f32)]) -> Image {
    let at = |t: f32| ((t * FPS as f32).round() as usize).min(clip.shown().len() - 1);
    let (w, h) = (400, 500);
    let mut columns = Vec::new();
    for (n, &(gather, hit)) in moments.iter().enumerate() {
        for (view, name) in [(GAME, "game"), (THREE_QUARTER, "3/4")] {
            columns.push((
                format!("hit {} {name}: gather / hit", n + 1),
                render(clip, at(gather), view, w, h),
                render(clip, at(hit), view, w, h),
            ));
        }
    }
    pairs_sheet(&columns)
}

/// Columns of two pictures each, the first above the second, captioned.
pub fn pairs_sheet(columns: &[(String, Image, Image)]) -> Image {
    let cw = 260;
    // `blit` halves what it is given.
    let fitted: Vec<(Image, Image)> = columns.iter().map(|(_, a, b)| (a.fit(cw * 2), b.fit(cw * 2))).collect();
    let rows = fitted.iter().map(|(a, b)| (a.h + b.h) / 2).max().unwrap_or(0);
    let mut out = Image::new(cw * columns.len().max(1), rows + 16);
    for (k, ((label, _, _), (a, b))) in columns.iter().zip(&fitted).enumerate() {
        out.text(k * cw + 4, 4, &label.to_uppercase(), 1, [230, 230, 230]);
        out.blit(a, k * cw, 16);
        out.blit(b, k * cw, 16 + a.h / 2);
    }
    out
}

/// A stretch of ticks on one lane of a timeline, captioned.
pub struct Mark {
    pub from: usize,
    pub to: usize,
    pub label: String,
}

/// Lanes of marks above curves, on one clock: each lane a row, each curve scaled to its own peak
/// with the peak marked and its value printed. Lanes named `HIT` or `STOP` also draw down through
/// the curves, so a peak can be read against the blow.
pub fn timeline(title: &str, ticks: usize, axis: &[(usize, String)], lanes: &[(String, Vec<Mark>)], curves: &[(String, Vec<f32>)]) -> Image {
    let px = (1600 / ticks.max(1)).clamp(2, 10);
    let (left, top, lane_h, curve_h) = (120usize, 40usize, 18usize, 56usize);
    let w = left + px * ticks.max(1) + 40;
    let h = top + lane_h * lanes.len() + curve_h * curves.len() + 10;
    let mut out = Image::new(w, h);
    out.text(4, 4, &title.to_uppercase(), 2, [235, 235, 235]);
    let x_of = |t: usize| left + t * px;
    for (t, label) in axis {
        for y in top - 8..h {
            out.put(x_of(*t), y, [60, 64, 80], if y < top { 1.0 } else { 0.5 });
        }
        out.text(x_of(*t) + 2, top - 14, &label.to_uppercase(), 1, [170, 170, 180]);
    }
    let colour = |k: usize| -> [u8; 3] {
        let hue = k as f32 * 0.618;
        [(150.0 + 100.0 * (6.283 * hue).cos()) as u8, (150.0 + 100.0 * (6.283 * (hue + 0.33)).cos()) as u8, (150.0 + 100.0 * (6.283 * (hue + 0.67)).cos()) as u8]
    };
    for (k, (name, marks)) in lanes.iter().enumerate() {
        let y0 = top + k * lane_h;
        let name = name.to_uppercase();
        out.text(4, y0 + 5, &name, 1, [210, 210, 220]);
        let c = match name.as_str() { "HIT" => [235, 70, 70], "STOP" => [240, 200, 60], "STILL IN STOP" => [120, 120, 130], "STILL" => [70, 200, 230], _ => colour(k) };
        let through = matches!(name.as_str(), "HIT" | "STOP");
        let mut free = 0usize;
        for m in marks {
            let (a, b) = (x_of(m.from.min(ticks)), x_of((m.to + 1).min(ticks)).max(x_of(m.from) + 2));
            for y in y0 + 3..y0 + lane_h - 3 {
                for x in a..b.min(w) {
                    out.put(x, y, c, 0.85);
                }
            }
            if through {
                for y in top + lanes.len() * lane_h..h {
                    for x in a..(a + 2).min(w) {
                        out.put(x, y, c, 0.35);
                    }
                }
            }
            if !m.label.is_empty() && a >= free {
                let wide = 4 * m.label.len();
                // A label wider than its mark goes beside it, in the lane's colour.
                let (x, ink) = if wide + 4 <= b - a { (a + 2, [20, 20, 24]) } else { (b + 3, c) };
                out.text(x, y0 + 6, &m.label.to_uppercase(), 1, ink);
                free = x + wide + 6;
            }
        }
    }
    for (k, (name, values)) in curves.iter().enumerate() {
        let y0 = top + lanes.len() * lane_h + k * curve_h;
        for x in left..w {
            out.put(x, y0, [50, 54, 66], 1.0);
        }
        out.text(4, y0 + 6, &name.to_uppercase(), 1, [210, 210, 220]);
        let peak = values.iter().copied().enumerate().fold((0usize, 0.0f32), |m, (i, v)| if v > m.1 { (i, v) } else { m });
        let y_of = |v: f32| y0 as f32 + curve_h as f32 - 6.0 - v / peak.1.max(1e-6) * (curve_h as f32 - 16.0);
        let c = colour(k + 3);
        for (i, pair) in values.windows(2).enumerate() {
            out.capsule(Vec2::new(x_of(i) as f32, y_of(pair[0])), Vec2::new(x_of(i + 1) as f32, y_of(pair[1])), 1.0, c);
        }
        if peak.1 > 0.0 {
            let p = Vec2::new(x_of(peak.0) as f32, y_of(peak.1));
            out.capsule(p, p, 3.0, [255, 255, 255]);
            out.text((x_of(peak.0) + 5).min(w.saturating_sub(40)), y0 + 3, &format!("{:.1}", peak.1), 1, [255, 255, 255]);
            out.text(4, y0 + 16, &format!("PEAK {}", peak.0), 1, [150, 150, 160]);
        }
    }
    out
}
