//! A small synthetic avatar laid out the way VRoid Studio writes VRM 0.x: the face primitives
//! share one vertex buffer, materials carry the VRoid names, the hair is one merged primitive
//! weighted to `J_Sec_Hair*` chains, stockings are painted into the body skin, and the clothes
//! are `Tops`, `Bottoms` and `Shoes`. Every shape and picture is made here, so tests on the
//! `[base]` mode need no outside file.

use crate::glb::Glb;
use crate::mesh::Image;
use glam::{Vec3, vec3};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// How the mouth is painted on the face texture.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mouth {
    /// Red lips, which the tool always found.
    Red,
    /// A 1-2 px grey-brown line, as some VRoid faces have.
    Line,
    /// Nothing painted at all.
    None,
}

#[derive(Clone, Copy, Debug)]
pub struct Options {
    pub mouth: Mouth,
    /// A `FaceMouth` primitive behind the lips.
    pub face_mouth: bool,
}

impl Default for Options {
    fn default() -> Self {
        Options { mouth: Mouth::Red, face_mouth: true }
    }
}

// The head is an ellipsoid round this centre, in metres; "ours" faces +Z with the character's
// left at +X, the file faces -Z.
pub const CENTRE: Vec3 = vec3(0.0, 1.45, 0.0);
pub const RADII: Vec3 = vec3(0.075, 0.12, 0.09);
pub const EYE_Y: f32 = 1.435;
pub const EYE_X: f32 = 0.0315;
pub const MOUTH_Y: f32 = 1.383;
pub const HIP_Y: f32 = 0.80;
/// The painted stocking top, metres above the floor.
pub const STOCKING_TOP: f32 = 0.55;
pub const SKIN: [u8; 3] = [0xfb, 0xe8, 0xdc];
pub const STOCKING: [u8; 3] = [0x2a, 0x22, 0x26];
/// A dark mark painted on the belly, outside any leg band.
pub const MARK: [u8; 3] = [0x3a, 0x2a, 0x2a];
pub const MARK_Y: f32 = 1.0;
pub const TOP_WHITE: [u8; 3] = [0xf4, 0xf4, 0xf6];
pub const TOP_FOLD: [u8; 3] = [0xc8, 0xcc, 0xe0];
pub const RIBBON: [u8; 3] = [0xd0, 0x30, 0x30];
pub const SHOE_NAVY: [u8; 3] = [0x2a, 0x30, 0x50];
pub const SOLE: [u8; 3] = [0xf0, 0xf0, 0xf0];
pub const HAIR: [u8; 3] = [0x8a, 0x6a, 0x50];
/// Locks of the merged hair, besides the cap that covers the skull.
pub const LOCKS: usize = 7;

fn file(p: Vec3) -> Vec3 {
    vec3(-p.x, p.y, -p.z)
}

/// The front of the head at `(x, y)`, ours.
pub fn surface(x: f32, y: f32) -> f32 {
    let (u, v) = (x / RADII.x, (y - CENTRE.y) / RADII.y);
    RADII.z * (1.0 - u * u - v * v).max(0.0).sqrt() + nose(x, y)
}

fn nose(x: f32, y: f32) -> f32 {
    0.006 * (-((x / 0.008).powi(2) + ((y - 1.4057) / 0.012).powi(2))).exp()
}

struct Builder {
    glb: Glb,
    /// (name, texture, colour, shade colour)
    materials: Vec<Value>,
    properties: Vec<Value>,
}

impl Builder {
    fn floats(&mut self, data: &[f32], kind: &str, bounds: bool) -> usize {
        let bytes: Vec<u8> = data.iter().flat_map(|v| v.to_le_bytes()).collect();
        let view = self.glb.add_view(bytes, Some(&json!({ "target": 34962 })));
        let n = match kind {
            "VEC2" => 2,
            "VEC3" => 3,
            "VEC4" => 4,
            "MAT4" => 16,
            _ => 1,
        };
        let mut accessor = json!({ "bufferView": view, "componentType": 5126, "count": data.len() / n, "type": kind });
        if bounds {
            let fold = |start: f32, pick: fn(f32, f32) -> f32| -> Vec<f32> {
                (0..n).map(|k| data.iter().skip(k).step_by(n).fold(start, |a, v| pick(a, *v))).collect()
            };
            accessor["min"] = json!(fold(f32::MAX, f32::min));
            accessor["max"] = json!(fold(f32::MIN, f32::max));
        }
        self.glb.push("accessors", accessor)
    }

