//! `tametsume film`: clips played on a real character model, as the game draws it. The clips go
//! into a copy of the model's `.glb` as animations, Blender renders the frames with the model's
//! own materials, and the frames are laid out as one strip per clip and view with the hits marked.
//! The mannequin sheet says where the joints are; this says how the pose reads on the character.

use crate::preview::Image;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// The Blender side of the job.
const SCRIPT: &str = include_str!("film.py");

/// A view to film from: yaw from in front (degrees, toward her left), pitch from level, and
/// how many metres the picture spans.
pub struct View {
    pub name: &'static str,
    pub yaw: f32,
    pub pitch: f32,
    pub span: f32,
}

/// Three quarters from her right at eye level, and the sheets' game camera: from her right side,
/// high (`preview::GAME`).
pub const VIEWS: [View; 2] = [
    View { name: "three_quarter", yaw: 60.0, pitch: 4.0, span: 2.6 },
    View { name: "game", yaw: 90.0, pitch: 36.0, span: 3.2 },
];

pub struct Options {
    /// Every how many frames to render; the hits are always in.
    pub every: usize,
    /// The Blender executable.
    pub blender: PathBuf,
    /// Columns per strip.
    pub columns: usize,
}

/// A `.glb` split into its JSON and binary chunks.
struct Glb {
    json: Value,
    bin: Vec<u8>,
}

fn read_glb(path: &Path) -> Result<Glb, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let word = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) as usize;
    if bytes.len() < 20 || &bytes[0..4] != b"glTF" {
        return Err(format!("{}: not a binary glTF (.glb)", path.display()));
    }
    let json_len = word(12);
    let json: Value = serde_json::from_slice(&bytes[20..20 + json_len]).map_err(|e| format!("{}: {e}", path.display()))?;
    let at = 20 + json_len;
    let bin = if at + 8 <= bytes.len() { bytes[at + 8..at + 8 + word(at)].to_vec() } else { Vec::new() };
    Ok(Glb { json, bin })
}

fn write_glb(glb: &Glb, path: &Path) -> Result<(), String> {
    let mut json = serde_json::to_vec(&glb.json).map_err(|e| e.to_string())?;
    while json.len() % 4 != 0 {
        json.push(b' ');
    }
    let mut bin = glb.bin.clone();
    while bin.len() % 4 != 0 {
        bin.push(0);
    }
    let total = 12 + 8 + json.len() + 8 + bin.len();
    let mut out = Vec::with_capacity(total);
    for word in [0x4654_6C67u32, 2, total as u32, json.len() as u32, 0x4E4F_534A] {
        out.extend(word.to_le_bytes());
    }
    out.extend(&json);
    out.extend((bin.len() as u32).to_le_bytes());
    out.extend(0x004E_4942u32.to_le_bytes());
    out.extend(&bin);
    std::fs::write(path, out).map_err(|e| format!("{}: {e}", path.display()))
}

impl Glb {
    /// Appends floats as a new accessor and returns its index.
    fn push(&mut self, data: &[f32], count: usize, kind: &str, bounds: Option<(f32, f32)>) -> usize {
        while self.bin.len() % 4 != 0 {
            self.bin.push(0);
        }
        let offset = self.bin.len();
        for v in data {
            self.bin.extend(v.to_le_bytes());
        }
        let views = self.json["bufferViews"].as_array_mut().unwrap();
        views.push(json!({ "buffer": 0, "byteOffset": offset, "byteLength": data.len() * 4 }));
        let view = views.len() - 1;
        let mut accessor = json!({ "bufferView": view, "componentType": 5126, "count": count, "type": kind });
        if let Some((lo, hi)) = bounds {
            accessor["min"] = json!([lo]);
            accessor["max"] = json!([hi]);
        }
        let accessors = self.json["accessors"].as_array_mut().unwrap();
        accessors.push(accessor);
        accessors.len() - 1
    }

