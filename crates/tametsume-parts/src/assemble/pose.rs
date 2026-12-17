//! Posing the written model by a motion tool clip, doing the skinning here, and drawing it.

use super::body::{self, COUNT, NAMES, PARENTS};
use super::vrm::{Loaded, LoadedMesh};
use super::Rig;
use glam::{Quat, Vec2, Vec3, vec2, vec3};
use tametsume_character::mesh::{Image, Material, Mesh, Model, Part, Primitive, Surface as Look};
use tametsume_character::render::{Renderer, View};

/// A `tametsume-clip-1` file.
#[derive(Clone)]
pub struct Clip {
    pub name: String,
    pub fps: f32,
    pub hits: Vec<f32>,
    /// The hit-stop the game freezes on at each hit, seconds (clip.json `stops`): not in the frames.
    pub stops: Vec<f32>,
    /// What each hit throws on what hangs from the body as its stop ends (clip.json
    /// `accents[].secondary`): the hit's time and, by part ("hair", "cloth"), m/s in the clip's
    /// space (right, up, forward).
    pub pushes: Vec<(f32, Vec<(String, Vec3)>)>,
    /// The camera shake each hit or landing asks for (clip.json `accents[].shake`): its time, its
    /// stop, the way it shakes (right, up, forward), metres, decay seconds and rate.
    pub shakes: Vec<(f32, f32, Vec3, f32, f32, f32)>,
    /// Per frame, the turn of each bone away from the T-pose (`NAMES` order).
    pub rotations: Vec<[Quat; COUNT]>,
    /// Hips offset from rest, in units of the rest hips height.
    pub hips: Vec<Vec3>,
    /// Right wrist and blade direction the tool computed.
    pub check: Vec<[f32; 6]>,
    /// How the weapon sits in the right hand, in the hand's own frame: point and edge.
    pub grip: Option<(Vec3, Vec3)>,
    /// The way the edge faces in each frame, as the tool means it.
    pub edge: Vec<Vec3>,
    /// The weapon the clip was compiled for: grip to tip and grip to butt, metres.
    pub held: Option<(f32, f32)>,
    /// Per frame, each bone's offset from its parent as a multiple of its rest length (clip.json
    /// `lengths`: anime squash and stretch); 1 for a bone the clip does not name.
    pub lengths: Vec<[f32; COUNT]>,
}

