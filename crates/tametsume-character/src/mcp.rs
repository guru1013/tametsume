//! The Model Context Protocol over stdio: one JSON-RPC message per line.
//! `tametsume-character mcp` starts it.

use serde_json::{Value, json};
use std::io::{BufRead, Write};
use std::path::Path;

pub fn serve(input: impl BufRead, mut output: impl Write) -> std::io::Result<()> {
    for line in input.lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        if let Some(reply) = handle(&line) {
            writeln!(output, "{reply}")?;
            output.flush()?;
        }
    }
    Ok(())
}

/// The reply to one message; notifications get none.
pub fn handle(line: &str) -> Option<Value> {
    let Ok(message) = serde_json::from_str::<Value>(line) else {
        return Some(json!({ "jsonrpc": "2.0", "id": null, "error": { "code": -32700, "message": "not JSON" } }));
    };
    let id = message.get("id")?.clone();
    let params = &message["params"];
    let result = match message["method"].as_str().unwrap_or("") {
        "initialize" => json!({
            "protocolVersion": params["protocolVersion"].as_str().unwrap_or("2025-06-18"),
            "capabilities": { "tools": {} },
            "serverInfo": { "name": "tametsume-character", "version": env!("CARGO_PKG_VERSION") },
            "instructions": "Anime-style character heads from a TOML parameter file. Call `guide` first, then loop: \
                `build`, read the issues, look at the sheet, edit. No issues means nothing measurable is wrong, \
                not that it looks good.",
        }),
        "ping" => json!({}),
        "tools/list" => json!({ "tools": tools() }),
        "tools/call" => {
            let args = &params["arguments"];
            let run = || match params["name"].as_str().unwrap_or("") {
                "guide" => Ok(vec![text(crate::guide::text())]),
                "build" => build(args),
                "marks" => marks(args),
                "match" => matched(args),
                "reverse" => reverse(args),
                other => Err(format!("no tool `{other}`")),
            };
            // A file that trips a bug must not take the server down with it.
            let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(run))
                .unwrap_or_else(|_| Err("tametsume-character crashed on this input".into()));
            match outcome {
                Ok(content) => json!({ "content": content }),
                Err(message) => json!({ "content": [text(message)], "isError": true }),
            }
        }
        other => {
            return Some(json!({ "jsonrpc": "2.0", "id": id,
                "error": { "code": -32601, "message": format!("no method `{other}`") } }));
        }
    };
    Some(json!({ "jsonrpc": "2.0", "id": id, "result": result }))
}

fn tools() -> Value {
    json!([
        {
            "name": "guide",
            "description": "How to write character.toml, every parameter with its range, the [sliders] named as VRoid Studio's, and what each issue code means. Read before writing.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "build",
            "description": "Build a character and judge it. Writes <name>.vrm (with its expressions), <name>.sheet.png and <name>.report.json into `out`; returns the report and the sheet.",
            "inputSchema": { "type": "object", "properties": {
                "toml": { "type": "string", "description": "The character file's text. Saved as <out>/<name>.toml." },
                "path": { "type": "string", "description": "A character file on disk, instead of `toml`." },
                "out": { "type": "string", "description": "Output directory, default `out`." },
                "sheet": { "type": "boolean", "description": "Return the sheet image, default true." },
                "views": { "type": "array", "items": { "type": "number" }, "description": "Camera yaws in degrees to also show large (0 front, 90 the character's left side)." },
                "log": { "type": "string", "description": "Opt in to keeping this run as training data in this directory. Only with the user's permission." }
            } }
        },
        {
            "name": "marks",
            "description": "Draw a reference file's landmarks on its art, numbered, so you can check you marked the right places before `match`.",
            "inputSchema": { "type": "object", "required": ["reference"], "properties": {
                "reference": { "type": "string", "description": "Path of the picture's .ref.toml." }
            } }
        },
        {
            "name": "match",
            "description": "Compare a character with the user's art: per-region errors, measures with the parameter to change, colours, hair silhouette, overlay pictures. With `fit`, also search shape parameters and write <name>.fitted.toml.",
            "inputSchema": { "type": "object", "required": ["path", "references"], "properties": {
                "path": { "type": "string", "description": "The character file." },
                "references": { "type": "array", "items": { "type": "string" }, "description": "One to six .ref.toml paths." },
                "out": { "type": "string", "description": "Output directory, default `out`." },
                "fit": { "type": "boolean", "description": "Search parameters too, default false." },
                "log": { "type": "string", "description": "Opt in to keeping this run, with the art and marks, as training data in this directory. Only with the user's permission." }
            } }
        },
        {
            "name": "reverse",
            "description": "Read a finished VRM (0.x or 1.0) back: licence, <name>.skel.json for the motion tool, proportions, expressions with their [[face]] names, spring bones, materials and <name>.body.json. With `base`, also estimate <name>_rebuilt.toml on that VRoid avatar, rebuild it and score the round trip (roundtrip.png, landmark mm, bone lengths, not_recovered). Writes report.json into `out`; nothing editable if the licence forbids modification.",
            "inputSchema": { "type": "object", "required": ["model"], "properties": {
                "model": { "type": "string", "description": "The .vrm file to read." },
                "out": { "type": "string", "description": "Output directory, default `out`." },
                "base": { "type": "string", "description": "A VRoid VRM 0.x to rebuild on; without it only the exact part is written." }
            } }
        }
    ])
}