    fn positions(&mut self, points: &[Vec3]) -> usize {
        let flat: Vec<f32> = points.iter().flat_map(|p| file(*p).to_array()).collect();
        self.floats(&flat, "VEC3", true)
    }

    fn normals(&mut self, points: &[Vec3], centre: impl Fn(Vec3) -> Vec3) -> usize {
        let flat: Vec<f32> = points.iter().flat_map(|p| file((*p - centre(*p)).normalize_or(Vec3::Z)).to_array()).collect();
        self.floats(&flat, "VEC3", false)
    }

    fn uvs(&mut self, uvs: &[[f32; 2]]) -> usize {
        let flat: Vec<f32> = uvs.iter().flatten().copied().collect();
        self.floats(&flat, "VEC2", false)
    }

    fn indices(&mut self, data: &[u32]) -> usize {
        let bytes: Vec<u8> = data.iter().flat_map(|v| v.to_le_bytes()).collect();
        let view = self.glb.add_view(bytes, Some(&json!({ "target": 34963 })));
        self.glb.push("accessors", json!({ "bufferView": view, "componentType": 5125, "count": data.len(), "type": "SCALAR" }))
    }

    fn joints(&mut self, data: &[[u16; 4]]) -> usize {
        let bytes: Vec<u8> = data.iter().flatten().flat_map(|v| v.to_le_bytes()).collect();
        let view = self.glb.add_view(bytes, Some(&json!({ "target": 34962 })));
        self.glb.push("accessors", json!({ "bufferView": view, "componentType": 5123, "count": data.len(), "type": "VEC4" }))
    }

    fn texture(&mut self, image: &Image) -> usize {
        let view = self.glb.add_view(image.png().expect("png"), None);
        let image = self.glb.push("images", json!({ "name": "t", "bufferView": view, "mimeType": "image/png" }));
        self.glb.push("textures", json!({ "source": image, "sampler": 0 }))
    }

    fn material(&mut self, name: &str, image: &Image, shade: [f32; 3]) -> usize {
        let texture = self.texture(image);
        self.materials.push(json!({
            "name": name,
            "pbrMetallicRoughness": { "baseColorTexture": { "index": texture }, "baseColorFactor": [1.0, 1.0, 1.0, 1.0] },
        }));
        self.properties.push(json!({
            "name": name,
            "shader": "VRM/MToon",
            "renderQueue": 2000,
            "floatProperties": { "_BlendMode": 0, "_CullMode": 2, "_ShadeToony": 0.9, "_ShadeShift": 0.0, "_OutlineWidthMode": 0 },
            "vectorProperties": { "_Color": [1.0, 1.0, 1.0, 1.0], "_ShadeColor": [shade[0], shade[1], shade[2], 1.0] },
            "textureProperties": { "_MainTex": texture, "_ShadeTexture": texture },
            "keywordMap": {},
            "tagMap": {},
        }));
        self.materials.len() - 1
    }
}

/// A flat picture with `paint(u, v)` giving each texel.
fn painted(width: usize, height: usize, paint: impl Fn(f32, f32) -> [u8; 4]) -> Image {
    let mut image = Image::new(width, height, [0; 3]);
    for y in 0..height {
        for x in 0..width {
            let c = paint((x as f32 + 0.5) / width as f32, (y as f32 + 0.5) / height as f32);
            image.pixels[(y * width + x) * 4..(y * width + x) * 4 + 4].copy_from_slice(&c);
        }
    }
    image
}

fn opaque(c: [u8; 3]) -> [u8; 4] {
    [c[0], c[1], c[2], 255]
}

// Face texture placement: u from x, v from y, both over the head's front.
fn face_uv(p: Vec3) -> [f32; 2] {
    [0.5 + p.x / (2.0 * RADII.x * 1.05), 0.5 - (p.y - CENTRE.y) / (2.0 * RADII.y * 1.05)]
}