impl Clip {
    pub fn parse(text: &str) -> Result<Clip, String> {
        let v: serde_json::Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
        if v["format"] != "tametsume-clip-1" {
            return Err("not a tametsume-clip-1 file".into());
        }
        let names: Vec<&str> = v["bones"].as_array().ok_or("no `bones`")?.iter().filter_map(|b| b.as_str()).collect();
        let slot: Vec<Option<usize>> = names.iter().map(|n| NAMES.iter().position(|m| m == n)).collect();
        let numbers = |value: &serde_json::Value| -> Vec<f32> { value.as_array().map_or(Vec::new(), |a| a.iter().filter_map(|x| x.as_f64()).map(|x| x as f32).collect()) };
        let mut rotations = Vec::new();
        for frame in v["rotations"].as_array().ok_or("no `rotations`")? {
            let mut row = [Quat::IDENTITY; COUNT];
            for (i, q) in frame.as_array().ok_or("a frame is not a list")?.iter().enumerate() {
                let q = numbers(q);
                if let (Some(Some(at)), 4) = (slot.get(i), q.len()) {
                    row[*at] = Quat::from_xyzw(q[0], q[1], q[2], q[3]).normalize();
                }
            }
            rotations.push(row);
        }
        let triple = |value: &serde_json::Value| -> Vec<Vec3> { value.as_array().map_or(Vec::new(), |a| a.iter().map(|t| { let t = numbers(t); Vec3::new(t[0], t[1], t[2]) }).collect()) };
        let hips = triple(&v["hips"]);
        let edge = triple(&v["edge"]);
        let one = |value: &serde_json::Value| { let t = numbers(value); (t.len() == 3).then(|| Vec3::new(t[0], t[1], t[2]).normalize_or_zero()).filter(|d| *d != Vec3::ZERO) };
        let grip = one(&v["grip"]["point"]).zip(one(&v["grip"]["edge"]));
        let held = v["weapon"]["length"].as_f64().zip(v["weapon"]["handle"].as_f64()).map(|(a, b)| (a as f32, b as f32));
        let check: Vec<[f32; 6]> = v["check"].as_array().map_or(Vec::new(), |a| a.iter().map(|c| { let c = numbers(c); std::array::from_fn(|k| c.get(k).copied().unwrap_or(0.0)) }).collect());
        if rotations.is_empty() || hips.len() != rotations.len() {
            return Err("the clip has no frames, or `hips` and `rotations` differ in length".into());
        }
        // The hips are placed by `hips`, as a player places them: their length is not read.
        let mut lengths = vec![[1.0f32; COUNT]; rotations.len()];
        if let Some(named) = v["lengths"].as_object() {
            for (name, per) in named {
                let Some(at) = NAMES.iter().position(|m| m == name).filter(|&at| PARENTS[at] >= 0) else { continue };
                for (row, k) in lengths.iter_mut().zip(numbers(per)) {
                    row[at] = k;
                }
            }
        }
        Ok(Clip {
            name: v["name"].as_str().unwrap_or("clip").to_string(),
            fps: v["fps"].as_f64().unwrap_or(60.0) as f32,
            hits: numbers(&v["hits"]),
            stops: numbers(&v["stops"]),
            shakes: v["accents"].as_array().into_iter().flatten().filter_map(|a| {
                let s = &a["shake"];
                let d = &s["direction"];
                Some((
                    a["t"].as_f64()? as f32,
                    a["stop"].as_f64().unwrap_or(0.0) as f32,
                    Vec3::new(d[0].as_f64()? as f32, d[1].as_f64()? as f32, d[2].as_f64()? as f32),
                    s["amplitude_m"].as_f64()? as f32,
                    s["decay_s"].as_f64()? as f32,
                    s["hz"].as_f64()? as f32,
                ))
            }).collect(),
            pushes: v["accents"].as_array().into_iter().flatten().filter_map(|a| {
                let s = &a["secondary"];
                let t = a["t"].as_f64()? as f32;
                let vec = |v: &serde_json::Value| Some(Vec3::new(v[0].as_f64()? as f32, v[1].as_f64()? as f32, v[2].as_f64()? as f32));
                let parts: Vec<(String, Vec3)> = match s["parts"].as_object() {
                    Some(m) => m.iter().filter_map(|(k, v)| Some((k.clone(), vec(v)?))).collect(),
                    None => ["hair", "cloth", "scabbard"].iter().filter_map(|k| Some((k.to_string(), vec(&s["velocity"])?))).collect(),
                };
                Some((t, parts))
            }).collect(),
            rotations,
            hips,
            check,
            grip,
            edge,
            held,
            lengths,
        })
    }
}

/// Where each bone is in a frame.
pub struct Pose {
    pub position: [Vec3; COUNT],
    pub rotation: [Quat; COUNT],
}

pub fn forward(rest: &[Vec3; COUNT], clip: &Clip, frame: usize) -> Pose {
    let rotation = clip.rotations[frame];
    let mut position = [Vec3::ZERO; COUNT];
    for i in 0..COUNT {
        position[i] = match PARENTS[i] {
            -1 => rest[i] + clip.hips[frame] * rest[i].y,
            p => position[p as usize] + rotation[p as usize] * (rest[i] - rest[p as usize]) * clip.lengths.get(frame).map_or(1.0, |l| l[i]),
        };
    }
    Pose { position, rotation }
}

/// A vertex carried by its bones: each bone's turn about its own joint, blended by weight.
pub fn skin_vertex(rest: &[Vec3; COUNT], pose: &Pose, joints: [usize; 4], weights: [f32; 4], p: Vec3, n: Vec3) -> (Vec3, Vec3) {
    let (mut at, mut direction) = (Vec3::ZERO, Vec3::ZERO);
    for k in 0..4 {
        let (b, w) = (joints[k], weights[k]);
        if w <= 0.0 {
            continue;
        }
        // A helper bone of the native file (`body::HELPERS`), turned as the file's animation turns it.
        let (from, at_joint, turn) = match b {
            b if b < COUNT => (rest[b], pose.position[b], pose.rotation[b]),
            b if b < COUNT + body::HELPERS.len() => {
                let h = &body::HELPERS[b - COUNT];
                (rest[h.joint], pose.position[h.joint], body::helper_turn(h, rest, &pose.rotation))
            }
            _ => continue,
        };
        at += (at_joint + turn * (p - from)) * w;
        direction += turn * n * w;
    }
    (at, direction.normalize_or(Vec3::Y))
}

