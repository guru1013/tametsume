//! Review sheets for the body of a `[base]` avatar, drawn as a mannequin: no hair, no face
//! paint, no textures of the avatar's own.
//!
//! `body_layers.png`        skeleton, volumes, surface and checker; at rest and bent.
//! `surface_continuity.png` one upper arm alone, checker and hard two-tone.
//! `body_regions.png`       the same limbs with less and more volume.
//! `band_profile.png`       a band on a limb made in code, never on the avatar.

use crate::body::{self, Body, Placed, Pose, Rig, Shape, Surface};
use crate::bodycheck;
use crate::glb::Glb;
use crate::mesh::{Image, Material, Mesh, Model, Part, Primitive, Surface as Paint};
use crate::registry::Character;
use crate::render::{Renderer, View};
use glam::{Vec2, Vec3, vec3};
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
fn look(low: Vec3, high: Vec3, yaw: f32, width: usize, height: usize) -> View {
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
    let fitted = body::fit(&plain.rig, &plain.surface);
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
    save("band_profile.png", band_sheet()?)?;
    save("band_exaggerate.png", exaggeration_sheet()?)?;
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

/// Separate patches of shade on the skin, as the toon step draws it. One is the aim: the shade
/// side of the limb, joined by the line under the lip.
pub fn shade_patches(surface: &Surface, view: &View) -> usize {
    let model = limb_model(surface, false);
    // Skin only, so the strap does not cover the line under the lip.
    let only_skin = |p: &Primitive| p.material == CLAY;
    let frame = Renderer::new(&model).draw(view, only_skin, false);
    let (w, h) = (view.width, view.height);
    let mut dark: Vec<bool> = frame.pixels.iter().map(|p| p.part.is_some() && p.lit < 0.5).collect();
    let mut patches = 0;
    for start in 0..w * h {
        if !dark[start] {
            continue;
        }
        dark[start] = false;
        let (mut queue, mut size) = (vec![start], 0);
        while let Some(i) = queue.pop() {
            size += 1;
            let (x, y) = ((i % w) as isize, (i / w) as isize);
            for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (-1, -1), (1, -1), (-1, 1)] {
                let (nx, ny) = (x + dx, y + dy);
                if nx >= 0 && ny >= 0 && (nx as usize) < w && (ny as usize) < h {
                    let n = ny as usize * w + nx as usize;
                    if dark[n] {
                        dark[n] = false;
                        queue.push(n);
                    }
                }
            }
        }
        patches += usize::from(size > 6);
    }
    patches
}

/// The view of the test limb round the band, from `yaw`.
pub fn band_view(yaw: f32, width: usize, height: usize) -> View {
    let reach = vec3(0.085, 0.07, 0.085);
    let centre = vec3(0.0, 0.0, 0.0);
    look(centre - reach, centre + reach, yaw, width, height)
}

/// The silhouette drawn: the limb's own outline, resting in grey and pressed in dark, bare
/// side up and stretched sideways three times so that a dip would show.
fn plot(body: &Body, width: usize, height: usize) -> Result<Image, String> {
    let (rest, pressed) = body::pressed_limb(body)?;
    let mut image = Image::new(width, height, [236, 237, 241]);
    // The side of the limb at +X: one column of the skin.
    let outline = |surface: &Surface| -> Vec<(f32, f32)> {
        let mut points: Vec<(f32, f32, f32)> = rest.buffers[0]
            .positions
            .iter()
            .zip(&surface.buffers[0].positions)
            .filter(|(r, _)| r.z.abs() < 1e-4 && r.x > 0.0)
            .map(|(r, p)| (r.y, p.x, p.y))
            .collect();
        points.sort_by(|a, b| a.0.total_cmp(&b.0));
        points.iter().map(|p| (p.1, p.2)).collect()
    };
    // Pixels per metre upward, about the band.
    let scale = height as f32 / 0.17;
    let pixel = |radius: f32, up: f32| (width as f32 * 0.5 + (radius - 0.0695) * scale * 3.0, height as f32 * 0.58 - up * scale);
    for (line, color) in [(outline(&rest), [170, 172, 182]), (outline(&pressed), [60, 50, 70])] {
        for pair in line.windows(2) {
            let (a, b) = (pixel(pair[0].0, pair[0].1), pixel(pair[1].0, pair[1].1));
            let steps = ((a.0 - b.0).abs().max((a.1 - b.1).abs()) as usize + 1) * 2;
            for i in 0..=steps {
                let k = i as f32 / steps as f32;
                let (x, y) = (a.0 + (b.0 - a.0) * k, a.1 + (b.1 - a.1) * k);
                if x >= 1.0 && y >= 1.0 && (x as usize) < width - 2 && (y as usize) < height - 2 {
                    for (dx, dy) in [(0, 0), (1, 0), (0, 1)] {
                        image.put(x as usize + dx, y as usize + dy, color);
                    }
                }
            }
        }
    }
    crate::sheet::label(&mut image, 10, 10, "SILHOUETTE WIDE 3");
    Ok(image)
}