fn face_texture(mouth: Mouth) -> Image {
    painted(256, 256, |u, v| {
        let (x, y) = ((u - 0.5) * 2.0 * RADII.x * 1.05, CENTRE.y - (v - 0.5) * 2.0 * RADII.y * 1.05);
        let (dy, wide) = ((y - MOUTH_Y).abs(), x.abs() < 0.011);
        match mouth {
            Mouth::Red if wide && dy < 0.0025 => opaque([0xd9, 0x77, 0x7a]),
            Mouth::Line if wide && dy < 0.0009 => opaque([0x8a, 0x6a, 0x66]),
            _ => opaque(SKIN),
        }
    })
}

/// A flat quad at depth `z` over the face, ours, from `(x0, y0)` to `(x1, y1)`.
fn quad(points: &mut Vec<Vec3>, uvs: &mut Vec<[f32; 2]>, x: (f32, f32), y: (f32, f32), lift: f32) -> Vec<u32> {
    let first = points.len() as u32;
    let z = surface((x.0 + x.1) / 2.0, (y.0 + y.1) / 2.0) + lift;
    for (px, py, uv) in [(x.0, y.0, [0.0, 1.0]), (x.1, y.0, [1.0, 1.0]), (x.1, y.1, [1.0, 0.0]), (x.0, y.1, [0.0, 0.0])] {
        points.push(vec3(px, py, z));
        uvs.push(uv);
    }
    vec![first, first + 1, first + 2, first, first + 2, first + 3]
}

/// A cylinder round the y axis at `(x, z)`, ours, `rows` x `columns`, with uv placed in a box.
#[allow(clippy::too_many_arguments)]
fn cylinder(
    points: &mut Vec<Vec3>,
    uvs: &mut Vec<[f32; 2]>,
    indices: &mut Vec<u32>,
    at: (f32, f32),
    y: (f32, f32),
    radius: (f32, f32),
    uv: [f32; 4],
) {
    let (rows, columns) = (24usize, 17usize);
    let first = points.len() as u32;
    for r in 0..rows {
        let t = r as f32 / (rows - 1) as f32;
        let (h, rad) = (y.0 + (y.1 - y.0) * t, radius.0 + (radius.1 - radius.0) * t);
        for c in 0..columns {
            let s = c as f32 / (columns - 1) as f32;
            let angle = s * std::f32::consts::TAU;
            points.push(vec3(at.0 + rad * angle.sin(), h, at.1 + rad * angle.cos()));
            uvs.push([uv[0] + (uv[2] - uv[0]) * s, uv[3] + (uv[1] - uv[3]) * t]);
        }
    }
    for r in 0..rows - 1 {
        for c in 0..columns - 1 {
            let i = |r: usize, c: usize| first + (r * columns + c) as u32;
            indices.extend([i(r, c), i(r, c + 1), i(r + 1, c + 1), i(r, c), i(r + 1, c + 1), i(r + 1, c)]);
        }
    }
}

/// Where a body texel lies: `(part, height in metres, across 0..1)`. Legs take u 0..0.5, the
/// trunk 0.5..1, each from the floor (v = 1) up.
pub const LEG_UV: [[f32; 4]; 2] = [[0.0, 0.02, 0.24, 0.98], [0.25, 0.02, 0.49, 0.98]];
pub const LEG_Y: (f32, f32) = (0.02, HIP_Y + 0.02);
pub const TRUNK_UV: [f32; 4] = [0.5, 0.02, 0.98, 0.98];
pub const TRUNK_Y: (f32, f32) = (HIP_Y - 0.05, 1.38);

pub fn body_texel(u: f32, v: f32) -> Option<(bool, f32, f32)> {
    let inside = |b: [f32; 4]| u >= b[0] && u <= b[2] && v >= b[1] && v <= b[3];
    let height = |b: [f32; 4], y: (f32, f32)| y.0 + (y.1 - y.0) * (b[3] - v) / (b[3] - b[1]);
    // The legs are painted a little past their islands, as a texture is padded.
    for b in LEG_UV {
        if inside([b[0] - 0.01, b[1], b[2] + 0.01, b[3]]) {
            return Some((true, height(b, LEG_Y), ((u - b[0]) / (b[2] - b[0])).clamp(0.0, 1.0)));
        }
    }
    inside(TRUNK_UV).then(|| (false, height(TRUNK_UV, TRUNK_Y), (u - TRUNK_UV[0]) / (TRUNK_UV[2] - TRUNK_UV[0])))
}

