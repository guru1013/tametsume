//! Review sheets for the body of a `[base]` avatar, drawn as a mannequin: no hair, no face
//! paint, no textures of the avatar's own.
//!
//! `body_layers.png`        skeleton, volumes, surface and checker; at rest and bent.
//! `surface_continuity.png` one upper arm alone, checker and hard two-tone.
//! `body_regions.png`       the same limbs with less and more volume.
//!
//! And from code alone, never from an avatar (`mannequins`):
//!
//! `volume_points.png`      a leg and foot with their volume points and cross-sections.
//! `body_presets.png`       every body type lofted from its points.
//! `thigh_profile.png`      the oval thigh beside the old round one.
//! `band_compare.png`       a band's physics at three firmnesses.

use crate::body::{self, Body, Placed, Pose, Rig, Shape, Surface};
use crate::bodycheck;
use crate::figure::{self, Mannequin};
use crate::glb::Glb;
use crate::mesh::{Image, Material, Mesh, Model, Part, Primitive, Surface as Paint};
use crate::registry::Character;
use crate::render::{Renderer, View, camera};
use glam::{Vec2, Vec3, vec3};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Drawing units per metre.
const SCALE: f32 = 2.5;

const CLAY: usize = 0;
const CHECKER: usize = 1;
const BONE: usize = 2;
const BAND: usize = 3;
const FABRIC: usize = 4;
const TINTS: usize = 5;

/// Positions, normals and texture coordinates of a triangle's corners.
type Triangle = ([Vec3; 3], [Vec3; 3], [Vec2; 3]);

/// The avatar's file is turned half way round from the way the renderer looks.
fn drawn(p: Vec3) -> Vec3 {
    vec3(-p.x, p.y, -p.z) * SCALE
}