    /// Adds a clip.json as an animation named `action`. Its turns are world turns of bones that
    /// are unturned at rest, as a VRM's are, so each node turns by its parent's inverse times its own.
    fn add_clip(&mut self, clip: &Value, action: &str) -> Result<(), String> {
        let nodes = self.json["nodes"].as_array().ok_or("the model has no nodes")?.clone();
        let index = |name: &str| nodes.iter().position(|n| n["name"].as_str() == Some(name));
        let mut parent = vec![None; nodes.len()];
        for (i, n) in nodes.iter().enumerate() {
            for c in n["children"].as_array().into_iter().flatten() {
                parent[c.as_u64().unwrap_or(0) as usize] = Some(i);
            }
        }
        let bones: Vec<String> = serde_json::from_value(clip["bones"].clone()).map_err(|e| e.to_string())?;
        let turns: Vec<Vec<[f32; 4]>> = serde_json::from_value(clip["rotations"].clone()).map_err(|e| e.to_string())?;
        let fps = clip["fps"].as_f64().unwrap_or(60.0) as f32;
        let frames = turns.len();
        if frames == 0 {
            return Err("the clip has no frames".into());
        }
        let times: Vec<f32> = (0..frames).map(|f| f as f32 / fps).collect();
        let time = self.push(&times, frames, "SCALAR", Some((0.0, times[frames - 1])));
        let quat = |q: [f32; 4]| glam::Quat::from_array(q).normalize();
        let (mut samplers, mut channels) = (Vec::new(), Vec::new());
        for (k, name) in bones.iter().enumerate() {
            let Some(node) = index(name) else { continue };
            let up = parent[node].and_then(|p| nodes[p]["name"].as_str()).and_then(|p| bones.iter().position(|b| b == p));
            let mut flat = Vec::with_capacity(frames * 4);
            for f in &turns {
                let own = quat(f[k]);
                let local = match up {
                    Some(u) => quat(f[u]).inverse() * own,
                    None => own,
                };
                flat.extend(local.to_array());
            }
            let out = self.push(&flat, frames, "VEC4", None);
            samplers.push(json!({ "input": time, "output": out, "interpolation": "LINEAR" }));
            channels.push(json!({ "sampler": samplers.len() - 1, "target": { "node": node, "path": "rotation" } }));
        }
        // Bones drawn longer or shorter than at rest (anime stretch and squash): the offset
        // from the parent scaled by the clip's length for that frame, as a player does.
        if let Some(lengths) = clip["lengths"].as_object() {
            for (name, per) in lengths {
                let Some(node) = index(name) else { continue };
                if name == "J_Bip_C_Hips" {
                    continue;
                }
                let rest: glam::Vec3 = serde_json::from_value::<[f32; 3]>(nodes[node]["translation"].clone()).map(glam::Vec3::from).unwrap_or_default();
                let per: Vec<f32> = serde_json::from_value(per.clone()).unwrap_or_default();
                let mut flat = Vec::with_capacity(frames * 3);
                for f in 0..frames {
                    flat.extend((rest * per.get(f).copied().unwrap_or(1.0)).to_array());
                }
                let out = self.push(&flat, frames, "VEC3", None);
                samplers.push(json!({ "input": time, "output": out, "interpolation": "LINEAR" }));
                channels.push(json!({ "sampler": samplers.len() - 1, "target": { "node": node, "path": "translation" } }));
            }
        }
        // The pelvis moves in shares of its own standing height.
        let hips = index("J_Bip_C_Hips").ok_or("the model has no J_Bip_C_Hips")?;
        let rest = |i: usize| -> glam::Vec3 { serde_json::from_value::<[f32; 3]>(nodes[i]["translation"].clone()).map(glam::Vec3::from).unwrap_or_default() };
        let (mut height, mut at) = (0.0, Some(hips));
        while let Some(i) = at {
            height += rest(i).y;
            at = parent[i];
        }
        let moves: Vec<[f32; 3]> = serde_json::from_value(clip["hips"].clone()).unwrap_or_default();
        let mut flat = Vec::with_capacity(frames * 3);
        for f in 0..frames {
            let d = glam::Vec3::from(moves.get(f).copied().unwrap_or_default());
            flat.extend((rest(hips) + d * height).to_array());
        }
        let out = self.push(&flat, frames, "VEC3", None);
        samplers.push(json!({ "input": time, "output": out, "interpolation": "LINEAR" }));
        channels.push(json!({ "sampler": samplers.len() - 1, "target": { "node": hips, "path": "translation" } }));
        let animations = self.json.as_object_mut().unwrap().entry("animations").or_insert(json!([]));
        let list = animations.as_array_mut().unwrap();
        list.retain(|a| a["name"].as_str() != Some(action));
        list.push(json!({ "name": action, "samplers": samplers, "channels": channels }));
        Ok(())
    }
}