pub fn skin_mesh(rest: &[Vec3; COUNT], pose: &Pose, mesh: &LoadedMesh) -> (Vec<Vec3>, Vec<Vec3>) {
    if !mesh.skinned {
        return (mesh.positions.clone(), mesh.normals.clone());
    }
    (0..mesh.positions.len())
        .map(|i| skin_vertex(rest, pose, mesh.joints[i], mesh.weights[i], mesh.positions[i], mesh.normals[i]))
        .unzip()
}

/// Every mesh posed for frame `frame` of a clip, with the swinging bones (`track`, from
/// `swing::track`) swung as a game's spring bones would.
pub fn posed_meshes(loaded: &Loaded, rest: &[Vec3; COUNT], pose: &Pose, track: &[Vec<Quat>], frame: usize) -> Vec<(Vec<Vec3>, Vec<Vec3>)> {
    let mut meshes: Vec<_> = loaded.meshes.iter().map(|m| skin_mesh(rest, pose, m)).collect();
    let turns: Vec<Quat> = track.iter().map(|t| t.get(frame).copied().unwrap_or(Quat::IDENTITY)).collect();
    super::swing::apply(loaded, rest, pose, &turns, &mut meshes);
    meshes
}

// ---- Drawing -----------------------------------------------------------------------------------

const SCALE: f32 = 2.5;
const W: usize = 230;
const H: usize = 400;

fn turned(v: Vec3) -> Vec3 {
    vec3(-v.x, v.y, -v.z) * SCALE
}

/// A point of the file in the space pictures are drawn in.
pub(super) fn turned_point(v: Vec3) -> Vec3 {
    turned(v)
}

/// Where a point of the file falls in a picture drawn with `view`.
pub(super) fn screen_point(view: &View, p: Vec3) -> Vec2 {
    on_screen(view, p)
}

fn render_model(rig: &Rig, loaded: &Loaded, posed: &[(Vec<Vec3>, Vec<Vec3>)], stick: Option<[Vec3; 3]>) -> Model {
    let mut model = Model {
        primitives: Vec::new(),
        expressions: Vec::new(),
        materials: rig.materials.iter().map(|m| Material { outline_width: m.outline_width * SCALE, ..*m }).collect(),
        textures: rig.textures.clone(),
        toony: rig.toony,
        shift: rig.shift,
        scale: 1.0,
    };
    for (i, ((positions, normals), mesh)) in posed.iter().zip(&loaded.meshes).enumerate() {
        let mut m = Mesh::default();
        for (k, (p, n)) in positions.iter().zip(normals).enumerate() {
            let v = m.push(turned(*p), mesh.uvs[k], rig.surfaces[i].outline[k]);
            m.normals[v as usize] = vec3(-n.x, n.y, -n.z);
        }
        m.indices = mesh.indices.clone();
        model.primitives.push(Primitive { part: Part::Face, group: "mesh", mesh: m, material: mesh.material });
    }
    if let Some([pommel, grip, tip]) = stick {
        let at = model.textures.len();
        model.textures.push(("lit", Image::new(4, 4, [150, 155, 170])));
        model.textures.push(("shade", Image::new(4, 4, [80, 84, 100])));
        model.materials.push(Material { name: "stick", lit: at, shade: at + 1, outline_color: [30, 30, 40], outline_width: 0.004, double_sided: true, outline_mask: None, surface: Look::default() });
        let axis = (tip - pommel).normalize_or(Vec3::Z);
        let a = axis.cross(Vec3::Y).normalize_or(Vec3::X) * 0.011;
        let b = axis.cross(a).normalize_or(Vec3::Y) * 0.004;
        let mut m = Mesh::default();
        let ends = [pommel, grip, tip];
        let corners = [a + b, a - b, -a - b, -a + b];
        let mut ring = Vec::new();
        for e in ends {
            for c in corners {
                ring.push(m.push(turned(e + c), glam::Vec2::ZERO, 1.0));
            }
        }
        for s in 0..2 {
            for k in 0..4 {
                let (p, q) = (ring[s * 4 + k], ring[s * 4 + (k + 1) % 4]);
                m.indices.extend([p, q, q + 4, p, q + 4, p + 4]);
            }
        }
        m.smooth_normals();
        model.primitives.push(Primitive { part: Part::Outfit, group: "stick", mesh: m, material: model.materials.len() - 1 });
    }
    model
}

