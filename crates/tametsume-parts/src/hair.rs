//! The `hair` harness: anime hair from a small table. A cap over the scalp, sheets of hair
//! cut into locks, tails and plaits, springs described for the engine, and checks that read
//! the finished mesh.

mod check;
mod geo;
mod ring;
pub mod sim;
mod spring;
mod spec;
mod styles;
#[cfg(test)]
mod tests;

use crate::{BONES, Part, Piece, Wearer};
use geo::{Head, Section, Surface};
use glam::{Vec3, vec3};
use serde_json::{Value, json};
use tametsume_character::curve::smooth;

pub const GUIDE: &str = "\
`hair`: anime hair. Table `[hair]`; `preset` is one of bob, long_straight, ponytail,
twin_tails, short_male, hime_cut, spiky, braid, and anything else set is laid over it.
Lengths are head heights below the crown: 0.5 the top of the eyes, 1 the chin.

[hair]            color, shade, tie_color (\"#rrggbb\"); volume 0..1 (all hair off the head);
                  ring 0..1 (the angel ring, one highlight band round the head; 0 none);
                  triangle_budget 2000..40000
[hair.bangs]      style none|blunt|parted|swept; length 0.15..1.2; cover 0.1..1; volume 0..1; clumps 3..10;
                  curl -1..1 (+ turns in); tip pointed|sharp|round|blunt; part -1..1;
                  stiffness 0..4; drag 0..1; gravity 0..2 (spring bones of each lock)
[hair.sides]      locks before the ears: length 0..2.6 (below 0.2 none); volume 0..1;
                  clumps 1..5; curl -1..1; tip; stiffness 0..4; drag 0..1; gravity 0..2
[hair.back]       style hang|gathered (gathered needs tails); length 0.5..3.0; volume 0..1;
                  clumps 3..12; curl -1..1; tip; flare 0..1; stiffness; drag
[hair.tails]      count 0..2 (2 needs angle >= 40); braid true|false; height 0..1 (nape to
                  top); angle 0..120 (from the back to the sides); length 0.3..3.5 (tie to
                  tip); volume 0..1; clumps 3..9; curl -1..1; tip; stiffness; drag
[hair.spikes]     count 0..48; length 0.1..0.8; droop 0..1
[hair.ahoge]      length 0..0.6 (0 none); curl -1..1

The mannequin has no face. The checks put one on it: eyes 0.42 of the head height above the
chin, 0.16 head heights either side of the middle, 0.17 wide and 0.13 tall; nose and mouth
below them. The hairline is a fixed curve from the forehead round to the nape.

Issues (all errors unless marked):
  in_head           hair goes into the skull or face: less curl, more volume, or shorter locks
  in_body           hair passes through neck, shoulders or back: less curl or flare, shorter
  eyes_covered      more than a quarter of an eye is hidden from the front: shorten
                    bangs.length, or use parted bangs
  face_covered      hair over the nose, mouth or cheeks: shorten bangs, less curl on the sides
  scalp_shows       bare scalp above the hairline: the cap or a section is missing or torn
  detached          a clump is joined to nothing that is joined to the head
  back_gap          slits in the hanging back hair seen from behind: more back.volume
  sawtooth          (error) bangs or back hem end in many small teeth of one size: use 5 to 9 clumps of different lengths, or 3 to 6 big locks at the back
  hugs_skull        (warning) the hair lies on the skull like a wig: raise volume (outline wider than the skull by 1.2, crown rise 0.04)
  shoulder_shelf    (warning) hair lies flat at shoulder height instead of hanging: less flare, swell or lean
  bangs_short       the fringe stops above where bangs.length asks: the forehead shows bare
  hair_in_body      swinging hair goes into the head, neck, shoulders or chest (spring simulation, head turn)
  locks_cross       two locks pass through each other while swinging
  spring_unstable   the springs do not settle or a joint stretches away
  hair_stiff        (warning) hanging hair hardly moves in a head turn
  smooth_helmet     (warning) hardly any lock shapes in the outline at game size: pointed
                    tips, fewer and deeper clumps, bangs, tails or spikes
  too_many_triangles  over triangle_budget: fewer clumps, spikes or shorter hair
  rigid_hang        (warning) hair hanging below the jaw that no spring moves
  bad_spring        a spring chain is too short, inside the body, or bound to no vertex

`<name>.part.json` holds `springs`: chains (joints in model space at rest, stiffness, drag,
hit radius), the vertices that follow them, and head, neck and chest colliders.
";

pub fn build(spec: &toml::Table, wearer: &Wearer) -> Result<Part, String> {
    let spec = spec::Spec::parse(spec)?;
    let mut head = Head::new(wearer);
    head.puff = 0.015 + 0.045 * spec.num("volume");
    let mut hair = styles::Hair { head, spec: &spec, sections: Vec::new(), chains: Vec::new() };
    hair.cap();
    hair.bangs();
    hair.sides();
    hair.back();
    hair.tails();
    hair.spikes();
    hair.ahoge();

    let head = hair.head;
    // The mannequin's distance is not Euclidean, so a lock cleared at its middle can still
    // have an edge in a shoulder, and a flat face can cut across a bend of the body. Below
    // the jaw every vertex is cleared by itself, and then any triangle whose middle or edge
    // sinks pushes its corners out.
    for section in &mut hair.sections {
        // Back hair slides behind the shoulders, side locks before them, tails out and back.
        let (across, front) = match section.name {
            "sides" => (0.15, 1.0),
            "back" => (0.15, -1.0),
            _ => (0.6, -0.6),
        };
        // Tails hang round the skull as well as the shoulders.
        let all = section.name == "tails";
        for surface in [&mut section.lit, &mut section.shade, &mut section.light] {
            for p in &mut surface.positions {
                if p.y < -0.5 || all {
                    *p = head.clear(*p, 0.03, vec3(p.x.signum() * across, 0.0, front).normalize());
                }
            }
            for _ in 0..4 {
                let mut push = vec![Vec3::ZERO; surface.positions.len()];
                for t in surface.indices.chunks(3) {
                    let [a, b, c] = [0, 1, 2].map(|k| surface.positions[t[k] as usize]);
                    if !all && section.name != "back" {
                        continue;
                    }
                    for q in [(a + b) / 2.0, (b + c) / 2.0, (c + a) / 2.0, (a + b + c) / 3.0] {
                        let d = head.distance(q);
                        if d < 0.02 {
                            let out = head.out(q) * ((0.02 - d) * 1.4);
                            for &i in t {
                                let slot = &mut push[i as usize];
                                if out.length() > slot.length() {
                                    *slot = out;
                                }
                            }
                        }
                    }
                }
                for (p, d) in surface.positions.iter_mut().zip(push) {
                    *p += d;
                }
            }
        }
    }
    ring::angel(&hair.head, &mut hair.sections, spec.num("ring"));
    let mut pieces = Vec::new();
    let mut bindings = serde_json::Map::new();
    for section in &hair.sections {
        let tie = section.name == "tie";
        for (surface, kind) in [(&section.lit, 0), (&section.shade, 1), (&section.light, 2)] {
            if surface.indices.is_empty() {
                continue;
            }
            let name = match kind {
                1 => format!("{}_shade", section.name),
                2 => format!("{}_light", section.name),
                _ => section.name.to_string(),
            };
            let mut color = spec.color(if tie { "tie_color" } else if kind == 1 { "shade" } else { "color" });
            if kind == 2 {
                // The highlight: the base colour lifted a third of the way to white.
                color = color.map(|c| (c as f32 + (255.0 - c as f32) * 0.24 + 12.0).min(255.0) as u8);
            }
            let bound: Vec<Value> = surface
                .follow
                .iter()
                .enumerate()
                .flat_map(|(v, f)| f.iter().flatten().map(move |f| json!([v, f.chain, round(f.at), round(f.weight)])))
                .collect();
            if !bound.is_empty() {
                bindings.insert(name.clone(), Value::Array(bound));
            }
            pieces.push(piece(&head, section, surface, name, color));
        }
    }

    let world = |p: Vec3| head.world(p).to_array().map(round);
    let chains: Vec<Value> = hair
        .chains
        .iter()
        .map(|c| {
            json!({
                "name": c.name,
                "parent": "head",
                "group": spring::group(&c.name),
                "joints": c.joints.iter().map(|&p| world(p)).collect::<Vec<_>>(),
                "stiffness": c.stiffness,
                "drag": c.drag,
                "gravity": c.gravity,
                "hit_radius": round(c.radius * head.size),
            })
        })
        .collect();
    let mut groups = std::collections::BTreeMap::new();
    for c in &hair.chains {
        groups.entry(spring::group(&c.name)).or_insert([c.stiffness, c.drag, c.gravity]);
    }
    let (colliders, vrm0, vrm1) = spring::describe(wearer, &head, &hair.chains, &groups);

    let meta = json!({
        "colors": { "base": spec.text("color"), "shade": spec.text("shade"), "tie": spec.text("tie_color") },
        "springs": {
            "chains": chains,
            "vertices": bindings,
            "colliders": colliders,
            "scale": round(head.size / spring::REFERENCE_HEAD),
            "how": "vertices[piece] rows are [vertex, chain, at, weight]: add weight times how far the chain has moved from rest at joint position `at` (interpolating between joints) to the skinned vertex. colliders are spheres on the named bone: offset from the bone's rest joint, radius in metres.",
        },
        "vrm0": vrm0,
        "vrm1": vrm1,
    });
    let mut meta = meta;
    if spec.text("bangs.style") != "none" {
        meta["bangs_length"] = json!(spec.num("bangs.length"));
        meta["bangs_sharp"] = json!(spec.text("bangs.tip") == "sharp");
        meta["bangs_cover"] = json!(spec.num("bangs.cover"));
    }
    let mut part = Part { pieces, meta, ..Part::default() };
    check::run(&mut part, wearer, spec.whole("triangle_budget"));
    sim::sway_checks(&mut part, wearer);
    Ok(part)
}

fn round(v: f32) -> f32 {
    (v * 1e4).round() / 1e4
}

/// A surface in the model's frame, skinned: to the head, and where it lies on the neck,
/// shoulders and back, to the neck and chest, so turning the head does not drag it through.
fn piece(head: &Head, section: &Section, surface: &Surface, name: String, color: [u8; 3]) -> Piece {
    let bone = |n: &str| BONES.iter().position(|b| b.0 == n).expect("bone") as u8;
    let (h, n, c) = (bone("head"), bone("neck"), bone("chest"));
    let neck = head.wearer.joint("neck").map_or(0.0, |p| p.y);
    let positions: Vec<Vec3> = surface.positions.iter().map(|&p| head.world(p)).collect();
    let weights = positions
        .iter()
        .map(|&p| {
            let mut low = smooth(neck + 0.045, neck - 0.13, p.y);
            if section.free && low > 0.0 {
                // A tail swings clear of the body; only where it rests on it does it follow.
                low *= smooth(0.09, 0.03, head.wearer.distance(p));
            }
            let chest = low * smooth(neck + 0.01, neck - 0.1, p.y);
            [(h, 1.0 - low), (n, low - chest), (c, chest), (0, 0.0)]
        })
        .collect();
    let normals = surface.normals.iter().map(|&v| vec3(-v.x, v.y, -v.z)).collect();
    Piece { name, color, positions, normals, indices: surface.indices.clone(), weights, bone: h as usize }
}
