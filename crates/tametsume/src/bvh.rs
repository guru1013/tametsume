//! Motion capture in BVH, read into this tool's clip format so that it is judged like any clip.
//!
//! A BVH file's joints carry their own axes (a "zero" pose is rarely a T-pose), and its skeleton
//! is not this one. Each of this tool's body bones is matched to a joint of the file by name, and
//! its turn from the T-pose is found from where the joints are: the bone's direction from the
//! joint to the next, and a second line that fixes its twist (the hips' and shoulders' left-right
//! line, the bend of an elbow or knee). Where that second line is uncertain (a straight arm), the
//! joint's own turning in the file carries the twist through, offset by what was measured where
//! it was certain. The file's frames are resampled to 60 per second.

use crate::skeleton::{BODY, NAMES};
use glam::{Quat, Vec3};
use serde_json::json;

struct Joint {
    name: String,
    parent: Option<usize>,
    offset: Vec3,
    channels: Vec<String>,
}

/// Joints of a BVH file and its frames, read as written.
pub struct Bvh {
    joints: Vec<Joint>,
    frame_time: f32,
    frames: Vec<Vec<f32>>,
}

pub fn parse(text: &str) -> Result<Bvh, String> {
    let mut words = text.split_whitespace().peekable();
    let mut joints: Vec<Joint> = Vec::new();
    let mut stack: Vec<Option<usize>> = Vec::new();
    let mut last: Option<usize> = None;
    let mut in_end = false;
    while let Some(w) = words.next() {
        match w {
            "HIERARCHY" => {}
            "ROOT" | "JOINT" => {
                let name = words.next().ok_or("a joint without a name")?.to_string();
                joints.push(Joint { name, parent: stack.last().copied().flatten(), offset: Vec3::ZERO, channels: Vec::new() });
                last = Some(joints.len() - 1);
            }
            "End" => {
                words.next();
                in_end = true;
            }
            "{" => stack.push(if in_end { None } else { last }),
            "}" => {
                if stack.pop().flatten().is_none() {
                    in_end = false;
                }
            }
            "OFFSET" => {
                let mut v = [0.0f32; 3];
                for x in &mut v {
                    *x = words.next().and_then(|s| s.parse().ok()).ok_or("an OFFSET needs three numbers")?;
                }
                if !in_end {
                    if let Some(j) = last {
                        joints[j].offset = Vec3::from(v);
                    }
                }
            }
            "CHANNELS" => {
                let n: usize = words.next().and_then(|s| s.parse().ok()).ok_or("CHANNELS needs a count")?;
                let names: Vec<String> = (0..n).map(|_| words.next().unwrap_or("").to_string()).collect();
                if let Some(j) = last {
                    joints[j].channels = names;
                }
            }
            "MOTION" => break,
            _ => {}
        }
    }
    let mut count = 0usize;
    let mut frame_time = 1.0 / 30.0;
    while let Some(w) = words.next() {
        match w {
            "Frames:" => count = words.next().and_then(|s| s.parse().ok()).ok_or("Frames: needs a number")?,
            "Frame" => {
                words.next();
                frame_time = words.next().and_then(|s| s.parse().ok()).ok_or("Frame Time: needs a number")?;
                break;
            }
            _ => {}
        }
    }
    let width: usize = joints.iter().map(|j| j.channels.len()).sum();
    let values: Vec<f32> = words.filter_map(|s| s.parse().ok()).collect();
    if joints.is_empty() || width == 0 {
        return Err("no joints with channels".into());
    }
    let frames: Vec<Vec<f32>> = values.chunks_exact(width).take(count.max(1)).map(|c| c.to_vec()).collect();
    if frames.len() < 2 {
        return Err("fewer than two frames".into());
    }
    Ok(Bvh { joints, frame_time, frames })
}

