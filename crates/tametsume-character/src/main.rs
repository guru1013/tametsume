//! `tametsume-character <character.toml>... [--out dir]`
//! `tametsume-character mcp | guide | params`
//! `tametsume-character shot <character.toml> <out.png> --yaw deg --size px --chin x,y --eye-chin px`

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use tametsume_character::head::Head;
use tametsume_character::render::{Renderer, View};

const USAGE: &str = "usage: tametsume-character <character.toml>... [--out dir]\n       \
    tametsume-character mcp | guide | params\n       \
    tametsume-character shot <character.toml> <out.png> [--yaw deg] [--pitch deg] [--size px] [--chin x,y] [--eye-chin px]";

/// One view framed by landmarks, to lay beside a drawing: the chin lands on `chin` and the
/// eye-to-chin height spans `eye-chin` pixels.
fn shot(args: &[String]) -> Result<(), String> {
    let [file, out, options @ ..] = args else { return Err(USAGE.into()) };
    let (mut yaw, mut pitch, mut size, mut chin, mut span) = (0.0f32, 0.0f32, 1024usize, (512.0f32, 715.0f32), 256.0f32);
    for pair in options.chunks(2) {
        let [name, value] = pair else { return Err(USAGE.into()) };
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
    let model = tametsume_character::model::build(&character);
    let head = Head::new(&character);
    let view = View::framed(&head, yaw, pitch, size, chin, span);
    let png = Renderer::new(&model).picture(&view).png()?;
    std::fs::write(out, png).map_err(|e| format!("{out}: {e}"))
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
        Some("shot") => return shot(&args[1..]).map(|()| true),
        _ => {}
    }
    let mut out = PathBuf::from("out");
    let mut files = Vec::new();
    let mut rest = args.into_iter();
    while let Some(arg) = rest.next() {
        match arg.as_str() {
            "--out" => out = rest.next().ok_or(USAGE)?.into(),
            _ if arg.starts_with("--") => return Err(format!("unknown option `{arg}`\n{USAGE}")),
            _ => files.push(arg),
        }
    }
    if files.is_empty() {
        return Err(USAGE.into());
    }
    let mut ok = true;
    for file in &files {
        let built = tametsume_character::build(Path::new(file), &out)?;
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
