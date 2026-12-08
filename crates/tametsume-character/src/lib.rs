//! Anime-style character heads generated from a text parameter file. All geometry and
//! textures are made by this code.

pub mod bust;
pub mod check;
pub mod curve;
pub mod datalog;
pub mod gltf;
pub mod guide;
pub mod hair;
pub mod head;
pub mod matching;
pub mod mcp;
pub mod mesh;
pub mod metrics;
pub mod model;
pub mod nose;
pub mod paint;
pub mod proportions;
pub mod registry;
pub mod render;
pub mod sheet;

use serde_json::{Value, json};
use std::path::Path;

/// Three decimals, as `f64`, so the report does not print `0.41400000453`.
fn thousandths(v: f32) -> f64 {
    (v as f64 * 1000.0).round() / 1000.0
}

pub(crate) fn decimals<S: serde::Serializer>(v: &f32, s: S) -> Result<S::Ok, S::Error> {
    s.serialize_f64(thousandths(*v))
}

pub(crate) fn maybe_decimals<S: serde::Serializer>(v: &Option<f32>, s: S) -> Result<S::Ok, S::Error> {
    match v {
        Some(v) => s.serialize_f64(thousandths(*v)),
        None => s.serialize_none(),
    }
}

pub(crate) fn range<S: serde::Serializer>(v: &(f32, f32), s: S) -> Result<S::Ok, S::Error> {
    serde::Serialize::serialize(&(thousandths(v.0), thousandths(v.1)), s)
}

/// A character's name goes into file names, so it cannot be a path.
pub(crate) fn safe_name(name: &str) -> Result<(), String> {
    if name.is_empty() || name.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|']) || name.contains("..") {
        return Err(format!("`name` = \"{name}\" cannot be used as a file name"));
    }
    Ok(())
}

pub fn load(path: &Path) -> Result<registry::Character, String> {
    let fail = |e: String| format!("{}: {e}", path.display());
    let text = std::fs::read_to_string(path).map_err(|e| fail(e.to_string()))?;
    registry::Character::parse(&text).map_err(fail)
}

pub struct Built {
    pub model: mesh::Model,
    pub sheet: mesh::Image,
    pub report: Value,
    pub ok: bool,
}

/// Build the character at `path`, judge it, and write `<name>.glb`, `<name>.sheet.png` and
/// `<name>.report.json` into `out`.
pub fn build(path: &Path, out: &Path) -> Result<Built, String> {
    let start = std::time::Instant::now();
    let character = load(path)?;
    safe_name(&character.name)?;
    let model = model::build(&character);
    let glb = gltf::export(&model, &character.name)?;
    let sheet = sheet::render(&character, &model);
    let verdict = check::judge(&character, &model);

    std::fs::create_dir_all(out).map_err(|e| e.to_string())?;
    let file = |suffix: &str| out.join(format!("{}{suffix}", character.name));
    let write = |path: &Path, bytes: &[u8]| std::fs::write(path, bytes).map_err(|e| format!("{}: {e}", path.display()));
    write(&file(".glb"), &glb)?;
    write(&file(".sheet.png"), &sheet.png()?)?;
    let report = json!({
        "name": character.name,
        "ok": verdict.ok(),
        "triangles": model.triangles(),
        "issues": verdict.issues,
        "proportions": verdict.proportions,
        "model": file(".glb").display().to_string(),
        "sheet": file(".sheet.png").display().to_string(),
        "ms": start.elapsed().as_millis() as u64,
    });
    write(&file(".report.json"), report.to_string().as_bytes())?;
    Ok(Built { ok: verdict.ok(), model, sheet, report })
}

#[cfg(test)]
mod tests;