impl Bvh {
    /// World position and turn of every joint in one frame, in the file's units and axes.
    fn pose(&self, f: usize) -> (Vec<Vec3>, Vec<Quat>) {
        let values = &self.frames[f];
        let (mut at, mut turn) = (vec![Vec3::ZERO; self.joints.len()], vec![Quat::IDENTITY; self.joints.len()]);
        let mut k = 0;
        for (j, joint) in self.joints.iter().enumerate() {
            let (mut moved, mut local) = (None::<Vec3>, Quat::IDENTITY);
            for c in &joint.channels {
                let v = values[k];
                k += 1;
                match c.as_str() {
                    "Xposition" => moved.get_or_insert(Vec3::ZERO).x = v,
                    "Yposition" => moved.get_or_insert(Vec3::ZERO).y = v,
                    "Zposition" => moved.get_or_insert(Vec3::ZERO).z = v,
                    "Xrotation" => local *= Quat::from_rotation_x(v.to_radians()),
                    "Yrotation" => local *= Quat::from_rotation_y(v.to_radians()),
                    "Zrotation" => local *= Quat::from_rotation_z(v.to_radians()),
                    _ => {}
                }
            }
            let t = moved.unwrap_or(joint.offset);
            match joint.parent {
                Some(p) => {
                    at[j] = at[p] + turn[p] * t;
                    turn[j] = turn[p] * local;
                }
                None => {
                    at[j] = t;
                    turn[j] = local;
                }
            }
        }
        (at, turn)
    }

    fn find(&self, names: &[&str]) -> Option<usize> {
        let plain = |s: &str| s.to_ascii_lowercase().replace(['_', ' ', '-', '.', ':'], "");
        names.iter().find_map(|n| self.joints.iter().position(|j| plain(&j.name).ends_with(&plain(n))))
    }
}

/// The file's joint for each of this tool's body bones, and the joint its direction runs to.
/// Names in the usual spellings (Bandai Namco, CMU, Mixamo).
fn bind(b: &Bvh) -> Result<Vec<(usize, Option<usize>)>, String> {
    let any = |names: &[&str]| b.find(names);
    let need = |names: &[&str]| any(names).ok_or(format!("no joint named like {}", names[0]));
    let hips = need(&["Hips", "pelvis"])?;
    let spine = need(&["Spine", "spine1", "LowerBack"])?;
    let chest = any(&["Chest", "Spine2", "Spine1", "UpperBack"]).filter(|&c| c != spine).unwrap_or(spine);
    let neck = need(&["Neck", "Neck1"])?;
    let head = need(&["Head"])?;
    let side = |l: bool, names: &[&str]| -> Result<usize, String> {
        let s = if l { ["_L", "Left", "L_", "l"] } else { ["_R", "Right", "R_", "r"] };
        for n in names {
            for k in &s {
                let full = [format!("{n}{k}"), format!("{k}{n}")];
                if let Some(j) = full.iter().find_map(|f| b.find(&[f.as_str()])) {
                    return Ok(j);
                }
            }
        }
        Err(format!("no {} joint named like {}", if l { "left" } else { "right" }, names[0]))
    };
    let mut limbs = Vec::new();
    for l in [true, false] {
        let shoulder = side(l, &["Shoulder", "Clavicle", "Collar"])?;
        let upper = side(l, &["UpperArm", "Arm"])?;
        let lower = side(l, &["LowerArm", "ForeArm"])?;
        let hand = side(l, &["Hand"])?;
        limbs.push([shoulder, upper, lower, hand]);
    }
    let mut legs = Vec::new();
    for l in [true, false] {
        let up = side(l, &["UpperLeg", "UpLeg", "Thigh"])?;
        let low = side(l, &["LowerLeg", "Leg", "Shin", "Calf"])?;
        let foot = side(l, &["Foot", "Ankle"])?;
        let toe = side(l, &["Toes", "ToeBase", "Toe"])?;
        legs.push([up, low, foot, toe]);
    }
    let [la, ra] = [limbs[0], limbs[1]];
    let [ll, rl] = [legs[0], legs[1]];
    // In this tool's bone order (skeleton.rs).
    Ok(vec![
        (hips, Some(spine)),
        (spine, Some(chest)),
        (chest, Some(neck)),
        (chest, Some(neck)),
        (neck, Some(head)),
        (head, None),
        (la[0], Some(la[1])),
        (la[1], Some(la[2])),
        (la[2], Some(la[3])),
        (la[3], None),
        (ra[0], Some(ra[1])),
        (ra[1], Some(ra[2])),
        (ra[2], Some(ra[3])),
        (ra[3], None),
        (ll[0], Some(ll[1])),
        (ll[1], Some(ll[2])),
        (ll[2], Some(ll[3])),
        (ll[3], None),
        (rl[0], Some(rl[1])),
        (rl[1], Some(rl[2])),
        (rl[2], Some(rl[3])),
        (rl[3], None),
    ])
}