fn bounds(points: impl Iterator<Item = Vec3>) -> (Vec3, Vec3) {
    points.fold((Vec3::MAX, Vec3::MIN), |(l, h), p| (l.min(p), h.max(p)))
}

pub(super) fn look(low: Vec3, high: Vec3, yaw: f32, width: usize, height: usize) -> View {
    let (a, b) = (turned(low), turned(high));
    let (centre, size) = ((a + b) / 2.0, (a - b).abs());
    let (sin, cos) = yaw.to_radians().sin_cos();
    let across = size.x * cos.abs() + size.z * sin.abs();
    let half = (size.y / 2.0).max(across / 2.0 * height as f32 / width as f32) * 1.08;
    View { target: centre, half, light: (-55.0, 25.0), ..View::face(yaw, width, height) }
}

/// Where a model-space point falls in a picture drawn with `view` (as the renderer projects).
fn on_screen(view: &View, p: Vec3) -> Vec2 {
    let camera = glam::Mat3::from_rotation_x(view.pitch.to_radians()) * glam::Mat3::from_rotation_y(-view.yaw.to_radians());
    let q = camera * (turned(p) - view.target);
    let distance = 8.0;
    let focal = view.height as f32 / 2.0 / view.half * distance;
    let depth = (distance - q.z).max(0.1);
    vec2(view.width as f32 / 2.0 + q.x * focal / depth, view.height as f32 / 2.0 - q.y * focal / depth)
}

/// A thick arrow from `from` to `to`, drawn over a picture placed at `x0`.
fn arrow(image: &mut Image, view: &View, x0: usize, from: Vec3, to: Vec3, color: [u8; 3]) {
    let (a, b) = (on_screen(view, from), on_screen(view, to));
    let side = (b - a).perp().normalize_or_zero();
    let back = (a - b).normalize_or_zero();
    let mut put = |p: Vec2| {
        for dx in -2..=2 {
            for dy in -2..=2 {
                let (x, y) = (p.x as i32 + dx, p.y as i32 + dy);
                if x >= 0 && y >= 0 && (x as usize) < view.width && (y as usize) < image.height {
                    image.put(x0 + x as usize, y as usize, color);
                }
            }
        }
    };
    let line = |put: &mut dyn FnMut(Vec2), p: Vec2, q: Vec2| {
        let n = (p.distance(q) as usize).max(1);
        for i in 0..=n {
            put(p.lerp(q, i as f32 / n as f32));
        }
    };
    line(&mut put, a, b);
    line(&mut put, b, b + (back + side * 0.6) * 18.0);
    line(&mut put, b, b + (back - side * 0.6) * 18.0);
}

/// Frames worth looking at: the start, the run-up, the hit, what follows and the end.
pub fn chosen_frames(clip: &Clip) -> Vec<usize> {
    let last = clip.rotations.len() - 1;
    let hit = clip.hits.first().map_or(last / 2, |t| ((t * clip.fps).round() as usize).min(last));
    let mut frames = vec![0, hit / 2, hit, hit + (last - hit) / 3, hit + 2 * (last - hit) / 3, last];
    frames.dedup();
    frames
}

/// Whether the file holds its own weapon in the right hand.
pub fn holds_weapon(loaded: &Loaded) -> bool {
    loaded.meshes.iter().any(|m| m.name.starts_with("weapon_") && m.joints.iter().any(|j| j[0] == body::R_HAND))
}

/// Where the weapon lies in a frame: pommel, grip and tip, from the tool's own numbers. A grey
/// stand-in for a model without a weapon of its own; `None` when the file draws the real one.
fn blade_of(loaded: &Loaded, rest: &[Vec3; COUNT], clip: &Clip, frame: usize, pose: &Pose) -> Option<[Vec3; 3]> {
    if holds_weapon(loaded) {
        return None;
    }
    let c = clip.check.get(frame)?;
    let knuckle = rest[body::finger(1, 2, 0)].x - rest[body::R_HAND].x;
    let palm = vec3(knuckle * 1.04, -knuckle.abs() * 0.31, 0.0);
    let grip = vec3(c[0], c[1], c[2]) + pose.rotation[body::R_HAND] * palm;
    let along = vec3(c[3], c[4], c[5]);
    Some([grip - along * 0.2, grip, grip + along * 0.9])
}