fn scene() -> Model {
    let mut textures: Vec<(&'static str, Image)> = Vec::new();
    let mut materials = Vec::new();
    let mut flat = |lit: [u8; 3], outline: f32| {
        let shade = lit.map(|v| (v as f32 * 0.68) as u8);
        textures.push(("lit", Image::new(4, 4, lit)));
        textures.push(("shade", Image::new(4, 4, shade)));
        materials.push(Material {
            name: "body",
            lit: textures.len() - 2,
            shade: textures.len() - 1,
            outline_color: [70, 60, 66],
            outline_width: outline,
            double_sided: true,
            outline_mask: None,
            surface: Paint::default(),
        });
    };
    flat([214, 204, 196], 0.006);
    flat([235, 235, 235], 0.006);
    flat([70, 74, 96], 0.0);
    flat([52, 46, 60], 0.0);
    flat([128, 112, 130], 0.006);
    // Volumes: trunk, legs, arms, soft parts.
    for tint in [[150, 176, 204], [158, 196, 160], [214, 178, 140], [210, 140, 160]] {
        flat(tint, 0.005);
    }
    // The checker material's two textures.
    for (slot, shade) in [(2, 1.0), (3, 0.62)] {
        const SIZE: usize = 1024;
        let mut image = Image::new(SIZE, SIZE, [0; 3]);
        for y in 0..SIZE {
            for x in 0..SIZE {
                let (column, row) = (x * 64 / SIZE, y * 64 / SIZE);
                let base: [f32; 3] = if (column + row) % 2 == 0 {
                    [236.0, 236.0, 236.0]
                } else {
                    [60.0 + 150.0 * x as f32 / SIZE as f32, 90.0, 60.0 + 150.0 * y as f32 / SIZE as f32]
                };
                image.put(x, y, base.map(|v| (v * shade) as u8));
            }
        }
        textures[slot] = ("checker", image);
    }
    Model { primitives: Vec::new(), expressions: Vec::new(), materials, textures, toony: 0.95, shift: -0.05, scale: 1.0 / SCALE }
}

/// Add triangles of one material: positions in the file's frame.
fn add(model: &mut Model, material: usize, triangles: &[Triangle]) {
    let mut mesh = Mesh::default();
    for (positions, normals, uvs) in triangles {
        for k in 0..3 {
            let v = mesh.push(drawn(positions[k]), uvs[k], 1.0);
            mesh.normals[v as usize] = vec3(-normals[k].x, normals[k].y, -normals[k].z);
            mesh.indices.push(v);
        }
    }
    model.primitives.push(Primitive { part: Part::Face, group: "body", mesh, material });
}

/// The triangles of a surface that `pick` gives a material.
fn skin(model: &mut Model, surface: &Surface, pick: impl Fn(usize, &str, [u32; 3]) -> Option<usize>) {
    let mut found: Vec<Vec<_>> = vec![Vec::new(); model.materials.len()];
    for (number, piece) in surface.pieces.iter().enumerate() {
        let b = &surface.buffers[piece.buffer];
        for t in piece.indices.chunks(3) {
            let t = [t[0], t[1], t[2]];
            if let Some(m) = pick(number, &piece.material, t) {
                found[m].push((t.map(|i| b.positions[i as usize]), t.map(|i| b.normals[i as usize]), t.map(|i| b.uvs[i as usize])));
            }
        }
    }
    for (material, list) in found.iter().enumerate().filter(|f| !f.1.is_empty()) {
        add(model, material, list);
    }
}

/// A smooth shell over `u` 0..1 (pole to pole) and around.
fn shell(model: &mut Model, material: usize, point: impl Fn(f32, f32) -> (Vec3, Vec3)) {
    const RINGS: usize = 24;
    const AROUND: usize = 24;
    let mut list = Vec::new();
    for i in 0..RINGS {
        for j in 0..AROUND {
            let at = |i: usize, j: usize| point(i as f32 / RINGS as f32, j as f32 / AROUND as f32 * std::f32::consts::TAU);
            for corners in [[at(i, j), at(i + 1, j), at(i + 1, j + 1)], [at(i, j), at(i + 1, j + 1), at(i, j + 1)]] {
                let mut p = corners.map(|c| c.0);
                let mut n = corners.map(|c| c.1);
                if (p[1] - p[0]).cross(p[2] - p[0]).dot(n[0] + n[1] + n[2]) < 0.0 {
                    p.swap(1, 2);
                    n.swap(1, 2);
                }
                list.push((p, n, [Vec2::ZERO; 3]));
            }
        }
    }
    add(model, material, &list);
}

fn capsule(model: &mut Model, material: usize, from: Vec3, to: Vec3, ends: [f32; 2]) {
    let axis = (to - from).normalize_or(Vec3::Y);
    let (side, other) = axis.any_orthonormal_pair();
    shell(model, material, |u, angle| {
        let out = side * angle.cos() + other * angle.sin();
        // The first and last quarters are the caps.
        let (centre, radius, tilt) = if u < 0.25 {
            (from, ends[0], -(1.0 - u / 0.25))
        } else if u > 0.75 {
            (to, ends[1], (u - 0.75) / 0.25)
        } else {
            (from.lerp(to, (u - 0.25) / 0.5), ends[0] + (ends[1] - ends[0]) * (u - 0.25) / 0.5, 0.0)
        };
        let a = tilt * std::f32::consts::FRAC_PI_2;
        let normal = out * a.cos() + axis * a.sin();
        (centre + normal * radius, normal)
    });
}

fn ellipsoid(model: &mut Model, material: usize, centre: Vec3, radii: Vec3, turn: glam::Mat3) {
    shell(model, material, |u, angle| {
        let a = (u - 0.5) * std::f32::consts::PI;
        let unit = vec3(a.cos() * angle.cos(), a.sin(), a.cos() * angle.sin());
        (centre + turn * (unit * radii), turn * (unit / radii).normalize())
    });
}

fn skeleton(model: &mut Model, rig: &Rig, pose: &Pose) {
    let nodes = body::placed_nodes(rig, pose);
    let humanoid: std::collections::HashSet<usize> = rig.bones.values().copied().collect();
    let finger = |n: &str| ["Thumb", "Index", "Middle", "Ring", "Little", "Eye", "jaw"].iter().any(|f| n.contains(f));
    for (name, &node) in rig.bones.iter().filter(|b| !finger(b.0)) {
        let at = nodes[node].0;
        ellipsoid(model, BONE, at, Vec3::splat(0.017), glam::Mat3::IDENTITY);
        let mut up = rig.parents[node];
        while let Some(p) = up {
            if humanoid.contains(&p) {
                break;
            }
            up = rig.parents[p];
        }
        if let Some(p) = up
            && name != "hips"
        {
            capsule(model, BONE, nodes[p].0, at, [0.009, 0.005]);
        }
    }
}

fn volumes(model: &mut Model, rig: &Rig, list: &[Placed], pose: &Pose) {
    let nodes = body::placed_nodes(rig, pose);
    for v in list {
        let Some(&node) = rig.bones.get(&v.bone) else { continue };
        let (at, turn) = nodes[node];
        let to = |p: Vec3| at + turn * (p - rig.worlds[node]);
        let tint = TINTS
            + match v.name {
                "chest" | "belly" | "hips" => 3,
                n if n.contains("arm") || n == "hand" => 2,
                n if ["thigh", "calf", "foot"].contains(&n) => 1,
                _ => 0,
            };
        match v.shape {
            Shape::Capsule { from, to: end, ends, .. } => capsule(model, tint, to(from), to(end), ends),
            Shape::Ellipsoid { centre, radii } => ellipsoid(model, tint, to(centre), radii, turn),
        }
    }
}

/// A view of a box given in the file's frame, from `yaw`.
pub(crate) fn look(low: Vec3, high: Vec3, yaw: f32, width: usize, height: usize) -> View {
    let (a, b) = (drawn(low), drawn(high));
    let (centre, size) = ((a + b) / 2.0, (a - b).abs());
    let yaw_rad = yaw.to_radians();
    let across = size.x * yaw_rad.cos().abs() + size.z * yaw_rad.sin().abs();
    let half = (size.y / 2.0).max(across / 2.0 * height as f32 / width as f32) * 1.08;
    View { target: centre, half, light: (-55.0, 25.0), ..View::face(yaw, width, height) }
}

fn grid(columns: usize, width: usize, height: usize, cells: Vec<(Model, View, String)>) -> Image {
    let rows = cells.len().div_ceil(columns);
    let mut sheet = Image::new(columns * (width + 2), rows * (height + 2), [255; 3]);
    let drawn: Vec<Image> = std::thread::scope(|scope| {
        let running: Vec<_> = cells
            .iter()
            .map(|(model, view, text)| {
                scope.spawn(move || {
                    let mut picture = Renderer::new(model).picture(view);
                    crate::sheet::label(&mut picture, 10, 10, text);
                    picture
                })
            })
            .collect();
        running.into_iter().map(|h| h.join().expect("drawing a cell")).collect()
    });
    for (i, picture) in drawn.iter().enumerate() {
        sheet.blit(picture, (i % columns) * (width + 2), (i / columns) * (height + 2));
    }
    sheet
}

/// An avatar shaped by `body`: its rig, surface and volumes.
struct Figure {
    rig: Rig,
    glb: Glb,
    surface: Surface,
}

fn figure(c: &Character, body: Option<&Body>) -> Result<Figure, String> {
    let mut glb = crate::base::assemble(c)?;
    if let Some(body) = body {
        body::apply(&mut glb, body);
    }
    let rig = Rig::new(&glb);
    let surface = Surface::read(&glb);
    Ok(Figure { rig, glb, surface })
}

/// Skin of one limb: triangles within its volume.
fn limb<'a>(figure: &'a Figure, v: &'a Placed, material: usize) -> impl Fn(usize, &str, [u32; 3]) -> Option<usize> + 'a {
    move |number, name, t| {
        if !name.contains("SKIN") || name.contains("_FACE") || name.contains("Face_") {
            return None;
        }
        let p = figure.surface.corners(number, t);
        let centre = (p[0] + p[1] + p[2]) / 3.0;
        let Shape::Capsule { from, to, radius, .. } = v.shape else { return None };
        let along = to - from;
        let s = (centre - from).dot(along) / along.length_squared();
        let near = (centre - (from + along * s.clamp(0.0, 1.0))).length() < 2.1 * radius;
        (near && (-0.04..=1.04).contains(&s) && centre.x * -(v.side as f32) > 0.0).then_some(material)
    }
}

/// The box round a limb, the same whatever is done to it.
fn around(v: &Placed) -> (Vec3, Vec3) {
    let Shape::Capsule { from, to, radius, .. } = v.shape else { return (Vec3::ZERO, Vec3::ONE) };
    let reach = Vec3::splat(radius * 1.5);
    (from.min(to) - reach * vec3(1.0, 0.1, 1.0), from.max(to) + reach * vec3(1.0, 0.1, 1.0))
}

fn only(c: &Character, text: &str) -> Result<Figure, String> {
    let table: toml::Value = toml::from_str(text).map_err(|e| e.to_string())?;
    figure(c, Some(&body::parse(&table)?))
}

pub fn write(c: &Character, out: &Path) -> Result<Vec<PathBuf>, String> {
    std::fs::create_dir_all(out).map_err(|e| format!("{}: {e}", out.display()))?;
    let body = c.body.clone().unwrap_or_default();
    let plain = figure(c, None)?;
    let shaped = figure(c, Some(&body))?;
    let fitted = body::fit(&plain.rig, &plain.surface, &body.points());
    let find = |name: &str| fitted.iter().find(|v| v.name == name && v.side == 1).ok_or(format!("the avatar has no {name}"));
    let (thigh, arm) = (find("thigh")?, find("upper_arm")?);
    let mut written = Vec::new();
    let mut save = |name: &str, image: Image| -> Result<(), String> {
        let path = out.join(name);
        std::fs::write(&path, image.png()?).map_err(|e| format!("{}: {e}", path.display()))?;
        written.push(path);
        Ok(())
    };

    // ---- Layers, at rest and bent.
    let mut turns: Vec<(&str, Vec3, f32)> = ["shoulder", "elbow", "hip", "knee", "waist"].iter().flat_map(|j| bodycheck::bend(j)).collect();
    turns.push(("rightUpperArm", Vec3::Z, -70.0));
    let mut poses = vec![("REST", Pose::default(), 0.0), ("BENT", Pose::bent(&plain.rig, &turns), 55.0)];
    if let Some(path) = &body.test_clip {
        let clip = bodycheck::Clip::read(Path::new(path), &plain.rig, &plain.glb)?;
        let node = |b: &str| plain.rig.bones.get(b).copied();
        if let (Some(p), Some(j)) = (node("hips"), node("leftUpperLeg"))
            && let Some((frame, _)) = clip.strongest(&plain.rig, p, j)
        {
            poses.push(("CLIP", clip.frames[frame].clone(), 35.0));
        }
    }
    let mut cells = Vec::new();
    for (name, pose, yaw) in &poses {
        let places = body::placed_nodes(&plain.rig, pose);
        let mut low = Vec3::MAX;
        let mut high = Vec3::MIN;
        for &node in plain.rig.bones.values() {
            low = low.min(places[node].0 - Vec3::splat(0.07));
            high = high.max(places[node].0 + Vec3::splat(0.07));
        }
        high.y += 0.12;
        let view = look(low - Vec3::splat(0.07), high + Vec3::splat(0.07), *yaw, 440, 640);
        for layer in ["SKELETON", "VOLUMES", "SURFACE", "CHECKER"] {
            let mut model = scene();
            match layer {
                "SKELETON" => skeleton(&mut model, &plain.rig, pose),
                "VOLUMES" => {
                    volumes(&mut model, &plain.rig, &fitted, pose);
                    skeleton(&mut model, &plain.rig, pose);
                }
                _ => {
                    let (bent, _) = body::skinned(&shaped.rig, &shaped.glb, &shaped.surface, pose);
                    let material = if layer == "SURFACE" { CLAY } else { CHECKER };
                    skin(&mut model, &bent, |_, name, _| (name.contains("SKIN") || name.contains("CLOTH")).then_some(material));
                }
            }
            cells.push((model, view, format!("{name} {layer}")));
        }
    }
    save("body_layers.png", grid(4, 440, 640, cells))?;

    // ---- One upper arm: untouched, shaped, shaped and bent.
    let mut cells = Vec::new();
    for (row, figure, bent) in [("UNTOUCHED", &plain, false), ("SHAPED", &shaped, false), ("BENT", &shaped, true)] {
        for (name, v, joint, yaw) in [("UPPER ARM", arm, "elbow", 0.0)] {
            for (style, material) in [("CHECKER", CHECKER), ("TWO TONE", CLAY)] {
                let (mut low, mut high) = around(v);
                let mut model = scene();
                let mut surface = figure.surface.clone();
                let mut yaw = yaw;
                if bent {
                    surface = body::skinned(&figure.rig, &figure.glb, &figure.surface, &Pose::bent(&figure.rig, &bodycheck::bend(joint))).0;
                    // Seen from the side the joint folds in.
                    yaw = if joint == "knee" { 80.0 } else { 0.0 };
                }
                // Pick by the rest shape; draw the bent one.
                let pick = limb(figure, v, material);
                let with_next = |number: usize, material_name: &str, t: [u32; 3]| {
                    pick(number, material_name, t).or_else(|| {
                        if !bent {
                            return None;
                        }
                        let next = fitted.iter().find(|n| n.side == 1 && n.name == if joint == "knee" { "calf" } else { "forearm" })?;
                        limb(figure, next, material)(number, material_name, t)
                    })
                };
                skin(&mut model, &surface, with_next);
                if bent {
                    // Room for the part that swung away.
                    let length = (high - low).max_element();
                    if joint == "knee" {
                        low -= vec3(0.0, 0.1, 0.0);
                        high.z += length * 0.7;
                    } else {
                        low.z -= length * 0.9;
                    }
                }
                let mut view = look(low, high, yaw, 440, 440);
                if bent && joint == "elbow" {
                    view.pitch = 55.0;
                }
                cells.push((model, view, format!("{row} {name} {style}")));
            }
        }
    }
    save("surface_continuity.png", grid(2, 440, 440, cells))?;

    // ---- Volume less and more, and a stocking top at two depths.
    let mut cells = Vec::new();
    for (region, name, v, yaw) in [("thigh", "THIGH", thigh, 0.0), ("upper_arm", "UPPER ARM", arm, 0.0)] {
        for (amount, text) in [(-0.8f32, "LESS"), (0.0, "AS IS"), (0.8, "MORE")] {
            let figure = only(c, &format!("[region.{region}]\nvolume = {amount:.1}\ndetail = 1\n"))?;
            let mut model = scene();
            skin(&mut model, &figure.surface, limb(&figure, v, CLAY));
            let (low, high) = around(v);
            cells.push((model, look(low, high, yaw, 440, 440), format!("{name} {text}")));
        }
    }
    save("body_regions.png", grid(3, 440, 440, cells))?;
    Ok(written)
}

/// A stocking top on the test limb, with `extra` settings.
fn demo_band(extra: &str) -> Result<Body, String> {
    let text = format!("[[band]]\nregion = \"thigh\"\nat = 0.52\nwidth_mm = 30\n{extra}");
    body::parse(&toml::from_str(&text).map_err(|e| e.to_string())?)
}

/// The test limb drawn: skin, strap and fabric.
fn limb_model(surface: &Surface, checker: bool) -> Model {
    let mut model = scene();
    for material in &mut model.materials {
        // A fine line: this is seen close.
        material.outline_width = material.outline_width.min(0.0028);
    }
    skin(&mut model, surface, |_, name, _| {
        Some(if name.contains("band") {
            BAND
        } else if name.contains("sleeve") {
            FABRIC
        } else if checker {
            CHECKER
        } else {
            CLAY
        })
    });
    model
}

/// The view of the test limb round a band `up` metres, from `yaw`.
pub fn band_view_at(yaw: f32, up: f32, width: usize, height: usize) -> View {
    let reach = vec3(0.095, 0.075, 0.095);
    let centre = vec3(0.0, up, 0.0);
    look(centre - reach, centre + reach, yaw, width, height)
}

/// Metres up of the band's centre on the test limb, and the limb's radius there.
fn band_height(band: &body::Band) -> (f32, f32) {
    let (_, volumes) = body::test_limb(band, false);
    let Shape::Capsule { from, to, .. } = volumes[0].shape else { return (0.0, 0.07) };
    let along = band.at * from.distance(to);
    (from.y - along, volumes[0].radius_at(along, std::f32::consts::FRAC_PI_2))
}

/// The outline of the limb's outer side, resting in grey and pressed in dark, drawn on the
/// right, bare skin up, stretched sideways three times so that any dip or swell shows.
fn plot(body: &Body, width: usize, height: usize) -> Result<Image, String> {
    let (rest, pressed) = body::pressed_limb(body)?;
    let (middle, radius) = band_height(&demo_band("")?.first());
    let mut image = Image::new(width, height, [236, 237, 241]);
    // The outer side is toward -X: one column of the skin.
    let outline = |surface: &Surface| -> Vec<(f32, f32)> {
        let mut points: Vec<(f32, f32, f32)> = rest.buffers[0]
            .positions
            .iter()
            .zip(&surface.buffers[0].positions)
            .filter(|(r, _)| r.z.abs() < 1e-4 && r.x < 0.0)
            .map(|(r, p)| (r.y, -p.x, p.y))
            .collect();
        points.sort_by(|a, b| a.0.total_cmp(&b.0));
        points.iter().map(|p| (p.1, p.2)).collect()
    };
    // Pixels per metre upward, about the band.
    let scale = height as f32 / 0.17;
    let pixel = |r: f32, up: f32| (width as f32 * 0.5 + (r - radius) * scale * 3.0, height as f32 * 0.55 - (up - middle) * scale);
    for (points, color) in [(outline(&rest), [170, 172, 182]), (outline(&pressed), [60, 50, 70])] {
        for pair in points.windows(2) {
            line(&mut image, pixel(pair[0].0, pair[0].1), pixel(pair[1].0, pair[1].1), color);
        }
    }
    crate::sheet::label(&mut image, 10, 10, "SILHOUETTE WIDE 3");
    Ok(image)
}

fn line(image: &mut Image, a: (f32, f32), b: (f32, f32), color: [u8; 3]) {
    let steps = ((a.0 - b.0).abs().max((a.1 - b.1).abs()) as usize + 1) * 2;
    for i in 0..=steps {
        let k = i as f32 / steps as f32;
        let (x, y) = (a.0 + (b.0 - a.0) * k, a.1 + (b.1 - a.1) * k);
        if x >= 1.0 && y >= 1.0 && (x as usize) < image.width - 2 && (y as usize) < image.height - 2 {
            for (dx, dy) in [(0, 0), (1, 0), (0, 1)] {
                image.put(x as usize + dx, y as usize + dy, color);
            }
        }
    }
}

/// The limb as small as a game shows it, `height` pixels.
fn whole(height: usize) -> View {
    look(vec3(-0.11, -0.195, -0.11), vec3(0.11, 0.195, 0.11), 0.0, height * 3 / 5, height)
}

/// Row B's `exaggerate` on the comparison sheet.
const EXAGGERATED: f32 = 1.7;

/// Band settings side by side: front, turned, outline, and as small as a game shows it.
fn band_columns(cases: &[(String, String)]) -> Result<Image, String> {
    const W: usize = 440;
    const H: usize = 440;
    let mut sheet = Image::new(cases.len() * (W + 2), 4 * (H + 2), [255; 3]);
    for (column, (name, settings)) in cases.iter().enumerate() {
        let settings = demo_band(settings)?;
        let (_, pressed) = body::pressed_limb(&settings)?;
        let model = limb_model(&pressed, false);
        let renderer = Renderer::new(&model);
        let x = column * (W + 2);
        let height = band_height(&settings.first()).0;
        for (row, (yaw, text)) in [(0.0, "FRONT"), (-60.0, "TURNED")].into_iter().enumerate() {
            let mut picture = renderer.picture(&band_view_at(yaw, height, W, H));
            crate::sheet::label(&mut picture, 10, 10, &format!("{name} {text}"));
            sheet.blit(&picture, x, row * (H + 2));
        }
        sheet.blit(&plot(&settings, W, H)?, x, 2 * (H + 2));
        // 130 pixels tall as it is, and the same pixels three times the size.
        let game = renderer.picture(&whole(130));
        let mut small = Image::new(W, H, [196, 199, 210]);
        small.blit(&game, 30, 150);
        for y in 0..game.height * 3 {
            for dx in 0..game.width * 3 {
                small.put(160 + dx, 30 + y, game.get(dx / 3, y / 3));
            }
        }
        crate::sheet::label(&mut small, 10, 10, &format!("{name} 130 PX AND 3X"));
        sheet.blit(&small, x, 3 * (H + 2));
    }
    Ok(sheet)
}

/// Where the picture of a place falls in a view of the drawn scene.
fn projected(view: &View, p: Vec3) -> (f32, f32) {
    let q = camera(view.yaw, view.pitch) * (drawn(p) - view.target);
    let focal = view.height as f32 / 2.0 / view.half * 8.0;
    let depth = 8.0 - q.z;
    (view.width as f32 / 2.0 + q.x * focal / depth, view.height as f32 / 2.0 - q.y * focal / depth)
}

pub(crate) fn mesh_model(triangles: &[([Vec3; 3], [Vec3; 3])]) -> Model {
    let mut model = scene();
    for material in &mut model.materials {
        material.outline_width = material.outline_width.min(0.0035);
    }
    let list: Vec<Triangle> = triangles.iter().map(|&(p, n)| (p, n, [Vec2::ZERO; 3])).collect();
    add(&mut model, CLAY, &list);
    model
}

/// One cross-section drawn, front up and outer right, `scale` pixels a millimetre.
fn section_plot(image: &mut Image, centre: (f32, f32), scale: f32, r: [f32; 4], exponent: f32, color: [u8; 3]) {
    let at = |i: usize| {
        let a = i as f32 / 120.0 * std::f32::consts::TAU;
        let l = figure::reach(r, a.cos(), a.sin(), exponent) * 1000.0 * scale;
        (centre.0 + a.sin() * l, centre.1 - a.cos() * l)
    };
    for i in 0..120 {
        line(image, at(i), at(i + 1), color);
    }
    let [f, b, i, o] = r.map(|v| v * 1000.0 * scale);
    for end in [(0.0, -f), (0.0, b), (-i, 0.0), (o, 0.0)] {
        line(image, centre, (centre.0 + end.0, centre.1 + end.1), [180, 180, 190]);
    }
}

/// The left leg and foot with every volume point marked, and the sections.
fn volume_points() -> Image {
    let preset = figure::standard();
    let points = figure::resolve(preset, &BTreeMap::new()).expect("the standard");
    let mannequin = Mannequin::leg(preset, &points);
    let (triangles, _) = mannequin.mesh(0.0025);
    let mut model = mesh_model(&triangles);
    // The points on the leg and foot, numbered from the hip: (loft, distance, name).
    let mut marked: Vec<(usize, f32, String)> = Vec::new();
    for (chain, loft) in [(2, &mannequin.lofts[2]), (3, &mannequin.lofts[3])] {
        // The last of the calf's only closes the ankle into the foot.
        for point in points.iter().filter(|p| figure::chain_of(&p.on) == Some(chain) && p.name != "ankle_base") {
            let &(_, a, b, start) = loft.segments.iter().find(|g| g.0 == point.on).expect("its bone");
            marked.push((chain, start + point.at * a.distance(b), point.name.replace('_', " ").to_uppercase()));
        }
    }
    // Where each section's outline is, at an angle from front toward outer.
    let surface_at = |chain: usize, s: f32, angle: f32| {
        let loft = &mannequin.lofts[chain];
        let (centre, front, outer) = loft.section(s);
        let exponent = if chain == 3 && angle.cos() < 0.0 { 5.0 } else { preset.exponent };
        let out = front * angle.cos() + outer * angle.sin();
        let r = figure::reach(loft.profile.at(s), angle.cos(), angle.sin(), exponent);
        let mut p = centre + out * r;
        p.y = p.y.max(0.0);
        p
    };
    for (chain, s, _) in &marked {
        for i in 0..56 {
            let p = surface_at(*chain, *s, i as f32 / 56.0 * std::f32::consts::TAU);
            let big = i % 14 == 0;
            ellipsoid(&mut model, if big { BAND } else { BONE }, p, Vec3::splat(if big { 0.0048 } else { 0.0022 }), glam::Mat3::IDENTITY);
        }
    }
    let hip = mannequin.skeleton.joints["UpperLeg"];
    let leg_box = (vec3(hip.x - 0.14, -0.01, -0.16), vec3(hip.x + 0.14, hip.y + 0.06, 0.12));
    let foot_box = (vec3(hip.x - 0.09, -0.01, -0.19), vec3(hip.x + 0.09, 0.11, 0.07));
    const W: usize = 440;
    let mut sheet = Image::new(4 * (W + 2), 900 + 300 + 2 * 242 + 8, [255; 3]);
    let renderer = Renderer::new(&model);
    let numbered = |picture: &mut Image, view: &View, angle: f32, chains: &[usize]| {
        for (number, (chain, s, _)) in marked.iter().enumerate().filter(|m| chains.contains(&m.1.0)) {
            let at = projected(view, surface_at(*chain, *s, angle));
            let x = (at.0 as usize + 10).min(picture.width - 26);
            crate::sheet::label(picture, x, (at.1 as usize).saturating_sub(7), &format!("{}", number + 1));
        }
    };
    // Whole leg: front, outer side, back; and the sole.
    let leg_views = [(0.0, "FRONT", std::f32::consts::FRAC_PI_2), (90.0, "OUTER SIDE", std::f32::consts::PI), (180.0, "BACK", -std::f32::consts::FRAC_PI_2)];
    for (i, (yaw, text, angle)) in leg_views.into_iter().enumerate() {
        let view = look(leg_box.0, leg_box.1, yaw, W, 900);
        let mut picture = renderer.picture(&view);
        numbered(&mut picture, &view, angle, &[2]);
        crate::sheet::label(&mut picture, 10, 10, text);
        sheet.blit(&picture, i * (W + 2), 0);
    }
    // From below: toes up.
    let flat = (vec3(foot_box.0.x, 0.0, foot_box.0.z), vec3(foot_box.1.x, 0.0, foot_box.1.z));
    let sole = View { pitch: -90.0, light: (-20.0, 20.0), half: (flat.1.z - flat.0.z) * SCALE * 0.62, ..look(flat.0, flat.1, 0.0, W, 900) };
    // The foot alone for the views along the leg.
    let mut alone = mesh_model(&Mannequin::foot(preset, &points).mesh(0.0025).0);
    for (chain, s, _) in marked.iter().filter(|m| m.0 == 3) {
        for i in 0..56 {
            let p = surface_at(*chain, *s, i as f32 / 56.0 * std::f32::consts::TAU);
            ellipsoid(&mut alone, BONE, p, Vec3::splat(0.0016), glam::Mat3::IDENTITY);
        }
    }
    let below = Renderer::new(&alone);
    let mut picture = below.picture(&sole);
    crate::sheet::label(&mut picture, 10, 10, "SOLE");
    sheet.blit(&picture, 3 * (W + 2), 0);
    let foot_views = [(-90.0, 0.0, "FOOT INNER", std::f32::consts::FRAC_PI_4 * 0.0), (90.0, 0.0, "FOOT OUTER", 0.0), (90.0, 89.0, "FOOT TOP", std::f32::consts::FRAC_PI_2), (35.0, 25.0, "FOOT TURNED", 0.0)];
    for (i, (yaw, pitch, text, angle)) in foot_views.into_iter().enumerate() {
        let view = View { pitch, ..look(foot_box.0, foot_box.1, yaw, W, 300) };
        let mut picture = if pitch > 80.0 { below.picture(&view) } else { renderer.picture(&view) };
        if i < 3 {
            numbered(&mut picture, &view, angle, &[3]);
        }
        crate::sheet::label(&mut picture, 10, 10, text);
        sheet.blit(&picture, i * (W + 2), 902);
    }
    // Cross-sections, all to one scale: eight to a row.
    for (number, (chain, s, name)) in marked.iter().enumerate() {
        let mut cell = Image::new(218, 240, [236, 237, 241]);
        let exponent = preset.exponent;
        section_plot(&mut cell, (109.0, 132.0), 1.0, mannequin.lofts[*chain].profile.at(*s), exponent, [60, 50, 70]);
        crate::sheet::label(&mut cell, 6, 6, &format!("{} {name}", number + 1));
        sheet.blit(&cell, (number % 8) * 220, 902 + 302 + (number / 8) * 242);
    }
    sheet
}

/// What a body type measures: from its points and its mesh.
fn measured(name: &str, preset: &figure::Preset, points: &[figure::Point], volume: f32) -> Value {
    let scale = preset.height / 1.6 / 1000.0;
    let girth = |p: &figure::Point| figure::girth(p.radii.map(|r| r * scale), preset.exponent);
    let of = |names: &[&str], pick: fn(f32, f32) -> f32, start: f32| points.iter().filter(|p| names.contains(&p.name.as_str())).fold(start, |a, p| pick(a, girth(p)));
    let waist = of(&["waist_narrow", "waist_upper", "waistline"], f32::min, f32::MAX);
    let hips = of(&["hip_widest", "buttock_apex"], f32::max, 0.0);
    let thigh = of(&["thigh_fullest"], f32::max, 0.0);
    let width = |name: &str| points.iter().find(|p| p.name == name).map_or(0.0, |p| p.radii[3] * scale);
    let skeleton = figure::Skeleton::new(preset);
    let shoulders = 2.0 * (skeleton.joints["UpperArm"].x.abs() + width("shoulder_cap"));
    let hip_width = 2.0 * width("hip_widest").max(width("buttock_apex"));
    let round = |v: f32| crate::thousandths(v);
    json!({
        "preset": name,
        "height_m": round(preset.height),
        "heads": round(preset.heads),
        // Body tissue is about as dense as water.
        "mass_kg": (volume * 1010.0 * 10.0).round() / 10.0,
        "waist_over_hip": round(waist / hips),
        "shoulder_over_hip_width": round(shoulders / hip_width),
        "thigh_girth_cm": (thigh * 1000.0).round() / 10.0,
        "thigh_girth_over_height": round(thigh / preset.height),
    })
}

/// What a body type measures against its row of `proportions.toml`: every measure with its
/// range, and `failed` and `warned` for those outside it (a gated measure fails, the others warn).
pub fn proportions(name: &str, mannequin: &Mannequin) -> Value {
    let found = figure::check_proportions(name, &mannequin.proportions());
    let list = |keep: &dyn Fn(&figure::Finding) -> bool| -> Vec<Value> {
        found.iter().filter(|f| keep(f)).map(|f| json!({ "measure": f.name, "value": crate::thousandths(f.value), "range": f.range })).collect()
    };
    json!({
        "measures": found.iter().map(|f| json!({ "measure": f.name, "value": crate::thousandths(f.value), "range": f.range, "ok": f.ok(), "gated": f.gated })).collect::<Vec<_>>(),
        "failed": list(&|f| !f.ok() && f.gated),
        "warned": list(&|f| !f.ok() && !f.gated),
    })
}

/// Small patches of shade standing alone inside the body in a front view under the sheet's
/// light: not a shape anyone drew but a groove or dent where two volumes meet. `(x, y, area)`
/// in pixels. Shade touching the silhouette, or large enough to be a form, is left alone.
pub fn shade_islands(picture: &Image) -> Vec<(usize, usize, usize)> {
    let (w, h) = (picture.width, picture.height);
    let kind = |x: usize, y: usize| {
        let [r, g, b] = picture.get(x, y).map(|v| v as i32);
        let lum = (r * 3 + g * 6 + b) / 10;
        // 0 not body (background and outline), 1 lit, 2 shade
        if r < b + 3 || lum < 95 {
            0
        } else if lum > 172 {
            1
        } else {
            2
        }
    };
    let grid: Vec<u8> = (0..w * h).map(|i| kind(i % w, i / w)).collect();
    let mut seen = vec![false; w * h];
    let mut out = Vec::new();
    for start in 0..w * h {
        if grid[start] != 2 || seen[start] {
            continue;
        }
        let (mut stack, mut cells, mut touches) = (vec![start], Vec::new(), false);
        seen[start] = true;
        while let Some(i) = stack.pop() {
            cells.push(i);
            let (x, y) = (i % w, i / w);
            for (dx, dy) in [(1i32, 0i32), (-1, 0), (0, 1), (0, -1)] {
                let (nx, ny) = (x as i32 + dx, y as i32 + dy);
                if nx >= 0 && ny >= 0 && (nx as usize) < w && (ny as usize) < h {
                    let j = ny as usize * w + nx as usize;
                    if grid[j] == 2 && !seen[j] {
                        seen[j] = true;
                        stack.push(j);
                    }
                }
            }
            if !touches {
                'near: for dy in -3i32..=3 {
                    for dx in -3i32..=3 {
                        let (nx, ny) = (x as i32 + dx, y as i32 + dy);
                        if nx < 0 || ny < 0 || nx as usize >= w || ny as usize >= h || grid[ny as usize * w + nx as usize] == 0 {
                            touches = true;
                            break 'near;
                        }
                    }
                }
            }
        }
        if !touches && (10..500).contains(&cells.len()) {
            let n = cells.len();
            out.push((cells.iter().map(|i| i % w).sum::<usize>() / n, cells.iter().map(|i| i / w).sum::<usize>() / n, n));
        }
    }
    out
}