/// The turn that takes the frame `(d0, s0)` to `(d, s)`, the second line made square to the first.
fn frame_turn(d0: Vec3, s0: Vec3, d: Vec3, s: Vec3) -> Option<Quat> {
    let basis = |d: Vec3, s: Vec3| -> Option<glam::Mat3> {
        let d = d.try_normalize()?;
        let s = (s - d * s.dot(d)).try_normalize()?;
        Some(glam::Mat3::from_cols(d, s, d.cross(s)))
    };
    let (a, b) = (basis(d0, s0)?, basis(d, s)?);
    Some(Quat::from_mat3(&(b * a.transpose())).normalize())
}

/// A BVH file as a clip in this tool's format (`tametsume-clip-1`), at 60 frames a second.
pub fn to_clip(text: &str, name: &str, source: &str) -> Result<String, String> {
    let b = parse(text)?;
    let bind = bind(&b)?;
    let skeleton = crate::skeleton::Skeleton::default();
    let n = b.frames.len();
    let poses: Vec<(Vec<Vec3>, Vec<Quat>)> = (0..n).map(|f| b.pose(f)).collect();
    let (hips, lleg, rleg) = (bind[0].0, bind[14].0, bind[18].0);
    let (lsh, rsh) = (bind[7].0, bind[11].0);
    // The file's floor and facing: up is the axis the hips stand along over the legs; the first
    // frame's left-right line through the hips is turned onto this tool's left (-x), its face to -z.
    let (at0, _) = &poses[0];
    let feet = (at0[bind[16].0] + at0[bind[20].0]) / 2.0;
    let up_file = (at0[hips] - feet).normalize_or(Vec3::Y);
    let up_axis = [Vec3::X, Vec3::Y, Vec3::Z, Vec3::NEG_X, Vec3::NEG_Y, Vec3::NEG_Z].into_iter().max_by(|a, c| a.dot(up_file).total_cmp(&c.dot(up_file))).unwrap();
    let to_up = Quat::from_rotation_arc(up_axis, Vec3::Y);
    let left0 = to_up * (at0[lleg] - at0[rleg]);
    let left0 = Vec3::new(left0.x, 0.0, left0.z).normalize_or(Vec3::NEG_X);
    let g = Quat::from_rotation_arc(left0, Vec3::NEG_X) * to_up;

    // T-pose lines of this tool's bones: the direction to the next bone and a second line.
    let rest = |i: usize| skeleton.rest[i];
    let child = [1, 2, 3, 4, 5, 5, 7, 8, 9, 9, 11, 12, 13, 13, 15, 16, 17, 17, 19, 20, 21, 21];
    let d0: Vec<Vec3> = (0..BODY).map(|i| if child[i] == i { Vec3::ZERO } else { rest(child[i]) - rest(i) }).collect();
    // Second lines: the body's left for the trunk and legs, an elbow's or knee's bend axis.
    let bend_arm = |l: bool| if l { Vec3::NEG_X.cross(Vec3::NEG_Z) } else { Vec3::X.cross(Vec3::NEG_Z) };
    let bend_leg = Vec3::NEG_Y.cross(Vec3::Z);
    let s0 = |i: usize| match i {
        7 | 8 => bend_arm(true),
        11 | 12 => bend_arm(false),
        14 | 15 | 16 | 18 | 19 | 20 => bend_leg,
        6 | 10 => Vec3::NEG_Z,
        _ => Vec3::NEG_X,
    };
    // Each frame's measured turn of each bone, where it is certain.
    let measured = |f: usize, i: usize| -> Option<Quat> {
        let (at, _) = &poses[f];
        let p = |j: usize| g * at[j];
        let (j, next) = bind[i];
        let next = next?;
        let d = p(next) - p(j);
        let certain_bend = |a: Vec3, c: Vec3| {
            let axis = a.normalize_or_zero().cross(c.normalize_or_zero());
            (axis.length() > 0.05).then_some(axis)
        };
        let s = match i {
            0 => p(lleg) - p(rleg),
            1..=5 => p(lsh) - p(rsh),
            6 | 10 => {
                // The chest's face.
                let l = p(lsh) - p(rsh);
                let up = p(bind[4].0) - p(bind[2].0);
                l.cross(up)
            }
            7 | 8 | 11 | 12 => {
                let (u, l, h) = if i < 9 { (7, 8, 9) } else { (11, 12, 13) };
                certain_bend(p(bind[l].0) - p(bind[u].0), p(bind[h].0) - p(bind[l].0))?
            }
            14 | 15 | 18 | 19 => {
                let (u, l, a) = if i < 18 { (14, 15, 16) } else { (18, 19, 20) };
                certain_bend(p(bind[l].0) - p(bind[u].0), p(bind[a].0) - p(bind[l].0))?
            }
            16 | 20 => {
                let (u, l, a) = if i < 18 { (14, 15, 16) } else { (18, 19, 20) };
                certain_bend(p(bind[l].0) - p(bind[u].0), p(bind[a].0) - p(bind[l].0))?
            }
            _ => return None,
        };
        frame_turn(d0[i], s0(i), d, s)
    };
    // How sure a measured turn is: a bend of a few degrees fixes the twist only roughly.
    let sureness = |f: usize, i: usize| -> f32 {
        let (at, _) = &poses[f];
        let p = |j: usize| g * at[j];
        let bend = |u: usize, l: usize, h: usize| (p(bind[l].0) - p(bind[u].0)).normalize_or_zero().cross((p(bind[h].0) - p(bind[l].0)).normalize_or_zero()).length();
        match i {
            7 | 8 => bend(7, 8, 9),
            11 | 12 => bend(11, 12, 13),
            14 | 15 | 16 => bend(14, 15, 16),
            18 | 19 | 20 => bend(18, 19, 20),
            _ => 1.0,
        }
        .powi(2)
    };
    // A limb that never bends: its twist from the body's own lines instead, the hips' left for a
    // leg and the chest's up for an arm.
    let fallback = |f: usize, i: usize| -> Option<Quat> {
        let (at, _) = &poses[f];
        let p = |j: usize| g * at[j];
        let (j, next) = bind[i];
        let d = p(next?) - p(j);
        match i {
            7 | 8 | 11 | 12 => frame_turn(d0[i], Vec3::Y, d, p(bind[4].0) - p(bind[2].0)),
            14 | 15 | 16 | 18 | 19 | 20 => frame_turn(d0[i], Vec3::NEG_X, d, p(lleg) - p(rleg)),
            _ => None,
        }
    };
    // The offset between each joint's own turn in the file and the measured one, where certain.
    let joint_turn = |f: usize, i: usize| g * poses[f].1[bind[i].0];
    let mut offset = [Quat::IDENTITY; BODY];
    let mut found = [false; BODY];
    for i in 0..BODY {
        let mut sum = glam::Vec4::ZERO;
        let mut first: Option<Quat> = None;
        for f in 0..n {
            if let Some(m) = measured(f, i) {
                let c = joint_turn(f, i).inverse() * m;
                let r = *first.get_or_insert(c);
                let c = if c.dot(r) < 0.0 { -c } else { c };
                sum += glam::Vec4::from(c) * sureness(f, i);
            }
        }
        if sum.length() < 1e-3 {
            sum = glam::Vec4::ZERO;
            for f in 0..n {
                if let Some(m) = fallback(f, i) {
                    let c = joint_turn(f, i).inverse() * m;
                    let r = *first.get_or_insert(c);
                    let c = if c.dot(r) < 0.0 { -c } else { c };
                    sum += glam::Vec4::from(c);
                }
            }
        }
        if sum.length() > 0.0 {
            offset[i] = Quat::from_vec4(sum).normalize();
            found[i] = true;
        }
    }
    // The pelvis is taken as upright where the body stands tallest on both feet: its line in the
    // file need not lean as this tool's does (its hips-to-spine line leans 22 degrees forward, a
    // capture's often stands straight), and matching the lines would tip the pelvis back and bend
    // the spine to make up for it. The spine's, chest's and limbs' lines do match.
    let standing = (0..n)
        .max_by(|&a, &c| {
            let tall = |f: usize| {
                let p = |j: usize| (g * poses[f].0[j]).y;
                p(hips) - p(bind[16].0).max(p(bind[20].0))
            };
            tall(a).total_cmp(&tall(c))
        })
        .unwrap_or(0);
    let facing = {
        let p = |j: usize| g * poses[standing].0[j];
        let l = p(lleg) - p(rleg);
        Quat::from_rotation_arc(Vec3::NEG_X, Vec3::new(l.x, 0.0, l.z).normalize_or(Vec3::NEG_X))
    };
    for i in [0] {
        offset[i] = joint_turn(standing, i).inverse() * facing;
        found[i] = true;
    }
    // Each foot is taken as flat where it is planted lowest (ankle and toes both down): the
    // file's ankle-to-toe line need not slope as this tool's does.
    for (i, toe) in [(16, 17), (20, 21)] {
        let low = |f: usize| {
            let p = |j: usize| (g * poses[f].0[j]).y;
            p(bind[i].0) + p(bind[toe].0)
        };
        let planted = (0..n).min_by(|&a, &c| low(a).total_cmp(&low(c))).unwrap_or(0);
        let p = |j: usize| g * poses[planted].0[j];
        let ahead = p(bind[toe].0) - p(bind[i].0);
        let flat = Vec3::new(ahead.x, 0.0, ahead.z).normalize_or(Vec3::NEG_Z);
        let rest_ahead = Vec3::new(d0[i].x, 0.0, d0[i].z).normalize_or(Vec3::NEG_Z);
        let yaw = Quat::from_rotation_arc(rest_ahead, flat);
        offset[i] = joint_turn(planted, i).inverse() * yaw;
        offset[toe] = offset[i];
        found[i] = true;
    }
    // Bones with no line of their own follow the joint before them in the file.
    for (i, from) in [(5, 4), (9, 8), (13, 12), (17, 16), (21, 20)] {
        if !found[i] {
            offset[i] = offset[from];
        }
    }
    if let Some(i) = (0..BODY).find(|&i| !found[i] && ![5, 9, 13, 17, 21].contains(&i)) {
        return Err(format!("`{}` never shows a line to fix its turn on", NAMES[i]));
    }
    // The upper chest is the file's chest again.
    let mut turns: Vec<[Quat; BODY]> = (0..n)
        .map(|f| {
            let mut t = [Quat::IDENTITY; BODY];
            for i in 0..BODY {
                t[i] = (joint_turn(f, i) * offset[i]).normalize();
            }
            t
        })
        .collect();
    // The root on this body: the file's distances scaled by the legs (hip to ankle, both
    // bones), heights from the floor the feet reach lowest, so bent knees stand lower and not
    // with the feet in the air. In units of this body's rest hips height.
    let leg = |at: &[Vec3], side: usize| {
        let (u, l, a) = (bind[side].0, bind[side + 1].0, bind[side + 2].0);
        at[u].distance(at[l]) + at[l].distance(at[a])
    };
    let theirs = (leg(at0, 14) + leg(at0, 18)) / 2.0;
    let ours = |side: usize| rest(side).distance(rest(side + 1)) + rest(side + 1).distance(rest(side + 2));
    let scale = (ours(14) + ours(18)) / 2.0 / theirs.max(1e-6);
    let low = |f: usize| {
        let p = |j: usize| (g * poses[f].0[j]).y;
        [bind[16].0, bind[17].0, bind[20].0, bind[21].0].into_iter().map(p).fold(f32::INFINITY, f32::min)
    };
    let floor = (0..n).map(low).fold(f32::INFINITY, f32::min);
    let floor_ours = [16, 17, 20, 21].into_iter().map(|i| rest(i).y).fold(f32::INFINITY, f32::min);
    let height = rest(0).y;
    let start = g * poses[0].0[hips];
    let hip_at: Vec<Vec3> = (0..n)
        .map(|f| {
            let p = g * poses[f].0[hips];
            let at = Vec3::new((p.x - start.x) * scale, (p.y - floor) * scale + floor_ours, (p.z - start.z) * scale);
            Vec3::new(at.x, at.y - rest(0).y, at.z) / height
        })
        .collect();

    // The legs reach where the capture's ankles are, scaled as the root is: joint angles
    // copied onto legs of other proportions put the feet elsewhere, and a planted foot slides.
    // Each leg is turned in its own bend plane (two bones), the foot keeps its turn.
    let ankle_at = |f: usize, j: usize| {
        let p = g * poses[f].0[j];
        Vec3::new((p.x - start.x) * scale, (p.y - floor) * scale + floor_ours, (p.z - start.z) * scale)
    };
    for f in 0..n {
        let hips_at = Vec3::new(hip_at[f].x, hip_at[f].y + 1.0, hip_at[f].z) * height;
        let t = &mut turns[f];
        for (u, l, a) in [(14, 15, 16), (18, 19, 20)] {
            let (thigh, shin) = (rest(l) - rest(u), rest(a) - rest(l));
            let top = hips_at + t[0] * (rest(u) - rest(0));
            let knee = top + t[u] * thigh;
            let ankle = knee + t[l] * shin;
            let target = ankle_at(f, bind[a].0);
            let (la, lb) = (thigh.length(), shin.length());
            let to = target - top;
            let d = to.length().clamp((la - lb).abs() + 1e-3, la + lb - 1e-3);
            let Some(dir) = to.try_normalize() else { continue };
            // The knee bends forward of the thigh as it is turned, never back: a nearly
            // straight leg has no bend of its own to follow.
            let Some(side) = (t[u] * Vec3::NEG_Z).reject_from(dir).try_normalize() else { continue };
            let along = (la * la - lb * lb + d * d) / (2.0 * d);
            let new_knee = top + dir * along + side * (la * la - along * along).max(0.0).sqrt();
            let new_ankle = top + dir * d;
            t[u] = (Quat::from_rotation_arc((knee - top).normalize(), (new_knee - top).normalize()) * t[u]).normalize();
            t[l] = (Quat::from_rotation_arc((ankle - knee).normalize(), (new_ankle - new_knee).normalize()) * t[l]).normalize();
        }
    }
    // Resampled to 60 per second.
    let length = (n - 1) as f32 * b.frame_time;
    let out = (length * 60.0).floor() as usize + 1;
    let mut rotations = Vec::with_capacity(out);
    let mut hips_out = Vec::with_capacity(out);
    for k in 0..out {
        let x = (k as f32 / 60.0 / b.frame_time).min((n - 1) as f32);
        let (a, t) = (x.floor() as usize, x.fract());
        let c = (a + 1).min(n - 1);
        let row: Vec<[f32; 4]> = (0..BODY)
            .map(|i| {
                let (p, q) = (turns[a][i], turns[c][i]);
                let q = if p.dot(q) < 0.0 { -q } else { q };
                p.slerp(q, t).normalize().to_array()
            })
            .collect();
        rotations.push(row);
        hips_out.push(hip_at[a].lerp(hip_at[c], t).to_array());
    }
    let clip = json!({
        "format": "tametsume-clip-1",
        "name": name,
        "fps": 60,
        "hits": [],
        "stops": [],
        "events": [],
        "smears": [],
        "stepped": false,
        "loop": false,
        "weapon": { "kind": "empty", "length": 0.0, "handle": 0.0 },
        "source": source,
        "bones": NAMES[..BODY],
        "rotations": rotations,
        "hips": hips_out,
    });
    Ok(clip.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_joints_offsets_and_frames() {
        let text = "HIERARCHY\nROOT Hips\n{\n OFFSET 0 90 0\n CHANNELS 6 Xposition Yposition Zposition Zrotation Xrotation Yrotation\n JOINT Spine\n {\n  OFFSET 0 10 0\n  CHANNELS 3 Zrotation Xrotation Yrotation\n  End Site\n  {\n   OFFSET 0 5 0\n  }\n }\n}\nMOTION\nFrames: 2\nFrame Time: 0.0333333\n0 90 0 0 0 0 0 0 0\n1 90 0 0 0 90 90 0 0\n";
        let b = parse(text).unwrap();
        assert_eq!(b.joints.len(), 2);
        assert_eq!(b.joints[1].parent, Some(0));
        assert_eq!(b.frames.len(), 2);
        let (at, _) = b.pose(1);
        // The hips turned 90 degrees about y carry the spine's offset along; it stays straight up.
        assert!((at[1] - Vec3::new(1.0, 100.0, 0.0)).length() < 1e-3, "{:?}", at[1]);
    }
}