/// One frame looked at closely: the box `focus` (low, high corners, in the file's space) seen from
/// `yaw` degrees, drawn `width` by `height` pixels. For looking at one place on one frame.
pub fn detail(rig: &Rig, loaded: &Loaded, clip: &Clip, frame: usize, focus: (Vec3, Vec3), yaw: f32, width: usize, height: usize) -> Result<Image, String> {
    detail_from(rig, loaded, clip, frame, focus, (yaw, 0.0), width, height)
}

/// The same, the camera also looking down `pitch` degrees (`(yaw, pitch)`); 90 looks straight down.
pub fn detail_from(rig: &Rig, loaded: &Loaded, clip: &Clip, frame: usize, focus: (Vec3, Vec3), (yaw, pitch): (f32, f32), width: usize, height: usize) -> Result<Image, String> {
    let rest = loaded.rest().ok_or("the written model lacks bones; no picture")?;
    let pose = forward(&rest, clip, frame);
    let meshes = posed_meshes(loaded, &rest, &pose, &super::swing::track(loaded, clip), frame);
    let model = render_model(rig, loaded, &meshes, blade_of(loaded, &rest, clip, frame, &pose));
    let mut view = look(focus.0, focus.1, yaw, width, height);
    view.pitch = pitch;
    Ok(Renderer::new(&model).picture(&view))
}

/// The rest pose with the right hand closed: the four fingers curled by `curl` (0 open, 1 a
/// fist round a grip) and the thumb laid over them.
pub fn grip_pose(rest: &[Vec3; COUNT], curl: f32) -> Pose {
    let mut rotation = [Quat::IDENTITY; COUNT];
    for digit in 0..5 {
        // Turns at the three knuckles, degrees, each on top of the one before.
        let (angles, axis) = if digit == 0 {
            ([25.0f32, 30.0, 30.0], -Vec3::X)
        } else {
            ([80.0f32, 95.0, 55.0], -Vec3::Z)
        };
        let mut total = 0.0;
        for (k, a) in angles.iter().enumerate() {
            total += a * curl;
            rotation[body::finger(1, digit, k)] = Quat::from_axis_angle(axis, total.to_radians());
        }
    }
    let mut position = [Vec3::ZERO; COUNT];
    for i in 0..COUNT {
        position[i] = match PARENTS[i] {
            -1 => rest[i],
            p => position[p as usize] + rotation[p as usize] * (rest[i] - rest[p as usize]),
        };
    }
    Pose { position, rotation }
}

/// Close-ups of the right hand at rest: open (top row) and closed round a sword's grip (bottom
/// row), from the front, from above at three quarters, from the back of the hand and the palm.
pub fn hand_closeups(rig: &Rig, loaded: &Loaded) -> Result<Image, String> {
    let rest = loaded.rest().ok_or("the written model lacks bones; no picture")?;
    let hand = rest[body::R_HAND];
    let knuckles = (1..5).map(|d| rest[body::finger(1, d, 0)]).sum::<Vec3>() / 4.0;
    let size = hand.distance(rest[body::finger(1, 2, 0)]) / 0.067;
    let (w, h) = (300, 260);
    let mut sheet = Image::new(4 * (w + 2), 2 * (h + 2), [196, 199, 210]);
    let focus = (hand - vec3(0.05, 0.08, 0.10), hand + vec3(0.20, 0.08, 0.10));
    for (row, curl) in [0.0f32, 1.0].into_iter().enumerate() {
        let pose = grip_pose(&rest, curl);
        let meshes: Vec<_> = loaded.meshes.iter().map(|m| skin_mesh(&rest, &pose, m)).collect();
        // A grip across the closed fingers, the blade forward.
        let stick = (curl > 0.0).then(|| {
            let grip = knuckles + vec3(0.012, -0.024, 0.0) * size;
            [grip + Vec3::Z * 0.12, grip, grip - Vec3::Z * 0.5]
        });
        let model = render_model(rig, loaded, &meshes, stick);
        let renderer = Renderer::new(&model);
        for (column, (yaw, pitch)) in [(0.0f32, 0.0f32), (-35.0, 40.0), (0.0, 85.0), (0.0, -80.0)].into_iter().enumerate() {
            let mut view = look(focus.0, focus.1, yaw, w, h);
            view.pitch = pitch;
            sheet.blit(&renderer.picture(&view), column * (w + 2), row * (h + 2));
        }
    }
    Ok(sheet)
}