/// The islands of shade in the front view of a preset, as the sheet draws it at a game's size.
pub fn front_islands(name: &str) -> Vec<(usize, usize, usize)> {
    let (_, preset) = figure::presets().into_iter().find(|p| p.0 == name).expect("a preset");
    let points = figure::resolve(preset, &BTreeMap::new()).expect("a preset");
    let (triangles, _) = Mannequin::new(preset, &points).mesh(0.005);
    let model = mesh_model(&triangles);
    let renderer = Renderer::new(&model);
    let picture = renderer.picture(&look(vec3(-0.34, 0.0, -0.2), vec3(0.34, 1.86, 0.2), 0.0, 300, 820));
    shade_islands(&picture).into_iter().filter(|i| i.1 < 740).collect()
}

/// A mannequin's outline flaws as the reports list them.
pub fn flaws(mannequin: &Mannequin) -> Value {
    mannequin
        .flaws()
        .iter()
        .map(|f| json!({ "outline": f.edge, "place": f.place, "height_m": crate::thousandths(f.height_m), "kind": f.kind, "degrees": f.degrees }))
        .collect::<Vec<_>>()
        .into()
}

/// Every body type, front, side, back and small, all to one scale; and what each measures.
fn body_presets() -> (Image, Vec<Value>) {
    const W: usize = 300;
    const H: usize = 820;
    let all = figure::presets();
    let mut sheet = Image::new(all.len() * (W + 2), 3 * (H + 2) + 190, [196, 199, 210]);
    let mut stats = Vec::new();
    let tallest = all.iter().map(|p| p.1.height).fold(0.0, f32::max);
    let (low, high) = (vec3(-0.34, 0.0, -0.2), vec3(0.34, tallest + 0.03, 0.2));
    for (column, (name, preset)) in all.iter().enumerate() {
        let points = figure::resolve(preset, &BTreeMap::new()).expect("a preset");
        let (triangles, volume) = Mannequin::new(preset, &points).mesh(0.005);
        let mannequin = Mannequin::new(preset, &points);
        let mut stat = measured(name, preset, &points, volume);
        stat["outline_flaws"] = flaws(&mannequin);
        stat["shade_islands"] = json!(front_islands(name).len());
        stat["crotch_over_height"] = json!(crate::thousandths(mannequin.crotch_ratio()));
        stat["proportions"] = proportions(name, &mannequin);
        stats.push(stat);
        let model = mesh_model(&triangles);
        let renderer = Renderer::new(&model);
        let x = column * (W + 2);
        for (row, yaw) in [0.0, 90.0, 180.0].into_iter().enumerate() {
            let mut picture = renderer.picture(&look(low, high, yaw, W, H));
            if row == 0 {
                crate::sheet::label(&mut picture, 10, 10, &name.replace('_', " ").to_uppercase());
            }
            sheet.blit(&picture, x, row * (H + 2));
        }
        // As far off as a game camera: 150 pixels for the tallest.
        let far = renderer.picture(&look(low, high, 0.0, 90, 160));
        sheet.blit(&far, x + (W - 90) / 2, 3 * (H + 2) + 15);
    }
    (sheet, stats)
}

