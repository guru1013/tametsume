//! An opt-in record of runs, kept for learning to estimate parameters from art later. Off
//! unless a log directory is given, because other people's art must not be collected unasked.
//!
//! `<dir>/runs/<run id>/run.json` plus the renders; reference pictures are copied once into
//! `<dir>/refs/`. Nothing is ever overwritten or removed. Format changes raise [`SCHEMA`].

use crate::matching::{Matched, Reference};
use crate::mesh::Image;
use crate::registry::Character;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// Version of `run.json`. Parameter names are those of `registry::PARAMS` at the commit.
pub const SCHEMA: u32 = 1;

/// SHA-256, in hex.
pub fn sha256(data: &[u8]) -> String {
    let mut h: [u32; 8] = [0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19];
    // The round constants: fractional parts of the cube roots of the first 64 primes.
    let primes = (2u32..).filter(|n| (2..*n).all(|d| n % d != 0)).take(64);
    let k: Vec<u32> = primes.map(|p| ((p as f64).cbrt().fract() * 4_294_967_296.0) as u32).collect();
    let mut message = data.to_vec();
    message.push(0x80);
    while message.len() % 64 != 56 {
        message.push(0);
    }
    message.extend(((data.len() as u64) * 8).to_be_bytes());
    for block in message.chunks(64) {
        let mut w = [0u32; 64];
        for (i, word) in block.chunks(4).enumerate() {
            w[i] = u32::from_be_bytes(word.try_into().expect("four bytes"));
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let mut v = h;
        for i in 0..64 {
            let [a, b, c, d, e, f, g, last] = v;
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let t1 = last.wrapping_add(s1).wrapping_add((e & f) ^ (!e & g)).wrapping_add(k[i]).wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let t2 = s0.wrapping_add((a & b) ^ (a & c) ^ (b & c));
            v = [t1.wrapping_add(t2), a, b, c, d.wrapping_add(t1), e, f, g];
        }
        for (h, v) in h.iter_mut().zip(v) {
            *h = h.wrapping_add(v);
        }
    }
    h.iter().map(|v| format!("{v:08x}")).collect()
}

/// UTC as `YYYYMMDDTHHMMSS.mmmZ`.
fn now() -> String {
    let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    let seconds = since.as_secs() as i64;
    // Days since 1970-01-01 to a calendar date (Howard Hinnant's algorithm).
    let z = seconds / 86400 + 719468;
    let era = z / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (day, month) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    let year = yoe + era * 400 + i64::from(month <= 2);
    let t = seconds % 86400;
    format!("{year:04}{month:02}{day:02}T{:02}{:02}{:02}.{:03}Z", t / 3600, t / 60 % 60, t % 60, since.subsec_millis())
}

/// A new, empty run folder.
fn folder(log: &Path, tool: &str, name: &str, time: &str) -> Result<(String, PathBuf), String> {
    let runs = log.join("runs");
    std::fs::create_dir_all(&runs).map_err(|e| format!("{}: {e}", runs.display()))?;
    for n in 0..1000 {
        let id = if n == 0 { format!("{time}_{tool}_{name}") } else { format!("{time}_{tool}_{name}_{n}") };
        match std::fs::create_dir(runs.join(&id)) {
            Ok(()) => return Ok((id.clone(), runs.join(id))),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(format!("{}: {e}", runs.display())),
        }
    }
    Err("cannot make a run folder".into())
}

/// The newest earlier run of the same character.
fn previous(log: &Path, name: &str, except: &str) -> Option<String> {
    let mut ids: Vec<String> = std::fs::read_dir(log.join("runs"))
        .ok()?
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter(|id| id != except)
        .collect();
    ids.sort();
    ids.into_iter().rev().find(|id| {
        std::fs::read_to_string(log.join("runs").join(id).join("run.json"))
            .ok()
            .and_then(|t| serde_json::from_str::<Value>(&t).ok())
            .is_some_and(|run| run["name"] == name)
    })
}

/// Copy a picture into `refs/` unless the same bytes are there already.
fn keep_picture(log: &Path, path: &Path) -> Result<(String, String), String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let hash = sha256(&bytes);
    let refs = log.join("refs");
    std::fs::create_dir_all(&refs).map_err(|e| e.to_string())?;
    let there = std::fs::read_dir(&refs).map_err(|e| e.to_string())?.filter_map(Result::ok).find(|entry| {
        entry.metadata().is_ok_and(|m| m.len() == bytes.len() as u64) && std::fs::read(entry.path()).is_ok_and(|b| b == bytes)
    });
    let file = match there {
        Some(entry) => entry.file_name().to_string_lossy().into_owned(),
        None => {
            let file = format!("{}.png", &hash[..16]);
            std::fs::write(refs.join(&file), &bytes).map_err(|e| e.to_string())?;
            file
        }
    };
    Ok((hash, format!("refs/{file}")))
}

