//! Anime-style character heads generated from a text parameter file. All geometry and
//! textures are made by this code.

pub mod band;
pub mod base;
pub mod body;
pub mod bodycheck;
pub mod bodysheet;
pub mod bust;
pub mod check;
pub mod curve;
pub mod datalog;
pub mod expressions;
pub mod face_template;
pub mod figure;
pub mod glb;
pub mod gltf;
pub mod guide;
pub mod hair;
pub mod head;
pub mod iris;
pub mod matching;
pub mod mcp;
pub mod mesh;
pub mod metrics;
pub mod model;
pub mod nose;
pub mod paint;
pub mod proportions;
pub mod refit;
pub mod registry;
pub mod render;
pub mod reverse;
pub mod sheet;
pub mod sliders;
pub mod softmotion;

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
    let mut character = registry::Character::parse(&text).map_err(fail)?;
    if let Some(files) = &mut character.base {
        let directory = path.parent().unwrap_or(Path::new("."));
        files.model = directory.join(&files.model);
        files.hair = files.hair.take().map(|h| directory.join(h));
        files.outfit = files.outfit.take().map(|h| directory.join(h));
        base::source(&character).map_err(fail)?;
    }
    Ok(character)
}

pub struct Built {
    pub model: mesh::Model,
    pub sheet: mesh::Image,
    pub report: Value,
    pub ok: bool,
}

/// Build the character at `path`, judge it, and write `<name>.vrm`, `<name>.sheet.png` and
/// `<name>.report.json` into `out`.
pub fn build(path: &Path, out: &Path) -> Result<Built, String> {
    let start = std::time::Instant::now();
    let character = load(path)?;
    safe_name(&character.name)?;
    if character.base.is_some() {
        return build_on_base(&character, out, start);
    }
    let model = model::build_expressive(&character);
    let glb = gltf::export(&model, &character.name)?;
    let sheet = sheet::render(&character, &model);
    let verdict = check::judge(&character, &model);

    std::fs::create_dir_all(out).map_err(|e| e.to_string())?;
    let file = |suffix: &str| out.join(format!("{}{suffix}", character.name));
    let write = |path: &Path, bytes: &[u8]| std::fs::write(path, bytes).map_err(|e| format!("{}: {e}", path.display()));
    write(&file(".vrm"), &glb)?;
    write(&file(".sheet.png"), &sheet.png()?)?;
    let report = json!({
        "name": character.name,
        "ok": verdict.ok(),
        "triangles": model.triangles(),
        "issues": verdict.issues,
        "proportions": verdict.proportions,
        "model": file(".vrm").display().to_string(),
        "expressions": model.expressions.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(),
        "sheet": file(".sheet.png").display().to_string(),
        "ms": start.elapsed().as_millis() as u64,
    });
    write(&file(".report.json"), report.to_string().as_bytes())?;
    Ok(Built { ok: verdict.ok(), model, sheet, report })
}

/// A corrected VRM: `<name>.vrm`, a sheet of views and a report of what the file still holds.
/// The checks for generated heads do not apply and are not run.
fn build_on_base(character: &registry::Character, out: &Path, start: std::time::Instant) -> Result<Built, String> {
    let mut glb = base::assemble(character)?;
    let refit = refit::apply(&mut glb, character)?;
    let body = character.body.clone().unwrap_or_default();
    let shaped = character.body.as_ref().map(|b| body::apply(&mut glb, b));
    let model = base::model(character, &glb)?;
    std::fs::create_dir_all(out).map_err(|e| e.to_string())?;
    let file = |suffix: &str| out.join(format!("{}{suffix}", character.name));
    let write = |path: &Path, bytes: &[u8]| std::fs::write(path, bytes).map_err(|e| format!("{}: {e}", path.display()));
    write(&file(".vrm"), &glb.write()?)?;
    // Volumes and masses for the motion tool, which reads only this file.
    let sidecar = body::sidecar(&glb, &body);
    write(&file(".body.json"), sidecar.to_string().as_bytes())?;
    let renderer = render::Renderer::new(&model);
    let mut sheet = mesh::Image::new(3 * 600 + 8, 720, [20, 20, 24]);
    for (i, yaw) in [0.0, 35.0, 90.0].into_iter().enumerate() {
        sheet.blit(&renderer.picture(&render::View::face(yaw, 600, 720)), i * 604, 0);
    }
    write(&file(".sheet.png"), &sheet.png()?)?;
    let report = json!({
        "name": character.name,
        "ok": true,
        "checks": "none: the geometry checks are for generated heads",
        "issues": base::ignored_sliders(character),
        "body": shaped,
        "refit": refit,
        "volumes": file(".body.json").display().to_string(),
        "kept": base::inventory(&file(".vrm"))?,
        "model": file(".vrm").display().to_string(),
        "sheet": file(".sheet.png").display().to_string(),
        "ms": start.elapsed().as_millis() as u64,
    });
    write(&file(".report.json"), report.to_string().as_bytes())?;
    Ok(Built { ok: true, model, sheet, report })
}

#[cfg(test)]
mod tests;