/// The bare left foot of the standard body: inner side, front three-quarter, outer side.
fn foot_closeup() -> Image {
    const W: usize = 360;
    const H: usize = 360;
    let (_, preset) = figure::presets().into_iter().find(|p| p.0 == "standard").expect("the standard preset");
    let points = figure::resolve(preset, &BTreeMap::new()).expect("a preset");
    let (triangles, _) = Mannequin::new(preset, &points).mesh(0.0025);
    let model = mesh_model(&triangles);
    let renderer = Renderer::new(&model);
    let mut sheet = Image::new(3 * (W + 2), H, [196, 199, 210]);
    for (i, (yaw, text)) in [(270.0, "INNER SIDE"), (315.0, "THREE QUARTER"), (90.0, "OUTER SIDE")].into_iter().enumerate() {
        let mut picture = renderer.picture(&look(vec3(-0.17, 0.0, -0.17), vec3(0.0, 0.2, 0.17), yaw, W, H));
        crate::sheet::label(&mut picture, 10, 10, text);
        sheet.blit(&picture, i * (W + 2), 0);
    }
    sheet
}

/// The standard body's hips and chest at a large crop under the toon shading: front, three-quarter
/// and side, hips on the top row and chest below.
fn torso_closeups() -> Image {
    const W: usize = 420;
    const H: usize = 420;
    let (_, preset) = figure::presets().into_iter().find(|p| p.0 == "standard").expect("the standard preset");
    let points = figure::resolve(preset, &BTreeMap::new()).expect("a preset");
    let (triangles, _) = Mannequin::new(preset, &points).mesh(0.003);
    let model = mesh_model(&triangles);
    let renderer = Renderer::new(&model);
    let mut sheet = Image::new(3 * (W + 2), 3 * (H + 2), [196, 199, 210]);
    for (row, (low, high, text)) in [(0.62, 1.12, "HIPS"), (1.0, 1.42, "CHEST"), (0.68, 0.98, "CROTCH")].into_iter().enumerate() {
        for (i, yaw) in [0.0, 40.0, 90.0].into_iter().enumerate() {
            let centre = (low + high) / 2.0;
            let half = (high - low) / 2.0;
            let mut picture = renderer.picture(&look(vec3(-half, centre - half, -half), vec3(half, centre + half, half), yaw, W, H));
            crate::sheet::label(&mut picture, 10, 10, &format!("{text} {yaw:.0}"));
            sheet.blit(&picture, i * (W + 2), row * (H + 2));
        }
    }
    sheet
}