fn character_json(text: &str) -> Value {
    match Character::parse(text) {
        Ok(c) => json!({ "name": c.name, "parameters": c.resolved(), "given": c.given,
            "strands": c.strands.iter().map(|s| s.points.clone()).collect::<Vec<_>>() }),
        Err(error) => json!({ "name": "unparsed", "error": error }),
    }
}

struct Run {
    id: String,
    path: PathBuf,
    json: Value,
}

impl Run {
    fn start(log: &Path, tool: &str, character: &Path) -> Result<Run, String> {
        let text = std::fs::read_to_string(character).unwrap_or_default();
        let mut json = character_json(&text);
        let name = json["name"].as_str().filter(|n| crate::safe_name(n).is_ok()).unwrap_or("unnamed").to_string();
        let time = now();
        let (id, path) = folder(log, tool, &name, &time)?;
        json["schema"] = SCHEMA.into();
        json["run"] = id.clone().into();
        json["tool"] = tool.into();
        json["commit"] = env!("TAMETSUME_COMMIT").into();
        json["time"] = time.into();
        json["previous"] = previous(log, &name, &id).into();
        json["toml"] = text.into();
        Ok(Run { id, path, json })
    }

    fn image(&self, file: &str, image: &Image) -> Result<(), String> {
        std::fs::write(self.path.join(file), image.png()?).map_err(|e| e.to_string())
    }

    fn finish(self) -> Result<String, String> {
        std::fs::write(self.path.join("run.json"), self.json.to_string()).map_err(|e| e.to_string())?;
        Ok(self.id)
    }
}

/// Record a build, successful or not. Returns the run id.
pub fn build(log: &Path, character: &Path, result: &Result<crate::Built, String>) -> Result<String, String> {
    let mut run = Run::start(log, "build", character)?;
    match result {
        Ok(built) => {
            run.json["report"] = built.report.clone();
            let view = crate::render::View::face(0.0, 600, 720);
            run.image("render.png", &crate::render::Renderer::new(&built.model).picture(&view))?;
            run.image("sheet.png", &built.sheet)?;
            run.json["camera"] = json!({ "render.png": { "yaw_deg": 0, "pitch_deg": 0 } });
        }
        Err(error) => run.json["error"] = error.clone().into(),
    }
    run.finish()
}

/// Record a match, successful or not.
pub fn matched(log: &Path, character: &Path, references: &[PathBuf], result: &Result<Matched, String>) -> Result<String, String> {
    let mut run = Run::start(log, "match", character)?;
    let mut arts = Vec::new();
    for path in references {
        match Reference::load(path) {
            Ok(r) => {
                let (hash, file) = keep_picture(log, &r.image)?;
                let points: serde_json::Map<String, Value> =
                    r.points.iter().map(|(n, p)| (n.to_string(), json!([p.x, p.y]))).collect();
                let lines: serde_json::Map<String, Value> =
                    r.lines.iter().map(|(n, l)| (n.to_string(), l.iter().map(|p| json!([p.x, p.y])).collect())).collect();
                arts.push(json!({ "reference": r.name, "hash": hash, "file": file, "view": format!("{:?}", r.view).to_lowercase(),
                    "facing": r.facing, "points": points, "lines": lines }));
            }
            Err(error) => arts.push(json!({ "reference": path.display().to_string(), "error": error })),
        }
    }
    run.json["art"] = arts.into();
    match result {
        Ok(m) => {
            run.json["report"] = m.report.clone();
            for (name, image) in &m.renders {
                run.image(&format!("render_{name}.png"), image)?;
            }
            // The fitted file is a second set of parameters for the same art.
            if let Some(file) = m.report["fit"]["file"].as_str() {
                let text = std::fs::read_to_string(file).unwrap_or_default();
                let mut fitted = character_json(&text);
                fitted["toml"] = text.into();
                run.json["fitted"] = fitted;
            }
        }
        Err(error) => run.json["error"] = error.clone().into(),
    }
    run.finish()
}
