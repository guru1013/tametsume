//! The `clothing` harness: garments designed from a few numbers each, fitted to the wearer's
//! skin, layered in the order written, skinned to the humanoid bones and judged by posing the
//! figure. See `spec.rs` for the file, `garments.rs` for the cloth, `checks.rs` for the judging.

mod checks;
mod cloth;
mod form;
mod garments;
mod motion;
mod shell;
mod springfit;
mod spec;
#[cfg(test)]
mod tests;

use crate::{BONES, Part, Piece, Wearer};
use serde_json::{Value, json};

pub use checks::{MAX_TOTAL_TRIANGLES, MAX_TRIANGLES};

pub const GUIDE: &str = "`clothing`: garments fitted to the wearer's skin, worn in the order written (the first is next to the skin).

[clothing]
preset = \"uniform\"      # optional outfit to start from: uniform, suit, casual, traveler, pilot, court
detail = 1.0             # 0.6 to 2, how fine the cloth is meshed
[[clothing.garment]]     # up to 7; added after the preset's garments
type = \"shirt\"         # shirt jacket coat trousers shorts skirt bodysuit stockings gloves
fabric = \"cotton\"     # cotton wool denim silk leather armour: how it stretches, bends and hangs (a default per type)
color = \"#f0f0f4\"      # shade (default: a darker tone of color) and trim are colors too

Numbers, each checked against its range (a wrong key or number says what is allowed):
  looseness 0..1  0 close to the skin, 1 hanging free (shirt jacket coat trousers shorts skirt)
  length  shirt/jacket -0.3..0.3 hem below the hip joint as a share of the leg; coat 0.3..0.95; trousers 0.5..1;
          shorts 0.08..0.5; skirt 0.12..0.95; bodysuit 0..1 down the legs; gloves 0..0.85 up the arm (0.5 knee, 1 ankle)
  sleeve 0..1     0 none, 0.5 elbow, 1 wrist (shirt jacket coat bodysuit)
  flare 0..1      cuff, hem or skirt width going down
  open 0..1       front of a jacket or coat hanging apart
  folds 0..1.5    size of the drawn creases, 0 none
  pleats 0..36    skirt pleats, a whole number
  rise 0..1       waist height of trousers, shorts and skirts
  top 0.12..0.8   upper edge of stockings (0.5 knee)
  collar          none crew stand fold lapel (shirt, jacket, coat; bodysuit none crew stand)
Later garments go over earlier ones and keep clear of them.

