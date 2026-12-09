//! The hair of a `[base]` avatar as separate strands, so single locks can be left out.
//!
//! VRoid Studio merges all hair into one primitive. Its locks still swing on their own bone
//! chains (`J_Sec_Hair1_03`, `J_Sec_Hair2_03`, ... or `HairJoint-...`), so a triangle belongs
//! to the chain its corners are weighted to. What hangs from the head bone alone (the cap over
//! the skull) is split into its connected pieces. A hair mesh of several primitives is split
//! the same way, primitive after primitive.

use crate::base::{indices, indices_of, int, parents, primitives, remove_empty_meshes, triples};
use crate::glb::Glb;
use crate::mesh::{Alpha, Image, Material, Mesh, Model, Part, Primitive, Surface};
use crate::render::{Renderer, View};
use glam::{Vec2, Vec3, vec2, vec3};
use serde_json::{Value, json};
use std::collections::HashMap;

pub struct Strand {
    pub mesh: usize,
    /// The primitive's place in its mesh.
    pub primitive: usize,
    /// Triangle numbers within that primitive.
    pub triangles: Vec<usize>,
    /// The top bone of the chain the strand swings on, if any.
    pub bone: Option<String>,
    /// Middle of its corners, metres in the file.
    pub centre: Vec3,
    /// How far each of its corners lies along it, root 0 to tip 1, by vertex number.
    pub along: HashMap<usize, f32>,
}

fn hair_joint(name: &str) -> bool {
    name.starts_with("J_Sec_Hair") || name.starts_with("HairJoint")
}

/// The mesh that holds nothing but hair, the largest if there are several. The body mesh can
/// carry hair-coloured pieces too; those are not the hair.
pub fn hair_mesh(glb: &Glb) -> Option<usize> {
    let prims = primitives(glb);
    let size = |m: usize| prims.iter().filter(|p| p.mesh == m).map(|p| glb.count(p.indices)).sum::<usize>();
    prims.iter().map(|p| p.mesh).filter(|&m| prims.iter().all(|p| p.mesh != m || p.hair())).max_by_key(|&m| size(m))
}

struct Union(Vec<usize>);

impl Union {
    fn find(&mut self, i: usize) -> usize {
        let mut r = i;
        while self.0[r] != r {
            r = self.0[r];
        }
        let mut i = i;
        while self.0[i] != r {
            let next = self.0[i];
            self.0[i] = r;
            i = next;
        }
        r
    }
    fn join(&mut self, a: usize, b: usize) {
        let (a, b) = (self.find(a), self.find(b));
        if a != b {
            self.0[b] = a;
        }
    }
}

