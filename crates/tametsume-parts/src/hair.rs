//! The `hair` harness: anime hair from a small table. A cap over the scalp, sheets of hair
//! cut into locks, tails and plaits, springs described for the engine, and checks that read
//! the finished mesh.

mod check;
mod geo;
mod look;
mod mass;
mod ring;
pub mod sim;
mod spring;
pub(crate) mod spec;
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
                  stiffness 0..4; drag 0..1; gravity 0..2 (spring bones of each lock); falloff;
                  swing 5..90 (widest angle in degrees a joint leaves its rest direction, about
                  7 to 25 for bangs and sides); inertia 0..1 (share of the head's own acceleration
                  that reaches the chain, UniVRM and three-vrm `center` space)
[hair.sides]      locks before the ears: length 0..2.6 (below 0.2 none); volume 0..1;
                  clumps 1..5; curl -1..1; tip; stiffness 0..4; drag 0..1; gravity 0..2; swing; inertia;
                  strands 1..4 (thin spring chains side by side in each lock; 1, as a narrow lock split
                  in two is parted by the arm); falloff 0..1
[hair.back]       style hang|gathered (gathered needs tails); length 0.5..3.0; volume 0..1;
                  clumps 3..12; curl -1..1; tip; flare 0..1; stiffness; drag; swing (38 to 60); inertia;
                  layers 1..2 (2: pointed locks over the seams of the large ones, standing further out,
                  on hair longer than 0.85);
                  strands 1..6 (thin spring chains side by side in each large lock that hangs past the
                  shoulders, so the lock's tip can curl and turn; 1 by default, as split locks flare
                  into a jagged sheet in a fast head turn; more than 2 sit so close that their ties
                  pull them out of their swing cones); falloff 0..1
                  (how much softer the tip joint is than the root joint: the root holds, the end curls)
[hair.tails]      count 0..2 (2 needs angle >= 40); braid true|false; height 0..1 (nape to
                  top); angle 0..120 (from the back to the sides); length 0.3..3.5 (tie to
                  tip); volume 0..1; taper 0..1 (1 to a point, 0 a brush wide to the end; 0.65);
                  clumps 3..9; curl -1..1; tip; stiffness; drag; swing; inertia; falloff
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
  hair_in_body      swinging hair goes into the head, neck, shoulders, arms or chest, measured against the
                    capsule colliders that follow the body (head turn and the katana slash; 8 mm allowed)
  locks_cross       two locks pass through each other while swinging
  spring_unstable   the springs do not settle or a joint stretches away
  scalp_exposed     the hair that covers the head lifts off it in a swing (the crown flips like a hood): more than
                    10% of the scalp's hair area bare in a frame. Keep the vertices above the chain roots
                    weighted fully to the head
  bangs_cover_eyes  (warning) a fringe lock lies across the eyes for 3 frames or more in a swing: lower
                    bangs.swing or bangs.inertia, raise bangs.stiffness
  hair_gap          (warning) two neighbouring locks drift to more than 1.5 times their rest distance: the
                    hair tears open. Back hair that drapes over a shoulder in a head turn can be split by it
  plate_motion      (warning) the back or the sides move as one stiff plate: six chains or more whose tips
                    differ by under 15% of how far they move together. More `strands`, a softer tip
                    (`falloff`), a lower `stiffness`
  hair_fan          (warning) the hanging locks (back and sides) open out like a folding fan: below the chin
                    their edges stretch past 3 times their rest length in the worst frame of a swing
  hair_depth        (warning) the hair behind the head below the chin is one sheet: under 0.09 head heights
                    deep at rest, or falling to under 0.08 in a swing. `back.layers = 2`
  hair_silhouette   (warning) the hair hugs the skull: it rises under 0.06 + 0.08 * volume head heights
                    over the crown, or its outline at the ears is under 1.2 times the skull's width, at
                    rest or in a swing. Raise `volume`
  hair_inner_contrast (warning) inside its outline the hair is one flat value from behind: the 10th to
                    90th percentile of its luma spreads under 25 of 255 at sheet size or under 15 at game
                    size. Lift `color` off black, keeping the hue
  hair_volume       (warning) the hanging hair is not a mass: under 0.02 head heights deep round the back of
                    the head below the ears at rest (thin ribbons), or thinning to under 40% of that in a swing
  hair_stiff        (warning) hanging hair hardly moves in a head turn
  smooth_helmet     (warning) hardly any lock shapes in the outline at game size: pointed
                    tips, fewer and deeper clumps, bangs, tails or spikes
  too_many_triangles  over triangle_budget: fewer clumps, spikes or shorter hair
  rigid_hang        (warning) hair hanging below the jaw that no spring moves
  bad_spring        a spring chain is too short, inside the body, or bound to no vertex