fn body_texture() -> Image {
    painted(256, 256, |u, v| match body_texel(u, v) {
        Some((true, h, across)) if h < STOCKING_TOP => {
            // Folds: the stocking is darker and lighter in stripes.
            let k = 1.0 + 0.25 * (across * 40.0).sin();
            opaque(STOCKING.map(|c| (c as f32 * k).min(255.0) as u8))
        }
        Some((false, h, across)) if (h - MARK_Y).abs() < 0.01 && (across - 0.5).abs() < 0.03 => opaque(MARK),
        _ => opaque(SKIN),
    })
}

fn top_texture() -> Image {
    painted(128, 128, |u, v| {
        if u > 0.45 && u < 0.55 && v < 0.25 {
            opaque(RIBBON)
        } else if ((u * 30.0).sin() + (v * 11.0).cos()) > 1.3 {
            opaque(TOP_FOLD)
        } else {
            opaque(TOP_WHITE)
        }
    })
}

fn shoe_texture() -> Image {
    painted(64, 64, |_, v| if v > 0.8 { opaque(SOLE) } else { opaque(SHOE_NAVY) })
}

fn hair_texture() -> Image {
    // Strands run along v; the shading stripes run across u.
    painted(64, 128, |u, _| {
        let k = 1.0 + 0.2 * (u * 25.0).sin();
        opaque(HAIR.map(|c| (c as f32 * k).min(255.0) as u8))
    })
}

fn solid(c: [u8; 3]) -> Image {
    Image::new(8, 8, c)
}

fn iris_texture() -> Image {
    painted(16, 16, |_, v| opaque([(40.0 + 80.0 * v) as u8, (60.0 + 60.0 * v) as u8, (120.0 + 60.0 * v) as u8]))
}

/// The bones `(name, parent, world position ours)`, parents first.
fn bones() -> Vec<(String, Option<usize>, Vec3)> {
    let mut out: Vec<(String, Option<usize>, Vec3)> = vec![
        ("Root".into(), None, Vec3::ZERO),
        ("J_Bip_C_Hips".into(), Some(0), vec3(0.0, 0.85, 0.0)),
        ("J_Bip_C_Spine".into(), Some(1), vec3(0.0, 0.95, 0.0)),
        ("J_Bip_C_Chest".into(), Some(2), vec3(0.0, 1.1, 0.0)),
        ("J_Bip_C_UpperChest".into(), Some(3), vec3(0.0, 1.2, 0.0)),
        ("J_Bip_C_Neck".into(), Some(4), vec3(0.0, 1.3, 0.0)),
        ("J_Bip_C_Head".into(), Some(5), vec3(0.0, 1.36, 0.0)),
        ("J_Adj_L_FaceEye".into(), Some(6), vec3(EYE_X, EYE_Y, 0.06)),
        ("J_Adj_R_FaceEye".into(), Some(6), vec3(-EYE_X, EYE_Y, 0.06)),
    ];
    for (side, name) in [(1.0, "L"), (-1.0, "R")] {
        let at = out.len();
        out.push((format!("J_Bip_{name}_UpperLeg"), Some(1), vec3(side * 0.09, HIP_Y, 0.0)));
        out.push((format!("J_Bip_{name}_LowerLeg"), Some(at), vec3(side * 0.09, 0.45, 0.0)));
        out.push((format!("J_Bip_{name}_Foot"), Some(at + 1), vec3(side * 0.09, 0.08, 0.0)));
    }
    for (k, (root, _)) in locks().iter().enumerate() {
        let at = out.len();
        out.push((format!("J_Sec_Hair1_{:02}", k + 1), Some(6), *root));
        out.push((format!("J_Sec_Hair2_{:02}", k + 1), Some(at), *root - vec3(0.0, 0.06, 0.0)));
    }
    out
}