/// The box the rest views are framed to: the body's height and depth, and no wider than the
/// trunk and legs. A T-pose's arms run off the picture rather than shrink the figure.
pub fn rest_frame(points: impl Iterator<Item = Vec3>) -> (Vec3, Vec3) {
    let (low, high) = bounds(points);
    (vec3(-0.34, low.y - 0.02, low.z - 0.02), vec3(0.34, high.y + 0.02, high.z + 0.02))
}

/// The pose the shoes ask for, if any: the feet pitched about the character's right axis and
/// the figure lifted.
fn stance_of(rig: &Rig, rest: &[Vec3; COUNT]) -> Option<Pose> {
    let s = rig.notes.get("stance").filter(|s| s.is_object())?;
    let number = |key: &str| s[key].as_f64().unwrap_or(0.0) as f32;
    let (foot, toes) = (number("foot_deg").to_radians(), number("toes_deg").to_radians());
    let mut rotation = [Quat::IDENTITY; COUNT];
    for (f, t) in [(body::L_FOOT, body::L_TOE), (body::R_FOOT, body::R_TOE)] {
        rotation[f] = Quat::from_rotation_x(foot);
        rotation[t] = Quat::from_rotation_x(foot + toes);
    }
    let mut position = [Vec3::ZERO; COUNT];
    for i in 0..COUNT {
        position[i] = match PARENTS[i] {
            -1 => rest[i] + Vec3::Y * number("rise_m"),
            p => position[p as usize] + rotation[p as usize] * (rest[i] - rest[p as usize]),
        };
    }
    Some(Pose { position, rotation })
}

/// A sheet: the model at rest from four sides and close up, and for each clip six frames from
/// the front and from the side. A model without a weapon of its own gets a grey bar where the tool
/// says one is held.
pub fn sheet(rig: &Rig, loaded: &Loaded, clips: &[Clip]) -> Result<Image, String> {
    let rest = loaded.rest().ok_or("the written model lacks bones; no sheet")?;
    if loaded.meshes.len() != rig.surfaces.iter().filter(|s| !s.indices.is_empty()).count() {
        return Err("the written file and the model disagree on the meshes".into());
    }
    let columns = 9;
    let rows = 1 + 2 * clips.len();
    let mut sheet = Image::new(columns * (W + 2), rows * (H + 2), [196, 199, 210]);
    // Standing as the shoes ask: heels pitch the feet and lift the figure.
    let at_rest: Vec<(Vec<Vec3>, Vec<Vec3>)> = match stance_of(rig, &rest) {
        Some(stood) => loaded.meshes.iter().map(|m| skin_mesh(&rest, &stood, m)).collect(),
        None => loaded.meshes.iter().map(|m| (m.positions.clone(), m.normals.clone())).collect(),
    };
    let still = render_model(rig, loaded, &at_rest, None);
    let renderer = Renderer::new(&still);
    // The neck's close-ups without the hair over it, nor the arm held out toward the camera.
    let bare: Vec<(Vec<Vec3>, Vec<Vec3>)> = at_rest
        .iter()
        .zip(&rig.surfaces)
        .map(|(m, s)| if s.name.starts_with("hair") { (Vec::new(), Vec::new()) } else { m.clone() })
        .collect();
    let mut shorn = render_model(rig, loaded, &bare, None);
    shorn.primitives.retain(|p| !p.mesh.positions.is_empty());
    let neck_view = Renderer::new(&shorn);
    let (_, high) = bounds(at_rest.iter().flat_map(|m| m.0.iter().copied()));
    let whole = rest_frame(at_rest.iter().flat_map(|m| m.0.iter().copied()));
    let neck = rest[body::NECK];
    let hand = rest[body::R_HAND];
    let close = [
        (whole, 0.0), (whole, 35.0), (whole, 90.0), (whole, 180.0),
        ((vec3(-0.30, neck.y - 0.22, -0.2), vec3(0.30, high.y, 0.2)), 25.0),
        ((hand - vec3(0.12, 0.14, 0.14), hand + vec3(0.28, 0.14, 0.14)), 0.0),
        // The neck from the side and from behind, where it joins the head: a neck too thick for
        // the skull shows here first, as a lump behind the ear and a column up the back.
        ((vec3(-0.2, neck.y - 0.16, -0.2), vec3(0.2, high.y, 0.2)), 90.0),
        ((vec3(-0.2, neck.y - 0.16, -0.2), vec3(0.2, high.y, 0.2)), 145.0),
    ];
    for (column, ((l, h), yaw)) in close.into_iter().enumerate() {
        let by = if column >= 6 { &neck_view } else { &renderer };
        sheet.blit(&by.picture(&look(l, h, yaw, W, H)), column * (W + 2), 0);
    }
    // The game's camera: high and far, the figure about 150 pixels tall, seen from above.
    let mut game = look(whole.0, whole.1, 20.0, 100, 160);
    game.pitch = 35.0;
    sheet.blit(&renderer.picture(&game), 8 * (W + 2) + 10, 10);
    for (number, clip) in clips.iter().enumerate() {
        let frames = chosen_frames(clip);
        let poses: Vec<Pose> = frames.iter().map(|&f| forward(&rest, clip, f)).collect();
        let track = super::swing::track(loaded, clip);
        let skinned: Vec<Vec<(Vec<Vec3>, Vec<Vec3>)>> = poses.iter().zip(&frames).map(|(p, &f)| posed_meshes(loaded, &rest, p, &track, f)).collect();
        let (low, high) = bounds(skinned.iter().flat_map(|f| f.iter().flat_map(|m| m.0.iter().copied())));
        let (low, high) = (low - Vec3::splat(0.05), high + Vec3::splat(0.05));
        for (column, ((&frame, pose), meshes)) in frames.iter().zip(&poses).zip(&skinned).enumerate() {
            let model = render_model(rig, loaded, meshes, blade_of(loaded, &rest, clip, frame, pose));
            let renderer = Renderer::new(&model);
            for (k, yaw) in [0.0, 90.0].into_iter().enumerate() {
                sheet.blit(&renderer.picture(&look(low, high, yaw, W, H)), column * (W + 2), (1 + 2 * number + k) * (H + 2));
            }
        }
    }
    Ok(sheet)
}