fn reverse(args: &Value) -> Result<Vec<Value>, String> {
    let model = args["model"].as_str().ok_or("give `model`, the .vrm file")?;
    let out = std::path::absolute(args["out"].as_str().unwrap_or("out")).map_err(|e| e.to_string())?;
    let base = args["base"].as_str().map(Path::new);
    let reversed = crate::reverse::run(Path::new(model), &out, base)?;
    if !reversed.failed.is_empty() {
        return Err(format!("{}\n{}", reversed.failed.join("\n"), reversed.report));
    }
    let mut content = vec![text(reversed.report.to_string())];
    if let Some(sheet) = reversed.report["roundtrip"]["sheet"].as_str() {
        let image = crate::matching::read_png(Path::new(sheet))?;
        content.push(picture(&image.half().png()?));
    }
    Ok(content)
}

fn text(body: impl Into<String>) -> Value {
    json!({ "type": "text", "text": body.into() })
}

fn picture(png: &[u8]) -> Value {
    json!({ "type": "image", "mimeType": "image/png", "data": base64(png) })
}

fn marks(args: &Value) -> Result<Vec<Value>, String> {
    let path = args["reference"].as_str().ok_or("give `reference`")?;
    let reference = crate::matching::Reference::load(Path::new(path))?;
    let (image, legend) = crate::matching::marks(&reference)?;
    Ok(vec![text(legend.join(", ")), picture(&image.png()?)])
}

fn matched(args: &Value) -> Result<Vec<Value>, String> {
    let path = args["path"].as_str().ok_or("give `path`, the character file")?;
    let references: Vec<std::path::PathBuf> =
        args["references"].as_array().into_iter().flatten().filter_map(Value::as_str).map(Into::into).collect();
    let out = std::path::absolute(args["out"].as_str().unwrap_or("out")).map_err(|e| e.to_string())?;
    let result = crate::matching::run(Path::new(path), &references, &out, args["fit"].as_bool().unwrap_or(false));
    if let Some(log) = args["log"].as_str() {
        crate::datalog::matched(Path::new(log), Path::new(path), &references, &result)?;
    }
    let result = result?;
    let mut content = vec![text(result.report.to_string())];
    for image in &result.side_by_side {
        content.push(picture(&image.png()?));
    }
    Ok(content)
}

fn build(args: &Value) -> Result<Vec<Value>, String> {
    // The caller may not share the server's directory, so the paths reported are whole.
    let out = std::path::absolute(args["out"].as_str().unwrap_or("out")).map_err(|e| e.to_string())?;
    let path = match (args["toml"].as_str(), args["path"].as_str()) {
        (Some(body), None) => {
            let character = crate::registry::Character::parse(body)?;
            crate::safe_name(&character.name)?;
            std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
            let path = out.join(format!("{}.toml", character.name));
            std::fs::write(&path, body).map_err(|e| e.to_string())?;
            path
        }
        (None, Some(path)) => Path::new(path).to_path_buf(),
        _ => return Err("give either `toml` or `path`".into()),
    };
    let built = crate::build(&path, &out);
    if let Some(log) = args["log"].as_str() {
        crate::datalog::build(Path::new(log), &path, &built)?;
    }
    let built = built?;
    let mut content = vec![text(built.report.to_string())];
    if args["sheet"].as_bool().unwrap_or(true) {
        content.push(picture(&built.sheet.half().png()?));
    }
    let renderer = crate::render::Renderer::new(&built.model);
    for yaw in args["views"].as_array().into_iter().flatten().filter_map(Value::as_f64).take(6) {
        content.push(text(format!("at {yaw} degrees")));
        let view = crate::render::View::face(yaw as f32, 600, 720);
        content.push(picture(&renderer.picture(&view).png()?));
    }
    Ok(content)
}

pub(crate) fn base64(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = chunk.iter().enumerate().fold(0u32, |n, (i, &b)| n | (b as u32) << (16 - 8 * i));
        for i in 0..4 {
            out.push(if i <= chunk.len() { DIGITS[(n >> (18 - 6 * i)) as usize & 63] as char } else { '=' });
        }
    }
    out
}
