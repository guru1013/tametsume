//! `tametsume-character <character.toml>... [--out dir]`
//! `tametsume-character match <character.toml> <picture.ref.toml>... [--fit] [--out dir]`
//! `tametsume-character marks <picture.ref.toml> <out.png>`
//! `tametsume-character mcp | guide | params`
//! `tametsume-character shot <character.toml> <out.png> --yaw deg --size px --chin x,y --eye-chin px`
//! (`--no-hair` leaves the hair off; `--still` uses one camera for every character.)
//! `tametsume-character body <character.toml> [--out dir]`: review sheets of a `[base]` body.
//! `tametsume-character reverse <model.vrm> [--out dir] [--base base.vrm]`: read a finished VRM
//! back into editable files and score how close a rebuild comes.

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use tametsume_character::head::Head;
use tametsume_character::render::{Renderer, View};

const USAGE: &str = "usage: tametsume-character <character.toml>... [--out dir] [--log dir]\n       \
    tametsume-character match <character.toml> <picture.ref.toml>... [--fit] [--out dir] [--log dir]\n       \
    tametsume-character marks <picture.ref.toml> <out.png>\n       \
    tametsume-character mcp | guide | params\n       \
    tametsume-character body <character.toml> [--out dir]\n       \
    tametsume-character mannequins [--out dir]\n       \
    tametsume-character reverse <model.vrm> [--out dir] [--base base.vrm]\n       \
    tametsume-character shot <character.toml> <out.png> [--yaw deg] [--pitch deg] [--size px] [--chin x,y] [--eye-chin px] [--no-hair] [--still] [--expression name[=weight]]...";

/// One view framed by landmarks, to lay beside a drawing: the chin lands on `chin` and the
/// eye-to-chin height spans `eye-chin` pixels.
fn shot(args: &[String]) -> Result<(), String> {
    let [file, out, options @ ..] = args else { return Err(USAGE.into()) };
    let (mut yaw, mut pitch, mut size, mut chin, mut span) = (0.0f32, 0.0f32, 1024usize, (512.0f32, 715.0f32), 256.0f32);
    let (mut hair, mut still, mut worn) = (true, false, Vec::new());
    let mut rest = options.iter();
    while let Some(name) = rest.next() {
        match name.as_str() {
            "--no-hair" => hair = false,
            "--still" => still = true,
            _ => {}
        }
        if matches!(name.as_str(), "--no-hair" | "--still") {
            continue;
        }
        let value = rest.next().ok_or(USAGE)?;
        if name == "--expression" {
            let (name, weight) = value.split_once('=').unwrap_or((value, "1"));
            worn.push((name.to_string(), weight.parse::<f32>().map_err(|e| format!("--expression {value}: {e}"))?));
            continue;
        }
        let number = || value.parse::<f32>().map_err(|e| format!("{name} {value}: {e}"));
        match name.as_str() {
            "--yaw" => yaw = number()?,
            "--pitch" => pitch = number()?,
            "--size" => size = number()?.clamp(64.0, 2048.0) as usize,
            "--eye-chin" => span = number()?.max(8.0),
            "--chin" => {
                let (x, y) = value.split_once(',').ok_or(USAGE)?;
                chin = (x.parse().map_err(|_| USAGE)?, y.parse().map_err(|_| USAGE)?);
            }
            _ => return Err(format!("unknown option `{name}`\n{USAGE}")),
        }
    }
    let character = tametsume_character::load(Path::new(file))?;
    let mut model = match worn.is_empty() {
        true => tametsume_character::model::build(&character),
        false => tametsume_character::model::build_expressive(&character),
    };
    if !hair {
        model.primitives.retain(|p| p.part != tametsume_character::mesh::Part::Hair);
    }
    for (name, weight) in worn {
        if !model.express(&name, weight) {
            return Err(format!("this character has no expression `{name}`"));
        }
    }
    let view = if still {
        // The same camera whatever the character, to compare two of them.
        View { pitch, ..View::face(yaw, size, size) }
    } else if character.base.is_some() {
        let (chin_y, eye_y) = tametsume_character::base::source(&character)?.span(&character);
        View::framed_at(glam::vec3(0.0, chin_y, 0.30), eye_y - chin_y, yaw, pitch, size, chin, span)
    } else {
        View::framed(&Head::new(&character), yaw, pitch, size, chin, span)
    };
    let png = Renderer::new(&model).picture(&view).png()?;
    std::fs::write(out, png).map_err(|e| format!("{out}: {e}"))
}

fn matched(args: &[String]) -> Result<(), String> {
    let (mut out, mut fit, mut files, mut log) = (PathBuf::from("out"), false, Vec::new(), None);
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        match arg.as_str() {
            "--out" => out = rest.next().ok_or(USAGE)?.into(),
            "--fit" => fit = true,
            "--log" => log = Some(PathBuf::from(rest.next().ok_or(USAGE)?)),
            _ if arg.starts_with("--") => return Err(format!("unknown option `{arg}`\n{USAGE}")),
            _ => files.push(PathBuf::from(arg)),
        }
    }
    let [character, references @ ..] = files.as_slice() else { return Err(USAGE.into()) };
    let result = tametsume_character::matching::run(character, references, &out, fit);
    if let Some(log) = log {
        eprintln!("logged {}", tametsume_character::datalog::matched(&log, character, references, &result)?);
    }
    println!("{}", result?.report);
    Ok(())
}

