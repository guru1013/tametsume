//! `tametsume <motion.toml>... [--out dir] [--skeleton model.vrm|skel.json] [--weight 0..1] [--set feel=value]... [--video] [--combo]`
//! `tametsume compare <clip.json> <reference.clip.json | ual:sword_a> [--skeleton ...]` puts the
//! numbers of how a body and a sword move side by side.
//! `tametsume mcp` serves the Model Context Protocol on stdin and stdout.

use tametsume::compile::{Clip, FPS, join};
use tametsume::Harness;
use tametsume::skeleton::Skeleton;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const USAGE: &str = "usage: tametsume <motion.toml | clip.json>... [--out dir] [--skeleton model.vrm|skel.json] [--weight 0..1] [--set feel=value]... [--video] [--combo] [--length m] [--handle m] [--weapon weapon.toml] [--kind name] [--profile file.toml] [--check] [--brief] [--fix]
       tametsume compare <clip.json> <reference.clip.json | ual:sword_a | ual:sword_b | ual:sword_c> [--offset s] [--skeleton ...] [--length m] [--handle m]
       tametsume look <motion.toml | clip.json> <frame>... [--edge] [--out dir] [--skeleton ...]
       tametsume dryrun <motion.toml | dir>... [--defect id]... [--out dir] [--skeleton ...] [--kind name] [--profile file.toml]
       tametsume play <motion.toml | clip.json> [--range a:b] [--loop a:b] [--for seconds] [--rate r] [--in-place] [--out dir] [--skeleton ...]
       tametsume xray <probe.json> [--out dir]
       tametsume face <probe.json> [--out dir]
       tametsume mcp";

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

fn build(path: &str, out: &Path, skeleton: &Skeleton, video: bool, check: bool, brief: bool, fix: bool, set: &[(String, f32)], harness: &Harness) -> Result<(bool, Clip), String> {
    let make = || tametsume::build_media(Path::new(path), out, skeleton, set, harness, !check);
    let (mut built, applied) = if fix { tametsume::fixing(Path::new(path), tametsume::FIX_ROUNDS, make)? } else { (make()?, Vec::new()) };
    if fix {
        built.report["applied"] = serde_json::json!(applied);
    }
    if video {
        video_of(&built.clip, out)?;
    }
    let file = tametsume::save_report(&built.report, out)?;
    if brief {
        println!("{}", tametsume::brief(&built.report, &file));
    } else {
        println!("{}", built.report);
    }
    Ok((built.ok, built.clip))
}

/// Motion files under `path`, or `path` itself.
fn motion_files(path: &Path, into: &mut Vec<PathBuf>) {
    if path.is_dir() {
        let mut entries: Vec<_> = std::fs::read_dir(path).into_iter().flatten().flatten().map(|e| e.path()).collect();
        entries.sort();
        for entry in entries {
            motion_files(&entry, into);
        }
    } else if path.extension().is_some_and(|e| e == "toml") {
        into.push(path.to_path_buf());
    }
}