`<name>.part.json` holds `springs`: chains (joints in model space at rest, stiffness, drag,
hit radius, swing and inertia), the vertices that follow them, and capsule colliders on the
head, neck, trunk, arms and forearms (VRM 0.x gets them as rows of spheres).
";

/// How far from the base colour toward the shade the lit surface turns out of the light: a
/// light base (luma 140 and up) only a little over halfway, so its shadow stays light; a dark
/// one (70 and down) further, or its lit and turned sides read as one value.
const MID_TONE: (f32, f32) = (0.55, 0.7);

/// How far the inner hair between the locks of a layered back sits from the locks' shadow tone
/// toward the shade tone.
const INNER_STEP: f32 = 0.4;

fn mid_tone(base: [u8; 3]) -> f32 {
    let luma = 0.299 * base[0] as f32 + 0.587 * base[1] as f32 + 0.114 * base[2] as f32;
    let t = ((140.0 - luma) / 70.0).clamp(0.0, 1.0);
    MID_TONE.0 + (MID_TONE.1 - MID_TONE.0) * t * t * (3.0 - 2.0 * t)
}

/// How far (head heights) full hair (`volume = 1`) rises off the crown beyond the rest of the
/// head's standoff: anime hair stands about an eye's height above the skull on top.
const CROWN_RISE: f32 = 0.08;