/// Every strand of the hair, numbered as `drop_hair` counts them.
pub fn strands(glb: &Glb) -> Vec<Strand> {
    let Some(mesh) = hair_mesh(glb) else { return Vec::new() };
    let parents = parents(glb);
    let name = |i: usize| glb.json["nodes"][i]["name"].as_str().unwrap_or("").to_string();
    let chain_root = |node: usize| {
        let mut n = node;
        while let Some(p) = parents[n] {
            if !hair_joint(&name(p)) {
                break;
            }
            n = p;
        }
        n
    };
    let holder = glb.list("nodes").iter().position(|n| n["mesh"].as_u64() == Some(mesh as u64));
    let joints: Vec<usize> =
        holder.and_then(|n| glb.json["nodes"][n]["skin"].as_u64()).map_or(Vec::new(), |s| indices_of(&glb.json["skins"][s as usize]["joints"]));
    let bones = crate::base::worlds(glb);
    let mut out = Vec::new();
    for prim in primitives(glb).into_iter().filter(|p| p.mesh == mesh) {
        let positions = triples(&glb.numbers(prim.position));
        let triangles: Vec<[usize; 3]> = indices(glb, prim.indices).chunks(3).map(|t| [t[0], t[1], t[2]]).collect();
        let attributes = &glb.json["meshes"][mesh]["primitives"][prim.number]["attributes"];
        // The chain each corner swings on.
        let chain: Vec<Option<usize>> = match (attributes["JOINTS_0"].as_u64(), attributes["WEIGHTS_0"].as_u64()) {
            (Some(j), Some(w)) if !joints.is_empty() => {
                let scale = match glb.json["accessors"][w as usize]["componentType"].as_u64() {
                    Some(5121) => 1.0 / 255.0,
                    Some(5123) => 1.0 / 65535.0,
                    _ => 1.0,
                };
                let (j, w) = (glb.numbers(j as usize), glb.numbers(w as usize));
                (0..positions.len())
                    .map(|v| {
                        (0..4)
                            .filter_map(|k| {
                                let node = *joints.get(j[v * 4 + k] as usize)?;
                                let weight = w[v * 4 + k] * scale;
                                (weight >= 0.25 && hair_joint(&name(node))).then_some((weight, node))
                            })
                            .max_by(|a, b| a.0.total_cmp(&b.0))
                            .map(|(_, node)| chain_root(node))
                    })
                    .collect()
            }
            _ => vec![None; positions.len()],
        };
        // Each triangle to the chain most of its corners are on.
        let of: Vec<Option<usize>> = triangles
            .iter()
            .map(|t| {
                let mut count: Vec<(usize, usize)> = Vec::new();
                for c in t.iter().filter_map(|&v| chain[v]) {
                    match count.iter_mut().find(|e| e.0 == c) {
                        Some(e) => e.1 += 1,
                        None => count.push((c, 1)),
                    }
                }
                count.iter().max_by_key(|e| e.1).map(|e| e.0)
            })
            .collect();
        // What swings on no chain: its connected pieces, corners at the same place joined.
        let key = |p: Vec3| [p.x, p.y, p.z].map(|v| (v * 1e5).round() as i64);
        let mut first_at: HashMap<[i64; 3], usize> = HashMap::new();
        let mut union = Union((0..positions.len()).collect());
        for (t, owner) in triangles.iter().zip(&of) {
            if owner.is_some() {
                continue;
            }
            for &v in t {
                let at = *first_at.entry(key(positions[v])).or_insert(v);
                union.join(at, v);
            }
            union.join(t[0], t[1]);
            union.join(t[0], t[2]);
        }
        let mut groups: Vec<((bool, usize), Vec<usize>)> = Vec::new();
        for (k, (t, owner)) in triangles.iter().zip(&of).enumerate() {
            let id = match owner {
                Some(c) => (true, *c),
                None => (false, union.find(t[0])),
            };
            match groups.iter_mut().find(|g| g.0 == id) {
                Some(g) => g.1.push(k),
                None => groups.push((id, vec![k])),
            }
        }
        for ((chained, id), list) in groups {
            let corners: Vec<usize> = list.iter().flat_map(|&k| triangles[k]).collect();
            let centre = corners.iter().map(|&v| positions[v]).sum::<Vec3>() / corners.len().max(1) as f32;
            // Root to tip: distance from the top bone of its chain, over this strand's own span.
            // (Not from the head bone, which sits at the neck: a fringe hangs toward it.)
            let from = if chained { bones[id] } else { centre };
            let distance: Vec<(usize, f32)> = corners.iter().map(|&v| (v, positions[v].distance(from))).collect();
            let (low, high) = distance.iter().fold((f32::MAX, f32::MIN), |(l, h), d| (l.min(d.1), h.max(d.1)));
            let along = distance
                .iter()
                .map(|&(v, d)| (v, if chained && high > low + 1e-4 { (d - low) / (high - low) } else { 0.0 }))
                .collect();
            out.push(Strand {
                mesh,
                primitive: prim.number,
                triangles: list,
                bone: chained.then(|| name(id)),
                centre,
                along,
            });
        }
    }
    out
}