/// Seed defects into good motions; write the matrix and the gaps; print the summary.
fn dry_run(files: &[String], defects: &[String], skeleton: &Skeleton, harness: &Harness, out: &Path) -> Result<bool, String> {
    let mut paths = Vec::new();
    for f in files {
        motion_files(Path::new(f), &mut paths);
    }
    if let Some(bad) = defects.iter().find(|d| !tametsume::dryrun::DEFECTS.iter().any(|k| k.id == d.as_str())) {
        let known: Vec<_> = tametsume::dryrun::DEFECTS.iter().map(|d| d.id).collect();
        return Err(format!("no defect `{bad}`; known: {}", known.join(", ")));
    }
    let mut matrix = tametsume::dryrun::run(&paths, defects, skeleton, harness, out)?;
    matrix.corpus.extend(tametsume::dryrun::references(skeleton));
    let json = out.join("dryrun.json");
    std::fs::write(&json, serde_json::to_string_pretty(&matrix).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    let md = tametsume::dryrun::markdown(&matrix);
    std::fs::write(out.join("dryrun.md"), &md).map_err(|e| e.to_string())?;
    println!("{md}");
    Ok(true)
}

fn run() -> Result<bool, String> {
    let mut args = std::env::args().skip(1).peekable();
    if args.peek().is_some_and(|a| a == "mcp") {
        let (input, output) = (std::io::stdin().lock(), std::io::stdout().lock());
        tametsume::mcp::serve(input, output).map_err(|e| e.to_string())?;
        return Ok(true);
    }
    let compare = args.peek().is_some_and(|a| a == "compare");
    let look = args.peek().is_some_and(|a| a == "look");
    let dryrun = args.peek().is_some_and(|a| a == "dryrun");
    let playing = args.peek().is_some_and(|a| a == "play");
    let xray = args.peek().is_some_and(|a| a == "xray");
    let faces = args.peek().is_some_and(|a| a == "face");
    if compare || look || dryrun || playing || xray || faces {
        args.next();
    }
    let mut files = Vec::new();
    let (mut length, mut handle) = (None, None);
    let mut out = PathBuf::from("out");
    let mut skeleton = Skeleton::default();
    let mut skeleton_given = false;
    let mut video = false;
    let mut set = Vec::new();
    let mut combo = false;
    let (mut kind, mut profile) = (None, None::<PathBuf>);
    let mut check = false;
    let mut brief = false;
    let mut fix = false;
    let mut edge = false;
    let mut defects = Vec::new();
    let mut play = tametsume::play::Play::new();
    let mut offset = 0.0f32;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            // `play`: how the game plays the clip.
            "--range" => play.range = Some(tametsume::play::Play::span(&args.next().ok_or(USAGE)?)?),
            "--loop" => play.looped = Some(tametsume::play::Play::span(&args.next().ok_or(USAGE)?)?),
            "--for" => play.seconds = Some(args.next().ok_or(USAGE)?.parse().map_err(|e| format!("--for: {e}"))?),
            "--in-place" => play.in_place = true,
            // `compare`: seconds the second clip is shifted by against the first.
            "--offset" => offset = args.next().ok_or(USAGE)?.parse().map_err(|e| format!("--offset: {e}"))?,
            "--rate" => play.rate = args.next().ok_or(USAGE)?.parse().map_err(|e| format!("--rate: {e}"))?,
            "--out" => out = args.next().ok_or(USAGE)?.into(),
            "--skeleton" => {
                let path = args.next().ok_or(USAGE)?;
                skeleton = Skeleton::open(path.as_ref())?;
                skeleton_given = true;
            }
            "--video" => video = true,
            // `dryrun`: seed only this defect.
            "--defect" => defects.push(args.next().ok_or(USAGE)?),
            // Judge as another kind of motion, or with a profile file laid over last.
            "--kind" => kind = Some(args.next().ok_or(USAGE)?),
            "--profile" => profile = Some(args.next().ok_or(USAGE)?.into()),
            // The weapon a finished clip held, when the file does not say; for a motion file,
            // the weapon it is compiled for in place of its own `[weapon]` sizes.
            "--length" | "--handle" => {
                let value: f32 = args.next().ok_or(USAGE)?.parse().map_err(|e| format!("{arg}: {e}"))?;
                if arg == "--length" { length = Some(value) } else { handle = Some(value) }
                set.push((format!("weapon.{}", &arg[2..]), value));
            }
            // The weapon the character really holds: a `[weapon]` block as a weapon part writes it
            // (`<character>.weapon.toml` from `tametsume-parts assemble`). Its sizes and mass
            // replace the motion's; how the motion holds it (`tilt`, `lean`, `edge`) stays.
            "--weapon" => {
                let path = args.next().ok_or(USAGE)?;
                let text = std::fs::read_to_string(&path).map_err(|e| format!("{path}: {e}"))?;
                let table: toml::Table = text.parse().map_err(|e: toml::de::Error| format!("{path}: {e}"))?;
                let weapon = table.get("weapon").and_then(|w| w.as_table()).ok_or_else(|| format!("{path}: no [weapon] table"))?;
                for key in ["length", "handle", "gap", "head", "mass"] {
                    if let Some(v) = weapon.get(key).and_then(|v| v.as_float().or(v.as_integer().map(|i| i as f64))) {
                        set.push((format!("weapon.{key}"), v as f32));
                    }
                }
            }
            // One more video: the given motions in order, each cut at its `cancel`.
            "--combo" => combo = true,
            // Only the report and the clip: no sheet, no VRMA. For searches over many variants.
            "--check" => check = true,
            "--brief" => brief = true,
            "--fix" => fix = true,
            // `look`: the edge and the way the tip travels drawn on each frame, not the grip.
            "--edge" => edge = true,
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
    let weapon = (length.is_some() || handle.is_some()).then(|| {
        let d = tametsume::spec::Weapon::default();
        tametsume::spec::Weapon { length: length.unwrap_or(d.length), handle: handle.unwrap_or(d.handle), ..d }
    });
    let harness = Harness::new(kind, profile.as_deref())?;
    let read = |path: &str| -> Result<Clip, String> {
        let text = tametsume::measure::read(path)?;
        // A game's record: on the skeleton it was taken on, where the game moved it, holding
        // nothing unless it says what.
        if tametsume::record::of(&text).map_err(|e| format!("{path}: {e}"))?.is_some() {
            let body = match tametsume::record::skeleton(&text).map_err(|e| format!("{path}: {e}"))? {
                Some(s) if !skeleton_given => s,
                _ => skeleton.clone(),
            };
            let text = tametsume::record::in_world(&text, &body).map_err(|e| format!("{path}: {e}"))?;
            let named = serde_json::from_str::<serde_json::Value>(&text).map_err(|e| e.to_string())?.get("weapon").is_some();
            let held = weapon.or_else(|| (!named).then(|| tametsume::spec::Weapon { kind: tametsume::spec::Kind::Empty, ..Default::default() }));
            let mut clip = tametsume::measure::import(&text, &body, held).map_err(|e| format!("{path}: {e}"))?;
            harness.apply(&mut clip)?;
            return Ok(clip);
        }
        let mut clip = tametsume::measure::import(&text, &skeleton, weapon).map_err(|e| format!("{path}: {e}"))?;
        harness.apply(&mut clip)?;
        if let Some((_, t)) = set.iter().find(|(name, _)| name == "tsume") {
            clip.tsume = *t;
        }
        Ok(clip)
    };
    if dryrun {
        return dry_run(&files, &defects, &skeleton, &harness, &out);
    }
    if look {
        // A motion or a finished clip, then the frames to show.
        let (path, picked) = files.split_first().ok_or(USAGE)?;
        let clip = if path.ends_with(".toml") {
            let mut clip = tametsume::load(Path::new(path), &skeleton, &set)?.clip;
            harness.apply(&mut clip)?;
            clip
        } else {
            read(path)?
        };
        let picked: Vec<usize> =
            picked.iter().map(|f| f.parse().map_err(|e| format!("frame `{f}`: {e}"))).collect::<Result<_, _>>()?;
        let labels: Vec<String> =
            picked.iter().map(|&i| if edge { tametsume::check::edge_label(&clip, i) } else { tametsume::measure::label(&clip, i) }).collect();
        std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
        let file = out.join(format!("{}.{}.png", clip.name, if edge { "edge" } else { "look" }));
        if edge {
            tametsume::preview::edge_closeups(&clip, &picked, &labels).save(&file)?;
        } else {
            tametsume::preview::closeups(&clip, &picked, &labels).save(&file)?;
        }
        println!("{}", serde_json::json!({ "look": file.display().to_string(), "frames": picked, "labels": labels }));
        return Ok(true);
    }
    if xray || faces {
        // The game's see-through pass, or its face, from its own pictures.
        let [path] = &files[..] else { return Err(USAGE.into()) };
        let (summary, issues, sheet, what) = if xray {
            let j = tametsume::xray::judge(Path::new(path))?;
            (j.summary, j.issues, j.sheet, "xray")
        } else {
            let j = tametsume::face_probe::judge(Path::new(path))?;
            (j.summary, j.issues, j.sheet, "face")
        };
        let judged = Judged { summary, issues, sheet };
        let mut picture = None;
        if let Some(sheet) = &judged.sheet {
            std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
            let stem = Path::new(path).file_stem().map_or("probe".into(), |s| s.to_string_lossy().to_string());
            let file = out.join(format!("{stem}.{what}.png"));
            sheet.save(&file)?;
            picture = Some(file.display().to_string());
        }
        let ok = judged.issues.iter().all(|i| i.level == "hint");
        println!("{}", serde_json::json!({ "probe": path, what: judged.summary, "issues": judged.issues, "look": picture }));
        return Ok(ok);
    }
    if playing {
        // A motion or a finished clip, played as the game plays it.
        let [path] = &files[..] else { return Err(USAGE.into()) };
        let clip = if path.ends_with(".toml") {
            let mut clip = tametsume::load(Path::new(path), &skeleton, &set)?.clip;
            harness.apply(&mut clip)?;
            clip
        } else {
            read(path)?
        };
        let (played, issues) = tametsume::play::judge(&clip, &play)?;
        let mut picture = None;
        if let [a, b] = played.look[..] {
            let frames = [played.frames[a], played.frames[b]];
            let labels = [format!("TICK {a} F {}", frames[0]), format!("TICK {b} F {}", frames[1])];
            std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
            let file = out.join(format!("{}.play.png", clip.name));
            tametsume::preview::closeups(&clip, &frames, &labels).save(&file)?;
            picture = Some(file.display().to_string());
        }
        let ok = issues.is_empty();
        println!("{}", serde_json::json!({ "clip": path, "play": played, "issues": issues, "look": picture }));
        return Ok(ok);
    }
    if compare {
        let [a, reference] = &files[..] else { return Err(USAGE.into()) };
        let (first, second) = (read(a)?, read(reference)?);
        let mut rows = tametsume::measure::compare(&first, &second);
        // The two on one clock: where the head, hands and feet go apart or move opposite ways.
        let (trace, issues) = tametsume::play::trace(&first, &second, offset);
        if let Some(o) = rows.as_object_mut() {
            o.insert("trace".into(), serde_json::to_value(&trace).map_err(|e| e.to_string())?);
            o.insert("issues".into(), serde_json::to_value(&issues).map_err(|e| e.to_string())?);
        }
        println!("{rows}");
        return Ok(true);
    }
    let mut ok = true;
    let mut clips = Vec::new();
    for path in &files {
        // A finished clip, ours or anyone's: only judge it.
        if path.ends_with(".json") || path.starts_with("ual:") {
            let text = tametsume::measure::read(path)?;
            let record = tametsume::record::of(&text).map_err(|e| format!("{path}: {e}"))?;
            let Some(record) = record else {
                let found = tametsume::judge(&text, &skeleton).map_err(|e| format!("{path}: {e}"))?;
                let report = tametsume::check::check(&read(path)?, None);
                println!("{}", serde_json::json!({ "clip": path, "joint_limits": found, "report": report, "assumed": tametsume::measure::assumed(&text) }));
                continue;
            };
            // A game's record: judged as the game showed it, its own facts beside the report.
            let clip = read(path)?;
            let body = match tametsume::record::skeleton(&text).map_err(|e| format!("{path}: {e}"))? {
                Some(s) if !skeleton_given => s,
                _ => skeleton.clone(),
            };
            let world = tametsume::record::in_world(&text, &body).map_err(|e| format!("{path}: {e}"))?;
            let found = tametsume::judge(&world, &body).map_err(|e| format!("{path}: {e}"))?;
            let mut report = tametsume::check::check(&clip, None);
            let mut played = tametsume::record::judge(&record, &clip, &mut report.issues);
            // The strands round their worst moment, tick by tick, from behind and the side.
            let mut scratch = Vec::new();
            if let (_, Some(worst)) = tametsume::strands::judge(&record.strands, record.strand_rest, &mut scratch) {
                if let Some(picture) = tametsume::strands::sheet(&record.strands, worst.tick, &worst.why) {
                    std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
                    let file = out.join(format!("{}.strands.png", clip.name));
                    picture.save(&file)?;
                    played["strands_sheet"] = serde_json::json!({ "file": file.display().to_string(), "tick": worst.tick, "why": worst.why });
                }
            }
            // The record on one clock: inputs, clips, events, still stretches and speeds.
            let (picture, mut lanes) = tametsume::record::timeline(&record, &clip, &clip.name);
            std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
            let file = out.join(format!("{}.timeline.png", clip.name));
            picture.save(&file)?;
            lanes["sheet"] = serde_json::json!(file.display().to_string());
            played["timeline"] = lanes;
            println!("{}", serde_json::json!({ "clip": path, "joint_limits": found, "report": report, "record": played, "assumed": tametsume::measure::assumed(&text) }));
            continue;
        }
        let (good, clip) = build(path, &out, &skeleton, video, check, brief, fix, &set, &harness)?;
        ok &= good;
        clips.push(clip);
    }
    if combo {
        video_of(&join(&clips), &out)?;
    }
    Ok(ok)
}

/// What a probe of the game's own pictures found.
struct Judged {
    summary: serde_json::Value,
    issues: Vec<tametsume::check::Issue>,
    sheet: Option<tametsume::preview::Image>,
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