fn read_png(path: &Path) -> Result<Image, String> {
    let file = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut decoder = png::Decoder::new(std::io::BufReader::new(file));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().map_err(|e| e.to_string())?;
    let mut buf = vec![0; reader.output_buffer_size().ok_or("png too large")?];
    let info = reader.next_frame(&mut buf).map_err(|e| e.to_string())?;
    let step = info.color_type.samples();
    // Grey (with or without alpha) gives its one value to all three; colour its first three.
    let rgb = buf[..info.buffer_size()].chunks(step).flat_map(|p| if step >= 3 { [p[0], p[1], p[2]] } else { [p[0]; 3] }).collect();
    Ok(Image::from_rgb(info.width as usize, info.height as usize, rgb))
}

/// Films each clip on `model` into `out`: `<clip>.film.png`, one row per view.
pub fn film(clips: &[PathBuf], model: &Path, out: &Path, options: &Options) -> Result<Value, String> {
    std::fs::create_dir_all(out).map_err(|e| format!("{}: {e}", out.display()))?;
    let mut glb = read_glb(model)?;
    let mut jobs = Vec::new();
    let mut read = Vec::new();
    for path in clips {
        let clip: Value = serde_json::from_str(&std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?)
            .map_err(|e| format!("{}: {e}", path.display()))?;
        let name = clip["name"].as_str().unwrap_or("clip").to_string();
        let action = format!("film_{name}");
        glb.add_clip(&clip, &action).map_err(|e| format!("{}: {e}", path.display()))?;
        let frames = clip["rotations"].as_array().map_or(0, Vec::len);
        let fps = clip["fps"].as_f64().unwrap_or(60.0);
        let hits: Vec<usize> = clip["hits"].as_array().into_iter().flatten().filter_map(Value::as_f64).map(|t| ((t * fps).round() as usize).min(frames.saturating_sub(1))).collect();
        let mut chosen: Vec<usize> = (0..frames).step_by(options.every.max(1)).chain(hits.iter().copied()).chain([frames.saturating_sub(1)]).collect();
        chosen.sort_unstable();
        chosen.dedup();
        let length = clip["weapon"]["length"].as_f64().unwrap_or(0.0);
        let held = clip["weapon"]["kind"].as_str().is_some_and(|k| k != "empty");
        jobs.push(json!({
            "action": action, "frames": chosen, "check": clip["check"], "point": clip["grip"]["point"],
            "length": if held { length } else { 0.0 }, "handle": clip["weapon"]["handle"].as_f64().unwrap_or(0.0),
        }));
        read.push((name, action, chosen, hits));
    }
    let stem = model.file_stem().and_then(|s| s.to_str()).unwrap_or("model");
    let filmed = out.join(format!("{stem}.film.glb"));
    write_glb(&glb, &filmed)?;
    let frames_dir = out.join(format!("{stem}.film-frames"));
    let _ = std::fs::remove_dir_all(&frames_dir);
    std::fs::create_dir_all(&frames_dir).map_err(|e| e.to_string())?;
    let (w, h) = (360usize, 480usize);
    let job = json!({
        "glb": filmed.display().to_string(), "out": frames_dir.display().to_string(), "width": w, "height": h,
        "views": VIEWS.iter().map(|v| json!({ "name": v.name, "yaw": v.yaw, "pitch": v.pitch, "span": v.span })).collect::<Vec<_>>(),
        "clips": jobs,
    });
    let job_file = frames_dir.join("job.json");
    let script = frames_dir.join("film.py");
    std::fs::write(&job_file, job.to_string()).map_err(|e| e.to_string())?;
    std::fs::write(&script, SCRIPT).map_err(|e| e.to_string())?;
    let run = std::process::Command::new(&options.blender)
        .arg("-b")
        .arg("--python")
        .arg(&script)
        .arg("--")
        .arg(&job_file)
        .output()
        .map_err(|e| format!("film needs Blender (--blender path, or TAMETSUME_BLENDER): {}: {e}", options.blender.display()))?;
    let log = String::from_utf8_lossy(&run.stdout);
    if !run.status.success() || !log.contains("film: done") {
        return Err(format!("Blender did not finish the film:\n{}{}", log.lines().rev().take(15).collect::<Vec<_>>().join("\n"), String::from_utf8_lossy(&run.stderr)));
    }
    let mut sheets = Vec::new();
    for (name, action, chosen, hits) in &read {
        // The cell keeps the middle of each render: the figure, without the empty margins.
        let (cw, ch) = (w * 2 / 3, h * 5 / 6);
        let columns = options.columns.min(chosen.len()).max(1);
        let rows_per_view = chosen.len().div_ceil(columns);
        let label = 16;
        let mut sheet = Image::blank(columns * cw, VIEWS.len() * rows_per_view * (ch + label));
        sheet.fill([255, 255, 255]);
        for (v, view) in VIEWS.iter().enumerate() {
            for (k, frame) in chosen.iter().enumerate() {
                let picture = read_png(&frames_dir.join(format!("{action}.{}.{frame:04}.png", view.name)))?;
                let (x, y) = ((k % columns) * cw, (v * rows_per_view + k / columns) * (ch + label));
                sheet.blit_part(&picture, (w - cw) / 2, (h - ch) / 2, cw, ch, x, y + label);
                let hit = hits.contains(frame);
                let text = format!("{} F{frame}{}", if k == 0 { view.name.to_uppercase() } else { String::new() }, if hit { " HIT" } else { "" });
                sheet.label(x + 4, y + 3, text.trim(), if hit { [200, 30, 30] } else { [30, 30, 40] });
            }
        }
        let file = out.join(format!("{name}.film.png"));
        sheet.save(&file)?;
        sheets.push(json!({ "clip": name, "film": file.display().to_string(), "frames": chosen, "hits": hits }));
    }
    let _ = std::fs::remove_dir_all(&frames_dir);
    Ok(json!({ "model": model.display().to_string(), "films": sheets }))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A clip goes into the model as an animation whose node turns, laid back down the bones,
    /// give the clip's own world turns, and whose pelvis moves by the clip's share of its height.
    #[test]
    fn a_clip_becomes_an_animation_of_the_model() {
        let mut glb = Glb {
            json: json!({
                "nodes": [
                    { "name": "J_Bip_C_Hips", "translation": [0.0, 0.9, 0.0], "children": [1] },
                    { "name": "J_Bip_C_Spine", "translation": [0.0, 0.1, 0.0] }
                ],
                "buffers": [{ "byteLength": 0 }], "bufferViews": [], "accessors": []
            }),
            bin: Vec::new(),
        };
        let hips = glam::Quat::from_rotation_y(0.5);
        let spine = glam::Quat::from_rotation_x(0.3) * hips;
        let clip = json!({
            "name": "t", "fps": 60, "bones": ["J_Bip_C_Hips", "J_Bip_C_Spine"],
            "rotations": [[hips.to_array(), spine.to_array()], [hips.to_array(), spine.to_array()]],
            "hips": [[0.0, -0.5, 0.0], [0.0, -0.5, 0.0]]
        });
        glb.add_clip(&clip, "film_t").unwrap();
        let animation = &glb.json["animations"][0];
        assert_eq!(animation["name"], "film_t");
        let floats = |accessor: usize| -> Vec<f32> {
            let view = glb.json["accessors"][accessor]["bufferView"].as_u64().unwrap() as usize;
            let offset = glb.json["bufferViews"][view]["byteOffset"].as_u64().unwrap() as usize;
            let length = glb.json["bufferViews"][view]["byteLength"].as_u64().unwrap() as usize;
            glb.bin[offset..offset + length].chunks(4).map(|b| f32::from_le_bytes(b.try_into().unwrap())).collect()
        };
        let output = |channel: usize| floats(animation["samplers"][channel]["output"].as_u64().unwrap() as usize);
        let local = output(1);
        let spine_local = glam::Quat::from_slice(&local[0..4]);
        assert!((hips * spine_local).angle_between(spine) < 1e-4, "the spine's turn laid back down is not the clip's");
        let moved = output(2);
        assert!((moved[1] - 0.45).abs() < 1e-5, "the pelvis stands at {} for half its height of 0.9 down", moved[1]);
    }
}