/// Every frame of `clip` as a film still, written `dir/NNNNN.png` from `first` on: the figure from
/// three quarters in front, followed at the hips, beside the game's high camera. Returns how
/// many were written.
pub fn film(rig: &Rig, loaded: &Loaded, clip: &Clip, dir: &std::path::Path, first: usize) -> Result<usize, String> {
    let all: Vec<usize> = (0..clip.rotations.len()).collect();
    film_frames(rig, loaded, clip, dir, first, &all, false)
}

/// The clip as a game plays it, written `dir/NNNNN.png` from 0: each hit held for its stop
/// (`shown_frames`) and the game camera shaken as the hits ask (`shake_at`). Returns how many
/// were written.
pub fn film_played(rig: &Rig, loaded: &Loaded, clip: &Clip, dir: &std::path::Path) -> Result<usize, String> {
    film_frames(rig, loaded, clip, dir, 0, &shown_frames(clip), true)
}

fn film_frames(rig: &Rig, loaded: &Loaded, clip: &Clip, dir: &std::path::Path, first: usize, shown: &[usize], shaken: bool) -> Result<usize, String> {
    let rest = loaded.rest().ok_or("the written model lacks bones; no film")?;
    let track = super::swing::track(loaded, clip);
    for (k, &frame) in shown.iter().enumerate() {
        let pose = forward(&rest, clip, frame);
        let meshes = posed_meshes(loaded, &rest, &pose, &track, frame);
        let model = render_model(rig, loaded, &meshes, blade_of(loaded, &rest, clip, frame, &pose));
        let renderer = Renderer::new(&model);
        let h = pose.position[body::HIPS];
        let box_ = (vec3(h.x - 0.95, -0.05, h.z - 0.95), vec3(h.x + 0.95, 1.95, h.z + 0.95));
        let mut still = Image::new(1280, 720, [40, 44, 56]);
        still.blit(&renderer.picture(&look(box_.0, box_.1, 30.0, 720, 720)), 0, 0);
        let mut game = look(box_.0 - vec3(0.6, 0.0, 0.6), box_.1 + vec3(0.6, 0.0, 0.6), -35.0, 560, 720);
        game.pitch = 35.0;
        if shaken {
            game.target += turned(shake_at(clip, k as f32 / clip.fps));
        }
        still.blit(&renderer.picture(&game), 720, 0);
        if std::env::var("TAMETSUME_FILM_MARKS").is_ok() {
            // The blade's cutting edge (green, from the skinned edge band) and the way its middle
            // travels across the blade (yellow), on both views.
            let posed = |f: usize| -> Option<(Vec3, Vec3, Vec3)> {
                let pose = forward(&rest, clip, f);
                let blades: Vec<(&LoadedMesh, Vec<Vec3>)> = super::check::blade_meshes(loaded).into_iter().map(|m| (m, skin_mesh(&rest, &pose, m).0)).collect();
                let (tip, bow, band) = super::check::blade_sides(&blades, pose.position[body::R_HAND])?;
                let hand = pose.position[body::R_HAND];
                Some((hand.lerp(tip, 0.6), (tip - hand).normalize_or_zero(), band.or(bow)?))
            };
            if let Some((mid, axis, edge)) = posed(frame) {
                let travel = frame.checked_sub(1).and_then(posed).map(|(before, _, _)| mid - before).map(|m| m - axis * m.dot(axis)).filter(|m| m.length() > 0.004);
                let views = [(look(box_.0, box_.1, 30.0, 720, 720), 0usize), (game, 720usize)];
                for (view, x0) in views {
                    let mut marks = vec![(edge, [40u8, 220, 60])];
                    if let Some(t) = travel {
                        marks.push((t.normalize(), [250, 210, 30]));
                    }
                    for (way, color) in marks {
                        arrow(&mut still, &view, x0, mid, mid + way * 0.3, color);
                    }
                }
            }
        }
        std::fs::write(dir.join(format!("{:05}.png", first + k)), still.png()?).map_err(|e| e.to_string())?;
    }
    Ok(shown.len())
}