/// The test limb's skin, old and new: front, outer side, and sections down it.
fn thigh_profile() -> Result<Image, String> {
    const W: usize = 440;
    const H: usize = 700;
    let band = demo_band("")?.first();
    let mut sheet = Image::new(4 * (W + 2), H, [255; 3]);
    for (column, (straight, name)) in [(true, "OLD ROUND"), (false, "NEW OVAL")].into_iter().enumerate() {
        let (surface, _) = body::test_limb(&band, straight);
        let mut model = scene();
        for material in &mut model.materials {
            material.outline_width = material.outline_width.min(0.0035);
        }
        skin(&mut model, &surface, |_, m, _| m.contains("SKIN").then_some(CLAY));
        let renderer = Renderer::new(&model);
        for (i, (yaw, text)) in [(0.0, "FRONT"), (90.0, "OUTER SIDE")].into_iter().enumerate() {
            let mut picture = renderer.picture(&look(vec3(-0.11, -0.2, -0.11), vec3(0.11, 0.2, 0.11), yaw, W, H));
            crate::sheet::label(&mut picture, 10, 10, &format!("{name} {text}"));
            sheet.blit(&picture, (column * 2 + i) * (W + 2), 0);
        }
    }
    // Sections: old in grey, new in dark, front up and outer right.
    let mut sections = Image::new(sheet.width, 300, [236, 237, 241]);
    let (_, old) = body::test_limb(&band, true);
    let (_, new) = body::test_limb(&band, false);
    let Shape::Capsule { from, to, .. } = new[0].shape else { return Ok(sheet) };
    let length = from.distance(to);
    for (i, (t, text)) in [(0.0, "ROOT"), (0.27, "FULLEST"), (0.55, "MIDDLE"), (0.86, "ABOVE KNEE")].into_iter().enumerate() {
        let centre = (i as f32 * (W as f32 + 2.0) + 220.0, 165.0);
        for (placed, color) in [(&old[0], [165, 168, 180]), (&new[0], [60, 50, 70])] {
            let r = [0.0, 180.0, 270.0, 90.0f32].map(|a| placed.radius_at(t * length, a.to_radians()));
            section_plot(&mut sections, centre, 1.3, r, 2.0, color);
        }
        crate::sheet::label(&mut sections, i * (W + 2) + 10, 10, &format!("{text} FRONT UP"));
    }
    let mut out = Image::new(sheet.width, H + 302, [255; 3]);
    out.blit(&sheet, 0, 0);
    out.blit(&sections, 0, H + 2);
    Ok(out)
}