/// Leave the numbered strands out of the hair.
pub fn drop(glb: &mut Glb, list: &[usize]) -> Result<(), String> {
    let all = strands(glb);
    if all.is_empty() {
        return Err("`base.drop_hair`: there is no hair mesh to drop from".into());
    }
    if let Some(k) = list.iter().find(|&&k| k >= all.len()) {
        return Err(format!(
            "`base.drop_hair`: no strand {k}; the hair has {} (numbered on the sheet and in the report's `hair_strands`)",
            all.len()
        ));
    }
    let mesh = all[0].mesh;
    let count = glb.json["meshes"][mesh]["primitives"].as_array().map_or(0, Vec::len);
    let mut emptied = Vec::new();
    for number in 0..count {
        let gone: Vec<usize> =
            list.iter().filter(|&&k| all[k].primitive == number).flat_map(|&k| all[k].triangles.clone()).collect();
        if gone.is_empty() {
            continue;
        }
        let accessor = int(&glb.json["meshes"][mesh]["primitives"][number]["indices"]);
        let kept: Vec<u32> = indices(glb, accessor)
            .chunks(3)
            .enumerate()
            .filter(|(k, _)| !gone.contains(k))
            .flat_map(|(_, t)| t.iter().map(|&i| i as u32).collect::<Vec<_>>())
            .collect();
        if kept.is_empty() {
            emptied.push(number);
            continue;
        }
        let bytes: Vec<u8> = kept.iter().flat_map(|v| v.to_le_bytes()).collect();
        let view = glb.add_view(bytes, Some(&json!({ "target": 34963 })));
        let new = glb.push("accessors", json!({ "bufferView": view, "componentType": 5125, "count": kept.len(), "type": "SCALAR" }));
        glb.json["meshes"][mesh]["primitives"][number]["indices"] = new.into();
    }
    if let Some(list) = glb.json["meshes"][mesh]["primitives"].as_array_mut() {
        let mut k = 0;
        list.retain(|_| {
            k += 1;
            !emptied.contains(&(k - 1))
        });
    }
    remove_empty_meshes(glb);
    Ok(())
}

/// The number of strand `k` of `glb`, as `drop_hair` counts: `numbers` holds the numbers the
/// strands left after dropping had before.
fn number(numbers: &[usize], k: usize) -> usize {
    numbers.get(k).copied().unwrap_or(k)
}

/// The strands for the report: number, the bone chain, size and place.
pub fn report(glb: &Glb, numbers: &[usize]) -> Value {
    let round = |v: f32| (v as f64 * 1000.0).round() / 1000.0 + 0.0;
    strands(glb)
        .iter()
        .enumerate()
        .map(|(k, s)| {
            json!({ "n": number(numbers, k), "bone": s.bone, "triangles": s.triangles.len(), "centre_m": [round(s.centre.x), round(s.centre.y), round(s.centre.z)] })
        })
        .collect()
}

/// Distinct colours for neighbouring numbers.
const PALETTE: [[u8; 3]; 12] = [
    [230, 80, 70],
    [70, 150, 230],
    [90, 190, 90],
    [235, 175, 50],
    [170, 90, 210],
    [60, 195, 190],
    [240, 120, 180],
    [150, 120, 70],
    [120, 130, 240],
    [200, 210, 70],
    [240, 140, 90],
    [100, 100, 110],
];