/// The frames a game shows of a clip, hit-stops included: each hit frame is held for its stop
/// (the body and every spring caught where the stop found them, as `TametsumeSprings` holds
/// them), and the clip goes on from there with the speed it had.
pub fn shown_frames(clip: &Clip) -> Vec<usize> {
    let n = clip.rotations.len();
    let mut out: Vec<usize> = (0..n).collect();
    let mut held: Vec<(usize, usize)> = clip
        .hits
        .iter()
        .zip(&clip.stops)
        .map(|(t, s)| (((t * clip.fps).round() as usize).min(n.saturating_sub(1)), (s * clip.fps).round() as usize))
        .filter(|&(_, k)| k > 0)
        .collect();
    held.sort_unstable();
    for (frame, k) in held.into_iter().rev() {
        out.splice(frame..frame, std::iter::repeat(frame).take(k));
    }
    out
}

/// The push on a part (`hair`, `cloth`) at clip time `t`, in the model's space (forward is -z):
/// each hit's thrown velocity from the end of its stop, fading over 0.1 s, as
/// `TametsumeClip.secondary_push` gives a game. The film holds the hit for the stop, so the stop
/// is not on the clip's clock and the push starts at the hit.
pub fn push_on(clip: &Clip, part: &str, t: f32) -> Vec3 {
    let mut out = Vec3::ZERO;
    for (at, parts) in &clip.pushes {
        let since = t - at;
        if since < 0.0 {
            continue;
        }
        for (name, v) in parts {
            if name == part {
                out += Vec3::new(v.x, v.y, -v.z) * (-since / 0.1).exp();
            }
        }
    }
    out
}

/// The camera offset the hits ask for at `played` seconds (hit-stops included), in the model's
/// space: each starts on its hit and shakes through the stop, as `TametsumeClip.shake` gives a game.
pub fn shake_at(clip: &Clip, played: f32) -> Vec3 {
    let mut out = Vec3::ZERO;
    for &(t, _, d, amplitude, decay, hz) in &clip.shakes {
        let held: f32 = clip.shakes.iter().filter(|o| o.0 < t).map(|o| o.1).sum();
        let since = played - (t + held);
        if since < 0.0 || decay <= 0.0 {
            continue;
        }
        out += Vec3::new(d.x, d.y, -d.z) * (amplitude * (-since / decay).exp() * (std::f32::consts::TAU * hz * since).cos());
    }
    out
}