Issues (error unless marked warning; each message says what to change):
  skin_through         skin shows through cloth at rest: make it looser or thicker there
  bare_skin            skin shows where a garment should cover it: a hole, or a surface too thin for the grid; raise detail
  skin_posed           cloth lies inside the skin in a pose (raise arm, arms forward, lift knee, crouch, walk, wide step)
  fold_pinch           (warning) the fold of a bent hip or knee presses cloth into skin (or skin through cloth), as it does the skin onto itself
  layers_cross         one garment comes out through the one over it at rest: reorder or loosen the outer one
  layer_poke           an inner garment lies against the outer one below the chest (within 1.5 mm or outside it): the two fight for the pixel
  flare_lost           a pleated skirt hangs with under 80 percent of the hem flare it was cut with (or collapses under 70 percent of it for over five frames of the walk): the pleats went slack
  hem_front_narrow     (warning) walking, a flared skirt seen from the front closes under 80 percent of its standing width-to-depth for over five frames: the legs push it into a tube
  hem_ragged           walking, the front of a skirt's hem bends over 2 mm from corner to corner (second difference of its height along the hem) for over five frames: a ragged edge
  layer_order_motion   walking, a skirt comes out over the jacket or coat worn over it where they overlap: its top is not held to the hips
  peplum               a fitted shirt or jacket stands over 2.5 cm further from the body above its hem than at the waist
  layers_cross_posed   (warning) the same in a pose
  open_seam            an open edge that is not a hem, cuff, neck or front, or a stray triangle: a hole
  tears                skin weights stretch cloth to over three times its length in a pose (a warning when the body's own skin stretches as much)
  hem_in_legs          the cloth, let fall under gravity and walked on in a stride, is stretched past its fabric's limit by the legs
  cloth_unstable       the cloth simulation blew up (not finite, or its energy ran away): stiffer fabric or fewer details
  cloth_frozen         (warning) hanging cloth did not move at all when the body did: pinned or inside the body
  arm_in_cloth         (warning) a hanging hem reaches the arms at rest
  body_hidden          a fitted shirt, jacket or bodysuit stands off the waist by more than its cut allows (plus what is worn beneath):
                       it bridges chest to hip; lower `looseness`
  hidden               a garment is mostly inside the body and never shows
  covered_up           (warning) a garment lies wholly under the ones over it
  too_many_triangles   over 14000 for one garment or 40000 in all: lower detail

Judging a change by blind A/B (use this for anything that is decided by how it looks, not by a number):
  1. Render the old and the new version at the same frames. Make at least 6 pairs, 8 is better.
  2. Show each pair twice, once with the new version on the left and once on the right, in two separate judge calls
     (two fresh agents, each given the pairs in its own shuffled order, files named without old or new). Balance the
     two orders so that half of each call has the new version on the left. Record the shuffle seed and keep the key out
     of the judge's reach.
  3. Let the judge answer LEFT, RIGHT or TIE per pair, and say TIE is allowed. Count a preference for a pair only when
     both of its answers name the same version; any disagreement or TIE is a tie.
  4. Report the raw LEFT, RIGHT and TIE counts. If one side was picked in over 75 percent of all answers, the run
     says more about the judge than about the change: it is void, run it again.
  5. Keep the change only if the new version wins more pairs than it loses. Otherwise revert and say so.

part.json meta: garments[] with type, colors with shade tone, `covers` (skin areas to hide: `hide`, `partial` shares and
`hide_bands` along bones, measured from the cloth), `springs` (chains for loose hems with their colliders) and pieces.
";

pub fn presets() -> Vec<String> {
    spec::presets().map(|p| p.into_iter().map(|x| x.0).collect()).unwrap_or_default()
}

fn hex(c: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

/// The weights clothing gives the skin at a point of the wearer's skin: how cloth fitted there
/// is lifted into the T-pose, so the body under it can be lifted the same way.
pub fn skin_weigher(wearer: &Wearer) -> Result<impl Fn(glam::Vec3) -> [(u8, f32); 4], String> {
    let form = form::Form::new(wearer)?;
    Ok(move |p| form.skin_weights(p))
}

/// The outfit and its judgement, for the harness and for tests.
pub fn design(spec: &toml::Table, wearer: &Wearer) -> Result<garments::Outfit, String> {
    let parsed = spec::parse(spec)?;
    let mut detail = parsed.detail;
    let mut outfit = garments::make(form::Form::new(wearer)?, parsed.garments.clone(), detail);
    // A body with more surface needs more triangles at the same fineness. Unless the file sets
    // `detail` itself, make the cloth coarser until it fits the budget.
    if spec.get("detail").is_none() {
        for _ in 0..3 {
            let mut per = vec![0usize; outfit.garments.len()];
            for s in &outfit.sheets {
                per[s.garment] += s.mesh.indices.len() / 3;
            }
            let over = (per.iter().copied().max().unwrap_or(0) as f32 / MAX_TRIANGLES as f32).max(per.iter().sum::<usize>() as f32 / MAX_TOTAL_TRIANGLES as f32);
            if over <= 0.97 || detail <= 0.6 {
                break;
            }
            detail = (detail / over.sqrt() * 0.96).max(0.6);
            outfit = garments::make(form::Form::new(wearer)?, parsed.garments.clone(), detail);
        }
    }
    Ok(outfit)
}

pub fn build(spec: &toml::Table, wearer: &Wearer) -> Result<Part, String> {
    let timing = std::env::var_os("TAMETSUME_TIMING").is_some();
    let start = std::time::Instant::now();
    let outfit = design(spec, wearer)?;
    if timing {
        eprintln!("clothing: designed in {:.1} s", start.elapsed().as_secs_f32());
    }
    let part = finish(&outfit, wearer)?;
    if timing {
        eprintln!("clothing: judged by {:.1} s", start.elapsed().as_secs_f32());
    }
    Ok(part)
}

fn collider(wearer: &Wearer, bone: &str, to: &str) -> Value {
    let (a, b) = (wearer.joint(bone).unwrap_or_default(), wearer.joint(to).unwrap_or_default());
    let mid = (a + b) / 2.0;
    let mut sum = 0.0;
    for d in [glam::Vec3::X, glam::Vec3::NEG_X, glam::Vec3::Z, glam::Vec3::NEG_Z] {
        let mut r = 0.0;
        while r < 0.2 && wearer.distance(mid + d * r) < 0.0 {
            r += 0.002;
        }
        sum += r;
    }
    json!({ "bone": bone, "tail": to, "radius": (sum / 4.0 * 1000.0).round() / 1000.0 })
}

pub fn finish(outfit: &garments::Outfit, wearer: &Wearer) -> Result<Part, String> {
    let verdict = checks::judge(outfit, wearer)?;
    let mut part = Part::default();
    for s in &outfit.sheets {
        part.pieces.push(Piece {
            name: s.name.clone(),
            color: s.color,
            positions: s.mesh.positions.clone(),
            normals: s.mesh.normals.clone(),
            indices: s.mesh.indices.clone(),
            weights: s.weights.clone(),
            bone: 0,
            shade: None,
        });
    }
    part.issues = verdict.issues;
    part.metrics = verdict.metrics;
    let garments: Vec<Value> = outfit
        .garments
        .iter()
        .enumerate()
        .map(|(i, g)| {
            json!({
                "index": i + 1,
                "type": g.kind.name(),
                "color": hex(g.color),
                "shade": hex(g.shade),
                "trim": hex(g.trim),
                "covers": verdict.covers[i],
                "springs": outfit.springs[i],
                "pieces": outfit.sheets.iter().filter(|s| s.garment == i).map(|s| json!({ "name": s.name, "role": s.role.name() })).collect::<Vec<_>>(),
            })
        })
        .collect();
    let colliders = vec![
        collider(wearer, "leftUpperLeg", "leftLowerLeg"), collider(wearer, "leftLowerLeg", "leftFoot"),
        collider(wearer, "rightUpperLeg", "rightLowerLeg"), collider(wearer, "rightLowerLeg", "rightFoot"),
        collider(wearer, "hips", "spine"),
    ];
    part.meta = json!({
        "spring_bones": springfit::export(outfit, wearer, &colliders),
        "kind": "clothing",
        "wearer": wearer.preset.height,
        "layers": "worn in the order listed, the first next to the skin",
        "detail": (outfit.detail * 1000.0).round() / 1000.0,
        "garments": garments,
        "colliders": colliders,
        "bones": BONES.iter().map(|b| b.0).collect::<Vec<_>>(),
    });
    Ok(part)
}