/// The hair drawn strand by strand in flat colours, from the front, from above and from the
/// back, each strand labelled with its number. `model` is `base::model` of the same file.
pub fn picture(model: &Model, glb: &Glb, numbers: &[usize], cell: (usize, usize)) -> Image {
    let all = strands(glb);
    let prims = primitives(glb);
    let flat = Surface { toon: Some((1.0, 10.0)), ..Surface::default() };
    let plain = |lit: usize| Material {
        name: "strand",
        lit,
        shade: lit,
        // No outline: an avatar's hair faces may wind either way, and a hull turned toward
        // the camera would cover the strand in black.
        outline_color: [40, 40, 48],
        outline_width: 0.0,
        double_sided: true,
        outline_mask: None,
        surface: Surface { alpha: Alpha::Opaque, ..flat },
    };
    let mut textures: Vec<(&'static str, Image)> = vec![("grey", Image::new(4, 4, [214, 210, 206]))];
    let mut materials = vec![Material { outline_width: 0.0, ..plain(0) }];
    let mut primitives_out = Vec::new();
    for (p, glb_prim) in model.primitives.iter().zip(&prims) {
        let mine: Vec<(usize, &Strand)> = all
            .iter()
            .enumerate()
            .filter(|(_, s)| s.mesh == glb_prim.mesh && s.primitive == glb_prim.number)
            .map(|(k, s)| (number(numbers, k), s))
            .collect();
        if mine.is_empty() || p.part != Part::Hair {
            primitives_out.push(Primitive { part: Part::Face, group: "body", mesh: p.mesh.clone(), material: 0 });
            continue;
        }
        for (number, strand) in mine {
            let mut mesh = Mesh::default();
            for &t in &strand.triangles {
                let corners: Vec<u32> = (0..3)
                    .map(|k| {
                        let v = p.mesh.indices[t * 3 + k] as usize;
                        let at = mesh.push(p.mesh.positions[v], vec2(number as f32 + 0.5, 0.5), p.mesh.outline[v]);
                        mesh.normals[at as usize] = p.mesh.normals[v];
                        at
                    })
                    .collect();
                mesh.indices.extend(corners);
            }
            textures.push(("strand", Image::new(4, 4, PALETTE[number % PALETTE.len()])));
            materials.push(plain(textures.len() - 1));
            primitives_out.push(Primitive { part: Part::Hair, group: "strand", mesh, material: materials.len() - 1 });
        }
    }
    let drawn = Model { primitives: primitives_out, expressions: Vec::new(), materials, textures, toony: 0.9, shift: 0.0, scale: model.scale };
    let renderer = Renderer::new(&drawn);
    let mut out = Image::new(3 * cell.0 + 8, cell.1, [20, 20, 24]);
    for (column, (yaw, pitch, title)) in [(0.0, 0.0, "HAIR FRONT"), (0.0, 55.0, "HAIR ABOVE"), (180.0, 0.0, "HAIR BACK")].into_iter().enumerate() {
        let view = View { yaw, pitch, target: vec3(0.0, 0.45, 0.0), half: 1.05, ..View::face(yaw, cell.0, cell.1) };
        let frame = renderer.draw(&view, |_| true, true);
        let mut image = frame.image;
        let mut sums: HashMap<usize, (Vec2, usize)> = HashMap::new();
        for (i, px) in frame.pixels.iter().enumerate() {
            if px.group == "strand" {
                let e = sums.entry(px.uv.x.floor().max(0.0) as usize).or_insert((Vec2::ZERO, 0));
                e.0 += vec2((i % cell.0) as f32, (i / cell.0) as f32);
                e.1 += 1;
            }
        }
        for (number, (sum, count)) in sums {
            if count < 20 {
                continue;
            }
            let at = sum / count as f32;
            let text = number.to_string();
            let (w, h) = (text.len() * 12 + 4, 18);
            let (x, y) = ((at.x as usize).saturating_sub(w / 2), (at.y as usize).saturating_sub(h / 2));
            for dy in 0..h {
                for dx in 0..w {
                    if x + dx < image.width && y + dy < image.height {
                        image.put(x + dx, y + dy, [250, 250, 250]);
                    }
                }
            }
            crate::sheet::label(&mut image, x + 3, y + 2, &text);
        }
        crate::sheet::label(&mut image, 10, 10, title);
        out.blit(&image, column * (cell.0 + 4), 0);
    }
    out
}