fn marks(args: &[String]) -> Result<(), String> {
    let [reference, out] = args else { return Err(USAGE.into()) };
    let reference = tametsume_character::matching::Reference::load(Path::new(reference))?;
    let (image, legend) = tametsume_character::matching::marks(&reference)?;
    std::fs::write(out, image.png()?).map_err(|e| format!("{out}: {e}"))?;
    println!("{}", legend.join("\n"));
    Ok(())
}

fn body_sheets(args: &[String]) -> Result<(), String> {
    let (file, out) = match args {
        [file] => (file, "out"),
        [file, flag, out] if flag == "--out" => (file, out.as_str()),
        _ => return Err(USAGE.into()),
    };
    let character = tametsume_character::load(Path::new(file))?;
    for path in tametsume_character::bodysheet::write(&character, Path::new(out))? {
        println!("{}", path.display());
    }
    Ok(())
}

/// Read a finished VRM back into a skeleton, volumes, a report and, with a base avatar
/// (`--base`, or `TAMETSUME_BASE_VRM`), an estimated character file and its round trip.
fn reverse(args: &[String]) -> Result<bool, String> {
    let (mut out, mut base, mut input) = (PathBuf::from("out"), std::env::var_os("TAMETSUME_BASE_VRM").map(PathBuf::from), None);
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        match arg.as_str() {
            "--out" => out = rest.next().ok_or(USAGE)?.into(),
            "--base" => base = Some(rest.next().ok_or(USAGE)?.into()),
            _ if arg.starts_with("--") => return Err(format!("unknown option `{arg}`\n{USAGE}")),
            _ if input.is_none() => input = Some(PathBuf::from(arg)),
            _ => return Err(USAGE.into()),
        }
    }
    let input = input.ok_or(USAGE)?;
    let reversed = tametsume_character::reverse::run(&input, &out, base.as_deref())?;
    println!("{}", reversed.report);
    if let Some(why) = &reversed.refused {
        eprintln!("no editable character file written: {why}");
    }
    for why in &reversed.failed {
        eprintln!("error: {why}");
    }
    Ok(reversed.refused.is_none() && reversed.failed.is_empty())
}

fn run() -> Result<bool, String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        None => return Err(USAGE.into()),
        Some("mcp") => {
            tametsume_character::mcp::serve(std::io::stdin().lock(), std::io::stdout()).map_err(|e| e.to_string())?;
            return Ok(true);
        }
        Some("guide") => {
            print!("{}", tametsume_character::guide::text());
            return Ok(true);
        }
        Some("params") => {
            print!("{}", tametsume_character::registry::document());
            return Ok(true);
        }
        Some("match") => return matched(&args[1..]).map(|()| true),
        Some("marks") => return marks(&args[1..]).map(|()| true),
        Some("shot") => return shot(&args[1..]).map(|()| true),
        Some("body") => return body_sheets(&args[1..]).map(|()| true),
        Some("reverse") => return reverse(&args[1..]),
        Some("soft") => {
            let (preset, motion, dir) = match &args[1..] {
                [preset, motion] => (preset, motion, None),
                [preset, motion, flag, dir] if flag == "--frames" => (preset, motion, Some(PathBuf::from(dir))),
                _ => return Err(USAGE.into()),
            };
            let report = tametsume_character::softmotion::run(preset, motion, dir.as_deref())?;
            println!("{report}");
            return Ok(true);
        }
        Some("mannequins") => {
            let out = match &args[1..] {
                [] => "out",
                [flag, out] if flag == "--out" => out.as_str(),
                _ => return Err(USAGE.into()),
            };
            let (written, figures) = tametsume_character::bodysheet::mannequins(Path::new(out))?;
            written.iter().for_each(|p| eprintln!("{}", p.display()));
            println!("{figures}");
            return Ok(true);
        }
        _ => {}
    }
    let mut out = PathBuf::from("out");
    let mut files = Vec::new();
    let mut log = None;
    let mut rest = args.into_iter();
    while let Some(arg) = rest.next() {
        match arg.as_str() {
            "--out" => out = rest.next().ok_or(USAGE)?.into(),
            "--log" => log = Some(PathBuf::from(rest.next().ok_or(USAGE)?)),
            _ if arg.starts_with("--") => return Err(format!("unknown option `{arg}`\n{USAGE}")),
            _ => files.push(arg),
        }
    }
    if files.is_empty() {
        return Err(USAGE.into());
    }
    let mut ok = true;
    for file in &files {
        let built = tametsume_character::build(Path::new(file), &out);
        if let Some(log) = &log {
            eprintln!("logged {}", tametsume_character::datalog::build(log, Path::new(file), &built)?);
        }
        let built = built?;
        ok &= built.ok;
        println!("{}", built.report);
    }
    Ok(ok)
}

fn main() -> ExitCode {
    match run() {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(message) => {
            eprintln!("error: {message}");
            ExitCode::from(2)
        }
    }
}