/// Volume inside a surface's first piece, a tube about the Y axis. The flux of `(x, 0, z) / 2`
/// through its triangles; none passes the flat open ends, wherever their rims go.
pub fn enclosed(surface: &Surface) -> f64 {
    let piece = &surface.pieces[0];
    let b = &surface.buffers[piece.buffer];
    piece
        .indices
        .chunks(3)
        .map(|t| {
            let [p, q, r] = [0, 1, 2].map(|k| b.positions[t[k] as usize].as_dvec3());
            let mut centre = (p + q + r) / 3.0;
            centre.y = 0.0;
            centre.dot((q - p).cross(r - p)) / 4.0
        })
        .sum()
}

/// The sheets made from code alone, and the figures behind them.
pub fn mannequins(out: &Path) -> Result<(Vec<PathBuf>, Value), String> {
    std::fs::create_dir_all(out).map_err(|e| format!("{}: {e}", out.display()))?;
    let mut written = Vec::new();
    let mut save = |name: &str, image: Image| -> Result<(), String> {
        let path = out.join(name);
        std::fs::write(&path, image.png()?).map_err(|e| format!("{}: {e}", path.display()))?;
        written.push(path);
        Ok(())
    };
    if std::env::var("TAMETSUME_ONLY").is_ok_and(|v| v == "torso") {
        save("torso.png", torso_closeups())?;
        save("feet.png", foot_closeup())?;
        return Ok((written, json!({})));
    }
    save("volume_points.png", volume_points())?;
    let (presets, stats) = body_presets();
    save("body_presets.png", presets)?;
    save("thigh_profile.png", thigh_profile()?)?;
    save("feet.png", foot_closeup())?;
    save("torso.png", torso_closeups())?;
    // Row A the physics alone, row B its swell drawn larger.
    let row = |name: &str, times: f32| {
        let cases: Vec<(String, String)> = [(0.3, "03"), (0.7, "07"), (1.0, "10")]
            .iter()
            .map(|(f, text)| (format!("{name} FIRM {text}"), format!("firmness = {f:.1}\nexaggerate = {times:.1}\n")))
            .collect();
        band_columns(&cases)
    };
    let (a, b) = (row("A", 1.0)?, row("B", EXAGGERATED)?);
    let mut both = Image::new(a.width, a.height + 24 + b.height, [60, 50, 70]);
    both.blit(&a, 0, 0);
    both.blit(&b, 0, a.height + 24);
    save("band_compare.png", both)?;
    let mut bands = Vec::new();
    for firmness in [0.3, 0.7, 1.0] {
        let settings = demo_band(&format!("firmness = {firmness:.1}\n"))?;
        let (rest, pressed) = body::pressed_limb(&settings)?;
        let (_, volumes) = body::test_limb(&settings.first(), false);
        let solved = body::solved(&settings, &volumes[0], &settings.first()).ok_or("no solve")?;
        let change = enclosed(&pressed) - enclosed(&rest);
        bands.push(json!({
            "firmness": firmness,
            "peak_mm": crate::thousandths(solved.peak_mm),
            "displaced_cm3": crate::thousandths(solved.displaced_mm3 / 1000.0),
            "volume_error_solve": solved.volume_error,
            "volume_error_mesh": change.abs() / (solved.displaced_mm3 as f64 * 1e-9),
        }));
    }
    Ok((written, json!({ "presets": stats, "bands": bands })))
}