/// A band on the limb made in code at the default depth, loose to taut: close, turned, on a
/// checker, its outline, and small.
pub fn band_sheet() -> Result<Image, String> {
    const W: usize = 440;
    const H: usize = 440;
    let cases = [("FIRM 03", "firmness = 0.3\n"), ("FIRM 07", "firmness = 0.7\n"), ("FIRM 10", "firmness = 1.0\n")];
    let mut cells = Vec::new();
    let mut plots = Vec::new();
    let mut surfaces = Vec::new();
    for (name, settings) in cases {
        let settings = demo_band(settings)?;
        let (_, pressed) = body::pressed_limb(&settings)?;
        plots.push(plot(&settings, W, H)?);
        surfaces.push((name, pressed));
    }
    for (yaw, view_name, checker) in [(0.0, "FRONT", false), (-60.0, "TURNED", false), (0.0, "CHECKER", true)] {
        for (name, surface) in &surfaces {
            cells.push((limb_model(surface, checker), band_view(yaw, W, H), format!("{name} {view_name}")));
        }
    }
    let close = grid(3, W, H, cells);
    // Outlines, then the whole limb as small as a game shows it.
    let mut sheet = Image::new(close.width, close.height + (H + 2) * 2, [255; 3]);
    sheet.blit(&close, 0, 0);
    for (i, picture) in plots.iter().enumerate() {
        sheet.blit(picture, i * (W + 2), close.height);
    }
    for (i, (name, surface)) in surfaces.iter().enumerate() {
        let model = limb_model(surface, false);
        let renderer = Renderer::new(&model);
        let mut cell = Image::new(W, H, [196, 199, 210]);
        let mut x = 40;
        for height in [240, 130, 70] {
            let view = look(vec3(-0.09, -0.165, -0.09), vec3(0.09, 0.165, 0.09), 0.0, height * 3 / 5, height);
            cell.blit(&renderer.picture(&view), x, 110);
            x += height * 3 / 5 + 30;
        }
        crate::sheet::label(&mut cell, 10, 10, &format!("{name} SMALL"));
        sheet.blit(&cell, i * (W + 2), close.height + H + 2);
    }
    Ok(sheet)
}

/// How far to exaggerate: firmness 0.7 at 1, 1.5 and 2; front, turned, as small as a game shows
/// it, and that 130 pixel picture again with its pixels doubled.
pub fn exaggeration_sheet() -> Result<Image, String> {
    const W: usize = 440;
    const H: usize = 440;
    let mut models = Vec::new();
    for (name, value) in [("TIMES 10", 1.0), ("TIMES 15", 1.5), ("TIMES 20", 2.0)] {
        let (_, pressed) = body::pressed_limb(&demo_band(&format!("firmness = 0.7\nexaggerate = {value:.1}\n"))?)?;
        models.push((name, limb_model(&pressed, false)));
    }
    let mut sheet = Image::new(models.len() * (W + 2), 4 * (H + 2), [255; 3]);
    for (column, (name, model)) in models.iter().enumerate() {
        let renderer = Renderer::new(model);
        let x = column * (W + 2);
        let whole = |height: usize| look(vec3(-0.09, -0.165, -0.09), vec3(0.09, 0.165, 0.09), 0.0, height * 3 / 5, height);
        for (row, (yaw, text)) in [(0.0, "FRONT"), (-60.0, "TURNED")].into_iter().enumerate() {
            let mut picture = renderer.picture(&band_view(yaw, W, H));
            crate::sheet::label(&mut picture, 10, 10, &format!("{name} {text}"));
            sheet.blit(&picture, x, row * (H + 2));
        }
        let mut small = Image::new(W, H, [196, 199, 210]);
        let mut at = 40;
        for height in [240, 130, 70] {
            small.blit(&renderer.picture(&whole(height)), at, 110);
            at += height * 3 / 5 + 30;
        }
        crate::sheet::label(&mut small, 10, 10, &format!("{name} SMALL"));
        sheet.blit(&small, x, 2 * (H + 2));
        let game = renderer.picture(&whole(130));
        let mut doubled = Image::new(W, H, [196, 199, 210]);
        for y in 0..game.height * 2 {
            for dx in 0..game.width * 2 {
                doubled.put(140 + dx, 90 + y, game.get(dx / 2, y / 2));
            }
        }
        crate::sheet::label(&mut doubled, 10, 10, &format!("{name} 130 DOUBLED"));
        sheet.blit(&doubled, x, 3 * (H + 2));
    }
    Ok(sheet)
}