pub fn build(spec: &toml::Table, wearer: &Wearer) -> Result<Part, String> {
    let spec = spec::Spec::parse(spec)?;
    let mut head = Head::new(wearer);
    head.puff = 0.015 + 0.045 * spec.num("volume");
    head.crown = CROWN_RISE * spec.num("volume");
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
        for surface in [&mut section.lit, &mut section.shade, &mut section.light, &mut section.inner] {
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
    // Hair that rests on the body sits on it: every joint that lies inside a collider (and its own
    // reach) is pushed out onto it, and the vertices that follow the joint go with it.
    {
        let capsules = spring::colliders(wearer, &hair.head);
        let size = hair.head.size;
        let local = |d: Vec3| vec3(-d.x, d.y, -d.z) / size;
        let mut moves: Vec<Vec<Vec3>> = Vec::new();
        for c in hair.chains.iter_mut() {
            let mut by = vec![Vec3::ZERO; c.joints.len()];
            for i in 1..c.joints.len() {
                let start = hair.head.world(c.joints[i]);
                let mut q = start;
                for _ in 0..4 {
                    for cap in &capsules {
                        let centre = sim::on_segment(cap.a, cap.b, q);
                        let d = q - centre;
                        let reach = cap.r + c.radius * size;
                        if d.length() < reach {
                            q = centre + d.normalize_or(Vec3::Z) * reach;
                        }
                    }
                }
                // And the stretch between this joint and the one above it (the first stretch
                // grows out of the scalp and is in the head by design).
                if i > 1 {
                    let above = hair.head.world(c.joints[i - 1] + by[i - 1]);
                    for _ in 0..3 {
                        for along in [0.5f32, 0.75] {
                            let at = above.lerp(q, along);
                            for cap in &capsules {
                                let centre = sim::on_segment(cap.a, cap.b, at);
                                let d = at - centre;
                                let reach = cap.r + c.radius * size;
                                if d.length() < reach {
                                    q += d.normalize_or(Vec3::Z) * ((reach - d.length()) / along);
                                }
                            }
                        }
                    }
                }
                by[i] = local(q - start);
                c.joints[i] += by[i];
            }
            moves.push(by);
        }
        for section in &mut hair.sections {
            for surface in [&mut section.lit, &mut section.shade, &mut section.light, &mut section.inner] {
                for (p, follow) in surface.positions.iter_mut().zip(&surface.follow) {
                    for f in follow.iter().flatten() {
                        let by = &moves[f.chain];
                        let (i, t) = ((f.at.floor() as usize).min(by.len() - 1), f.at - f.at.floor());
                        *p += by[i].lerp(by[(i + 1).min(by.len() - 1)], t) * (f.weight * sim::root_ramp(f.at));
                    }
                }
            }
        }
    }
    ring::angel(&hair.head, &mut hair.sections, spec.num("ring"));
    let mut pieces = Vec::new();
    let mut bindings = serde_json::Map::new();
    for section in &hair.sections {
        let tie = section.name == "tie";
        for (surface, kind) in [(&section.lit, 0), (&section.shade, 1), (&section.light, 2), (&section.inner, 3)] {
            if surface.indices.is_empty() {
                continue;
            }
            let name = match kind {
                1 => format!("{}_shade", section.name),
                3 => format!("{}_inner_shade", section.name),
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
                .flat_map(|(v, f)| f.iter().flatten().map(move |f| json!([v, f.chain, round(f.at), round(f.weight * sim::root_ramp(f.at))])))
                .collect();
            if !bound.is_empty() {
                bindings.insert(name.clone(), Value::Array(bound));
            }
            let mut made = piece(&head, section, surface, name, color);
            // Three tones, so a lock reads as a rounded mass: the outer surface lit in the base
            // colour and turned from the light halfway to the shade; the underside and inner
            // layer in the shade, which stays it out of the light (taken down again, the inside
            // of a lock that swings up reads as a black wedge).
            if !tie && kind != 2 {
                let (base, shade) = (spec.color("color"), spec.color("shade"));
                let mid: [u8; 3] = std::array::from_fn(|i| (base[i] as f32 + (shade[i] as f32 - base[i] as f32) * mid_tone(base)).round() as u8);
                made.shade = Some(match kind {
                    1 => shade,
                    // The inner hair between the locks: one step darker than the locks' shadow,
                    // `INNER_STEP` of the way on to the shade tone; near black, it reads as a hole.
                    3 => std::array::from_fn(|i| (mid[i] as f32 + (shade[i] as f32 - mid[i] as f32) * INNER_STEP).round() as u8),
                    _ => mid,
                });
                if kind == 3 {
                    made.color = made.shade.unwrap();
                }
            }
            pieces.push(made);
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
                "angle_limit_deg": c.angle,
                "inertia": c.inertia,
                "falloff": c.falloff,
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
        "volume": spec.num("volume"),
        "springs": {
            "chains": chains,
            "vertices": bindings,
            "colliders": colliders,
            "scale": round(head.size / spring::REFERENCE_HEAD),
            "how": "vertices[piece] rows are [vertex, chain, at, weight] (the weight rises from 0 at the chain's first joint to full 0.7 joints below it, so the scalp and the roots stay rigid with the head): add weight times how far the chain has moved from rest at joint position `at` (interpolating between joints) to the skinned vertex. colliders are spheres on the named bone: offset from the bone's rest joint, radius in metres.",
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
    if spec.switch("bangs.over_eyes") {
        part.meta["over_eyes"] = true.into();
    }
    check::run(&mut part, wearer, spec.whole("triangle_budget"));
    sim::sway_checks(&mut part, wearer);
    if let Some(c) = look::inner_contrast(&part, wearer) {
        part.metrics["hair_inner_contrast"] = json!({ "spread": c.spread.map(|v| v.map(f32::round)), "locks": c.locks, "how": "from behind, [sheet size, game size]: luma 10th to 90th percentile inside the hair, and lit locks with a darker crease between them across the middle of the back" });
        part.issues.extend(look::issue(&c));
    }
    Ok(part)
}

fn round(v: f32) -> f32 {
    (v * 1e4).round() / 1e4
}

/// A surface in the model's frame, skinned: to the head, and where it lies on the neck,
/// shoulders and back, to the neck and chest, so turning the head does not drag it through;
/// hair on spring joints only for the share the joints do not carry.
fn piece(head: &Head, section: &Section, surface: &Surface, name: String, color: [u8; 3]) -> Piece {
    let bone = |n: &str| BONES.iter().position(|b| b.0 == n).expect("bone") as u8;
    let (h, n, c) = (bone("head"), bone("neck"), bone("chest"));
    let neck = head.wearer.joint("neck").map_or(0.0, |p| p.y);
    let positions: Vec<Vec3> = surface.positions.iter().map(|&p| head.world(p)).collect();
    let weights = positions
        .iter()
        .enumerate()
        .map(|(v, &p)| {
            let mut low = smooth(neck + 0.045, neck - 0.13, p.y);
            if section.free && low > 0.0 {
                // A tail swings clear of the body; only where it rests on it does it follow.
                low *= smooth(0.09, 0.03, head.wearer.distance(p));
            }
            // Hair carried by spring joints goes where they go. The joints' move is added to the
            // skinned vertex, measured from the head's rest; a vertex also skinned to the chest
            // would be put off its joints by however far the chest turns against the head, which
            // in a slash throws the locks 6 to 14 cm off the joints the forearm is kept clear of,
            // into the arm. The share the joints carry is taken off the neck and chest.
            let chained: f32 = surface.follow.get(v).map_or(0.0, |f| f.iter().flatten().map(|f| f.weight * sim::root_ramp(f.at)).sum());
            low *= 1.0 - chained.clamp(0.0, 1.0);
            let chest = low * smooth(neck + 0.01, neck - 0.1, p.y);
            [(h, 1.0 - low), (n, low - chest), (c, chest), (0, 0.0)]
        })
        .collect();
    let normals = surface.normals.iter().map(|&v| vec3(-v.x, v.y, -v.z)).collect();
    Piece { name, color, positions, normals, indices: surface.indices.clone(), weights, bone: h as usize, shade: None }
}
