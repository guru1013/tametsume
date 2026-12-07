//! `tametsume <motion.toml>... [--out dir] [--skeleton skel.json] [--weight 0..1] [--set feel=value]... [--video] [--combo]`

use tametsume::compile::{Clip, FPS, export, join};
use tametsume::skeleton::Skeleton;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const USAGE: &str = "usage: tametsume <motion.toml>... [--out dir] [--skeleton skel.json] [--weight 0..1] [--set feel=value]... [--video] [--combo]";

fn video_of(clip: &Clip, out: &Path) -> Result<(), String> {
    let frames = out.join(format!("{}-frames", clip.name));
    // Left-over frames of a longer earlier render would end up in the video.
    let _ = std::fs::remove_dir_all(&frames);
    tametsume::preview::frames(clip, &frames)?;
    let status = std::process::Command::new("ffmpeg")
        .args(["-loglevel", "error", "-y", "-framerate", &FPS.to_string(), "-i"])
        .arg(frames.join("%04d.png"))
        .args(["-c:v", "libx264", "-pix_fmt", "yuv420p"])
        .arg(out.join(format!("{}.mp4", clip.name)))
        .status()
        .map_err(|e| format!("ffmpeg: {e}"))?;
    if status.success() { Ok(()) } else { Err("ffmpeg failed".into()) }
}

fn build(path: &str, out: &Path, skeleton: &Skeleton, video: bool, set: &[(String, f32)]) -> Result<(bool, Clip), String> {
    let start = std::time::Instant::now();
    let tametsume::Loaded { clip, previous } = tametsume::load(Path::new(path), skeleton, set)?;
    let report = tametsume::check::check(&clip, previous.as_ref());

    std::fs::create_dir_all(out).map_err(|e| e.to_string())?;
    let file = |suffix: &str| out.join(format!("{}{suffix}", clip.name));
    std::fs::write(file(".clip.json"), export(&clip, skeleton).to_string())
        .map_err(|e| e.to_string())?;
    tametsume::preview::sheet(&clip).save(&file(".sheet.png"))?;
    if video {
        video_of(&clip, out)?;
    }

    let ok = !report.issues.iter().any(|i| i.level == "error");
    let mut json = serde_json::to_value(&report).map_err(|e| e.to_string())?;
    json["sheet"] = file(".sheet.png").display().to_string().into();
    json["ms"] = (start.elapsed().as_millis() as u64).into();
    println!("{json}");
    Ok((ok, clip))
}

fn run() -> Result<bool, String> {
    let mut args = std::env::args().skip(1);
    let mut files = Vec::new();
    let mut out = PathBuf::from("out");
    let mut skeleton = Skeleton::default();
    let mut video = false;
    let mut set = Vec::new();
    let mut combo = false;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--out" => out = args.next().ok_or(USAGE)?.into(),
            "--skeleton" => {
                let path = args.next().ok_or(USAGE)?;
                let text = std::fs::read_to_string(&path).map_err(|e| format!("{path}: {e}"))?;
                skeleton = Skeleton::load(&text).map_err(|e| format!("{path}: {e}"))?;
            }
            "--video" => video = true,
            // One more video: the given motions in order, each cut at its `cancel`.
            "--combo" => combo = true,
            // `--weight 0.5` is short for `--set weight=0.5`.
            "--weight" | "--set" => {
                let value = args.next().ok_or(USAGE)?;
                let pair = if arg == "--weight" { format!("weight={value}") } else { value };
                let (name, number) = pair.split_once('=').ok_or(USAGE)?;
                let number: f32 = number.parse().map_err(|e| format!("{pair}: {e}"))?;
                set.push((name.to_string(), number));
            }
            _ if arg.starts_with("--") => return Err(format!("unknown option `{arg}`\n{USAGE}")),
            _ => files.push(arg),
        }
    }
    if files.is_empty() {
        return Err(USAGE.into());
    }
    let mut ok = true;
    let mut clips = Vec::new();
    for path in &files {
        // A finished clip, ours or anyone's: only judge it.
        if path.ends_with(".json") {
            let text = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
            let found = tametsume::judge(&text).map_err(|e| format!("{path}: {e}"))?;
            println!("{}", serde_json::json!({ "clip": path, "joint_limits": found }));
            continue;
        }
        let (good, clip) = build(path, &out, &skeleton, video, &set)?;
        ok &= good;
        clips.push(clip);
    }
    if combo {
        video_of(&join(&clips), &out)?;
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