/// Root and length of each lock, ours.
pub fn locks() -> Vec<(Vec3, f32)> {
    // Three fringe locks in front, a side lock each side, two long ones at the back.
    let around = [-0.35f32, 0.0, 0.35, 1.3, -1.3, 2.7, -2.7];
    let length = [0.07, 0.08, 0.07, 0.16, 0.16, 0.30, 0.30];
    around
        .iter()
        .zip(length)
        .map(|(&a, l)| {
            let r = vec3(RADII.x, 0.0, RADII.z) * 1.12;
            (CENTRE + vec3(r.x * a.sin(), 0.07, r.z * a.cos()), l)
        })
        .collect()
}

/// The merged hair: a cap and the locks, one primitive, with joints and weights.
fn hair(head: u16, chain: impl Fn(usize) -> (u16, u16)) -> (Vec<Vec3>, Vec<[f32; 2]>, Vec<u32>, Vec<[u16; 4]>, Vec<[f32; 4]>) {
    let (mut points, mut uvs, mut indices, mut joints, mut weights) = (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
    // The cap over the skull, weighted to the head only.
    let (rows, columns) = (8usize, 17usize);
    for r in 0..rows {
        let up = (15.0 + 75.0 * r as f32 / (rows - 1) as f32).to_radians();
        for c in 0..columns {
            let a = c as f32 / (columns - 1) as f32 * std::f32::consts::TAU;
            points.push(CENTRE + vec3(RADII.x * up.cos() * a.sin(), RADII.y * up.sin(), RADII.z * up.cos() * a.cos()) * 1.08);
            uvs.push([0.02 + 0.1 * c as f32 / (columns - 1) as f32, 0.02 + 0.1 * r as f32 / (rows - 1) as f32]);
            joints.push([head, 0, 0, 0]);
            weights.push([1.0, 0.0, 0.0, 0.0]);
        }
    }
    for r in 0..rows - 1 {
        for c in 0..columns - 1 {
            let i = |r: usize, c: usize| (r * columns + c) as u32;
            indices.extend([i(r, c), i(r, c + 1), i(r + 1, c + 1), i(r, c), i(r + 1, c + 1), i(r + 1, c)]);
        }
    }
    for (k, (root, length)) in locks().into_iter().enumerate() {
        let out = vec3(root.x - CENTRE.x, 0.0, root.z - CENTRE.z).normalize_or(Vec3::Z);
        let across = vec3(out.z, 0.0, -out.x) * 0.012;
        let first = points.len() as u32;
        let (upper, lower) = chain(k);
        for r in 0..7 {
            let t = r as f32 / 6.0;
            let centre = root + vec3(0.0, -length * t, 0.0) + out * 0.01 * t;
            for side in [-1.0, 1.0] {
                points.push(centre + across * side * (1.0 - 0.6 * t));
                uvs.push([0.6 + 0.3 * side, t]);
                if r == 0 {
                    joints.push([upper, head, 0, 0]);
                    weights.push([0.6, 0.4, 0.0, 0.0]);
                } else if r < 3 {
                    joints.push([upper, 0, 0, 0]);
                    weights.push([1.0, 0.0, 0.0, 0.0]);
                } else {
                    joints.push([lower, upper, 0, 0]);
                    weights.push([0.8, 0.2, 0.0, 0.0]);
                }
            }
        }
        for r in 0..6u32 {
            let (a, b, c, d) = (first + 2 * r, first + 2 * r + 1, first + 2 * r + 3, first + 2 * r + 2);
            indices.extend([a, b, c, a, c, d]);
        }
    }
    (points, uvs, indices, joints, weights)
}

pub fn build(options: Options) -> Glb {
    let mut b = Builder {
        glb: Glb { json: json!({ "asset": { "version": "2.0", "generator": "tametsume test fixture" } }), views: Vec::new() },
        materials: Vec::new(),
        properties: Vec::new(),
    };
    b.glb.json["samplers"] = json!([{ "magFilter": 9729, "minFilter": 9729, "wrapS": 10497, "wrapT": 10497 }]);
    b.glb.json["scenes"] = json!([{ "nodes": [0] }]);
    b.glb.json["scene"] = json!(0);

    // Every bone but the root is a joint of the one skin.
    let bones = bones();
    let index = |name: &str| bones.iter().position(|b| b.0 == name).expect("bone") as u16;
    let joint_nodes: Vec<usize> = (1..bones.len()).collect();
    let slot = |name: &str| index(name) - 1;
    // Body vertices hang from the leg bone below the hips and from the spine above.
    let body_joint = |p: Vec3| -> [u16; 4] {
        let side = if p.x > 0.0 { "L" } else { "R" };
        let name = if p.y > HIP_Y {
            if p.y > 1.1 { "J_Bip_C_Chest".to_string() } else { "J_Bip_C_Spine".to_string() }
        } else if p.y > 0.45 {
            format!("J_Bip_{side}_UpperLeg")
        } else if p.y > 0.08 {
            format!("J_Bip_{side}_LowerLeg")
        } else {
            format!("J_Bip_{side}_Foot")
        };
        [slot(&name), 0, 0, 0]
    };
    let rigid = |b: &mut Builder, joints: &[[u16; 4]]| {
        let j = b.joints(joints);
        let w: Vec<f32> = joints.iter().flat_map(|_| [1.0, 0.0, 0.0, 0.0]).collect();
        (j, b.floats(&w, "VEC4", false))
    };

    // ---- Face: one vertex buffer, a primitive per part.
    let (mut points, mut uvs, mut skin) = (Vec::new(), Vec::new(), Vec::new());
    let (rows, columns) = (49usize, 41usize);
    for r in 0..rows {
        let up = (-85.0 + 170.0 * r as f32 / (rows - 1) as f32).to_radians();
        for c in 0..columns {
            let around = (-80.0 + 160.0 * c as f32 / (columns - 1) as f32).to_radians();
            let mut p = CENTRE + vec3(RADII.x * up.cos() * around.sin(), RADII.y * up.sin(), RADII.z * up.cos() * around.cos());
            if c == columns / 2 {
                p.x = 0.0;
            }
            p.z += nose(p.x, p.y);
            uvs.push(face_uv(p));
            points.push(p);
        }
    }
    for r in 0..rows - 1 {
        for c in 0..columns - 1 {
            let i = |r: usize, c: usize| (r * columns + c) as u32;
            skin.extend([i(r, c), i(r, c + 1), i(r + 1, c + 1), i(r, c), i(r + 1, c + 1), i(r + 1, c)]);
        }
    }
    let mut parts: Vec<(&str, Image, Vec<u32>)> = Vec::new();
    let (mut white, mut line, mut lash, mut iris, mut brow) = (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for side in [-1.0f32, 1.0] {
        let x = side * EYE_X;
        white.extend(quad(&mut points, &mut uvs, (x - 0.014, x + 0.014), (EYE_Y - 0.007, EYE_Y + 0.007), 0.002));
        line.extend(quad(&mut points, &mut uvs, (x - 0.016, x + 0.016), (EYE_Y + 0.006, EYE_Y + 0.009), 0.0025));
        lash.extend(quad(&mut points, &mut uvs, (x - 0.017, x + 0.017), (EYE_Y + 0.008, EYE_Y + 0.011), 0.0026));
        iris.extend(quad(&mut points, &mut uvs, (x - 0.006, x + 0.006), (EYE_Y - 0.0065, EYE_Y + 0.0065), 0.003));
        brow.extend(quad(&mut points, &mut uvs, (x - 0.013, x + 0.013), (EYE_Y + 0.020, EYE_Y + 0.024), 0.002));
    }
    let mouth = quad(&mut points, &mut uvs, (-0.006, 0.006), (MOUTH_Y - 0.002, MOUTH_Y + 0.002), -0.004);
    parts.push(("N00_000_00_Face_00_SKIN (Instance)", face_texture(options.mouth), skin));
    parts.push(("N00_000_00_EyeWhite_00_EYE (Instance)", solid([250, 250, 252]), white));
    parts.push(("N00_000_00_FaceEyeline_00_FACE (Instance)", solid([60, 40, 44]), line));
    parts.push(("N00_000_00_FaceEyelash_00_FACE (Instance)", solid([70, 50, 50]), lash));
    parts.push(("N00_000_00_EyeIris_00_EYE (Instance)", iris_texture(), iris));
    parts.push(("N00_000_00_FaceBrow_00_FACE (Instance)", solid([150, 120, 90]), brow));
    if options.face_mouth {
        parts.push(("N00_000_00_FaceMouth_00_FACE (Instance)", solid([120, 40, 50]), mouth));
    }
    let position = b.positions(&points);
    let normal = b.normals(&points, |_| CENTRE);
    let uv = b.uvs(&uvs);
    let (joints, weights) = rigid(&mut b, &vec![[slot("J_Bip_C_Head"), 0, 0, 0]; points.len()]);
    let mut face_primitives = Vec::new();
    for (name, image, list) in &parts {
        let shade = if name.contains("SKIN") { [0.95, 0.78, 0.76] } else { [1.0; 3] };
        let material = b.material(name, image, shade);
        let indices = b.indices(list);
        face_primitives.push(json!({ "attributes": { "POSITION": position, "NORMAL": normal, "TEXCOORD_0": uv,
            "JOINTS_0": joints, "WEIGHTS_0": weights }, "indices": indices, "material": material }));
    }

    // ---- Body: skin with painted stockings, then the clothes, each its own buffer.
    let mut body_primitives = Vec::new();
    let mut add = |b: &mut Builder, name: &str, image: Image, shade: [f32; 3], pieces: &dyn Fn(&mut Vec<Vec3>, &mut Vec<[f32; 2]>, &mut Vec<u32>)| {
        let (mut points, mut uvs, mut indices) = (Vec::new(), Vec::new(), Vec::new());
        pieces(&mut points, &mut uvs, &mut indices);
        let position = b.positions(&points);
        let normal = b.normals(&points, |p| vec3(if p.y < HIP_Y { p.x.signum() * 0.09 } else { 0.0 }, p.y, 0.0));
        let uv = b.uvs(&uvs);
        let indices = b.indices(&indices);
        let (joints, weights) = rigid(b, &points.iter().map(|p| body_joint(*p)).collect::<Vec<_>>());
        let material = b.material(name, &image, shade);
        body_primitives.push(json!({ "attributes": { "POSITION": position, "NORMAL": normal, "TEXCOORD_0": uv,
            "JOINTS_0": joints, "WEIGHTS_0": weights }, "indices": indices, "material": material }));
    };
    add(&mut b, "N00_000_00_Body_00_SKIN (Instance)", body_texture(), [0.95, 0.75, 0.75], &|p, u, i| {
        for (k, side) in [1.0f32, -1.0].into_iter().enumerate() {
            cylinder(p, u, i, (side * 0.09, 0.0), LEG_Y, (0.035, 0.06), LEG_UV[k]);
        }
        cylinder(p, u, i, (0.0, 0.0), TRUNK_Y, (0.13, 0.05), TRUNK_UV);
    });
    add(&mut b, "N00_001_01_Tops_01_CLOTH (Instance)", top_texture(), [0.81, 0.84, 0.97], &|p, u, i| {
        cylinder(p, u, i, (0.0, 0.0), (0.95, 1.30), (0.14, 0.11), [0.0, 0.0, 1.0, 1.0]);
    });
    add(&mut b, "N00_002_01_Bottoms_01_CLOTH (Instance)", solid([40, 44, 70]), [0.81, 0.84, 0.97], &|p, u, i| {
        cylinder(p, u, i, (0.0, 0.0), (0.68, 0.96), (0.15, 0.14), [0.0, 0.0, 1.0, 1.0]);
    });
    add(&mut b, "N00_006_01_Shoes_01_CLOTH (Instance)", shoe_texture(), [0.81, 0.84, 0.97], &|p, u, i| {
        for side in [1.0f32, -1.0] {
            cylinder(p, u, i, (side * 0.09, 0.02), (0.0, 0.09), (0.05, 0.045), [0.0, 0.0, 1.0, 1.0]);
        }
    });

    // ---- The merged hair.
    let (hp, huv, hi, hj, hw) =
        hair(slot("J_Bip_C_Head"), |k| (slot(&format!("J_Sec_Hair1_{:02}", k + 1)), slot(&format!("J_Sec_Hair2_{:02}", k + 1))));
    let hair_image = hair_texture();
    let hair_material = b.material("N00_000_Hair_00_HAIR (Instance)", &hair_image, [0.84, 0.81, 0.9]);
    let position = b.positions(&hp);
    let normal = b.normals(&hp, |_| CENTRE);
    let uv = b.uvs(&huv);
    let indices = b.indices(&hi);
    let joints = b.joints(&hj);
    let flat: Vec<f32> = hw.iter().flatten().copied().collect();
    let weights = b.floats(&flat, "VEC4", false);
    let matrices: Vec<f32> = joint_nodes
        .iter()
        .flat_map(|&n| glam::Mat4::from_translation(-file(bones[n].2)).to_cols_array())
        .collect();
    let ibm = b.floats(&matrices, "MAT4", false);

    let mut nodes: Vec<Value> = bones
        .iter()
        .map(|(name, parent, at)| {
            let local = file(*at) - parent.map_or(Vec3::ZERO, |p| file(bones[p].2));
            json!({ "name": name, "translation": local.to_array() })
        })
        .collect();
    let mut children: Vec<Vec<usize>> = vec![Vec::new(); nodes.len()];
    for (i, (_, parent, _)) in bones.iter().enumerate() {
        if let Some(p) = parent {
            children[*p].push(i);
        }
    }
    for (mesh, name) in ["Face", "Body", "Hair001"].into_iter().enumerate() {
        let node = json!({ "name": name, "mesh": mesh, "skin": 0 });
        children[0].push(nodes.len());
        nodes.push(node);
        children.push(Vec::new());
    }
    for (node, list) in nodes.iter_mut().zip(&children) {
        if !list.is_empty() {
            node["children"] = json!(list);
        }
    }
    b.glb.json["nodes"] = json!(nodes);
    b.glb.json["skins"] = json!([{ "joints": joint_nodes, "inverseBindMatrices": ibm }]);
    b.glb.json["meshes"] = json!([
        { "name": "Face.baked", "primitives": face_primitives },
        { "name": "Body.baked", "primitives": body_primitives },
        { "name": "Hair001.baked", "primitives": [{
            "attributes": { "POSITION": position, "NORMAL": normal, "TEXCOORD_0": uv, "JOINTS_0": joints, "WEIGHTS_0": weights },
            "indices": indices, "material": hair_material }] },
    ]);
    b.glb.json["materials"] = json!(b.materials);
    let human = |bone: &str, node: &str| json!({ "bone": bone, "node": index(node) });
    b.glb.json["extensions"] = json!({ "VRM": {
        "exporterVersion": "test fixture",
        "meta": { "title": "fixture", "author": "tametsume tests", "licenseName": "CC0", "allowedUserName": "Everyone",
            "violentUssageName": "Allow", "sexualUssageName": "Disallow", "commercialUssageName": "Allow" },
        "humanoid": { "humanBones": [
            human("hips", "J_Bip_C_Hips"), human("spine", "J_Bip_C_Spine"), human("chest", "J_Bip_C_Chest"),
            human("neck", "J_Bip_C_Neck"), human("head", "J_Bip_C_Head"),
            human("leftUpperLeg", "J_Bip_L_UpperLeg"), human("leftLowerLeg", "J_Bip_L_LowerLeg"), human("leftFoot", "J_Bip_L_Foot"),
            human("rightUpperLeg", "J_Bip_R_UpperLeg"), human("rightLowerLeg", "J_Bip_R_LowerLeg"), human("rightFoot", "J_Bip_R_Foot"),
        ] },
        "blendShapeMaster": { "blendShapeGroups": [] },
        "secondaryAnimation": { "boneGroups": [], "colliderGroups": [] },
        "materialProperties": b.properties,
    } });
    b.glb.json["extensionsUsed"] = json!(["VRM"]);
    b.glb
}

/// The fixture written to `directory/name.vrm`, with a character file beside it whose
/// `[base]` names it, followed by `extra`.
pub fn write(directory: &Path, name: &str, options: Options, extra: &str) -> PathBuf {
    std::fs::create_dir_all(directory).unwrap();
    std::fs::write(directory.join(format!("{name}.vrm")), build(options).write().unwrap()).unwrap();
    let toml = directory.join(format!("{name}.toml"));
    std::fs::write(&toml, format!("name = \"{name}\"\n[base]\nmodel = \"{name}.vrm\"\n{extra}")).unwrap();
    toml
}
