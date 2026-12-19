//! Tametsume: anime action motion, compiled from key poses written as text.

pub mod advise;
pub mod anime;
pub mod bvh;
pub mod camera;
pub mod check;
pub mod compile;
pub mod contact;
pub mod coverage;
pub mod dryrun;
pub mod face;
pub mod face_probe;
pub mod hand;
pub mod hold;
pub mod film;
pub mod keys;
pub mod limits;
pub mod mcp;
pub mod measure;
pub mod physics;
pub mod play;
pub mod profile;
pub mod volumes;
pub mod pose;
pub mod repair;
pub mod preview;
pub mod record;
pub mod skeleton;
pub mod solve;
pub mod spec;
pub mod strands;
pub mod timeline;
pub mod track;
pub mod vrma;
pub mod weight;
pub mod xray;

use compile::Clip;
use std::path::Path;

/// A compiled motion, for a combo attack the one it follows, and the one the game plays
/// when it ends (`then`).
pub struct Loaded {
    pub clip: Clip,
    pub previous: Option<Clip>,
    pub next: Option<Clip>,
    /// The motion file as read, `set` applied, for trying changes on a copy.
    pub table: toml::Table,
}

/// Read a motion file and everything its `after` chain needs.
/// `set` overrides `[feel]` values in all of them, such as `("weight", 0.5)`.
pub fn load(path: &Path, skeleton: &skeleton::Skeleton, set: &[(String, f32)]) -> Result<Loaded, String> {
    arc_settled(load_at(path, skeleton, set, 0, true)?, set, |more| load_at(path, skeleton, more, 0, true))
}

/// The spine's arc is drawn as far as the checks allow: where it brings a warning the motion
/// without it does not have, it is tried at half, then a quarter, then left off. `again` loads
/// the motion once more with these overrides.
fn arc_settled(loaded: Loaded, set: &[(String, f32)], again: impl Fn(&[(String, f32)]) -> Result<Loaded, String>) -> Result<Loaded, String> {
    let arc = loaded.table.get("feel").and_then(|f| f.get("arc")).and_then(|v| v.as_float().or(v.as_integer().map(|i| i as f64))).unwrap_or(0.0) as f32;
    if arc <= 0.0 {
        return Ok(loaded);
    }
    let with = |a: f32| {
        let mut more = set.to_vec();
        more.push(("arc_keys".into(), a));
        again(&more)
    };
    let plain = with(0.0)?;
    let base = serious(&plain);
    if serious(&loaded).is_subset(&base) {
        return Ok(loaded);
    }
    for a in [0.5, 0.25] {
        let tried = with(a)?;
        if serious(&tried).is_subset(&base) {
            return Ok(tried);
        }
    }
    Ok(plain)
}

/// The codes a motion warns or fails with under its own profile.
fn serious(l: &Loaded) -> std::collections::BTreeSet<String> {
    serious_of(&l.clip, l.previous.as_ref(), l.next.as_ref())
}

fn serious_of(clip: &Clip, previous: Option<&Clip>, next: Option<&Clip>) -> std::collections::BTreeSet<String> {
    let l = Seen { clip, previous, next };
    let mut report = check::check(l.clip, l.previous);
    // The seam into the motion that follows counts too.
    report.issues.extend(l.next.and_then(|n| check::handover(l.clip, n)));
    // A joint that jumps or pops is a flaw the arc must not add, even where fast anime spacing
    // makes it only a hint.
    let jumps = ["limb_pop", "limb_snap", "hand_jump", "joint_limit"];
    let mut out: std::collections::BTreeSet<String> = report.issues.iter().filter(|i| jumps.contains(&i.code) || l.clip.profile.judges(i.code) && l.clip.profile.level(i.level, i.code) != "hint").map(|i| format!("{} {}", i.code, l.clip.profile.level(i.level, i.code))).collect();
    // And what a reader of the finished clip.json finds: joints out of range, jumping or
    // popping in the body as drawn.
    out.extend(compile::drawn_faults(l.clip.shown(), &l.clip.profile.joints, &l.clip.skeleton).into_iter().map(|j| format!("drawn {j}")));
    out
}

struct Seen<'a> {
    clip: &'a Clip,
    previous: Option<&'a Clip>,
    next: Option<&'a Clip>,
}

/// A changed copy of a motion compiled as `load` would, its arc settled the same way, against
/// the motions before and after it as already loaded: for trying many changes quickly.
fn settle_copy(copy: &toml::Table, set: &[(String, f32)], skeleton: &skeleton::Skeleton, previous: Option<&Clip>, next: Option<&Clip>) -> Option<Clip> {
    let build = |more: &[(String, f32)]| -> Option<Clip> {
        let mut t = copy.clone();
        apply_set(&mut t, more).ok()?;
        let spec: spec::MotionSpec = t.try_into().ok()?;
        compile::compile(&spec, skeleton, previous).ok()
    };
    let first = build(set)?;
    let arc = copy.get("feel").and_then(|f| f.get("arc")).and_then(|v| v.as_float().or(v.as_integer().map(|i| i as f64))).unwrap_or(0.0);
    if arc <= 0.0 {
        return Some(first);
    }
    let with = |a: f32| {
        let mut more = set.to_vec();
        more.push(("arc_keys".into(), a));
        build(&more)
    };
    let plain = with(0.0)?;
    let base = serious_of(&plain, previous, next);
    if serious_of(&first, previous, next).is_subset(&base) {
        return Some(first);
    }
    for a in [0.5, 0.25] {
        let tried = with(a)?;
        if serious_of(&tried, previous, next).is_subset(&base) {
            return Some(tried);
        }
    }
    Some(plain)
}

fn apply_set(table: &mut toml::Table, set: &[(String, f32)]) -> Result<(), String> {
    for (name, value) in set {
        // `weapon.handle` and the like: the weapon the character really holds (`--weapon`).
        let (section, name) = name.split_once('.').filter(|(s, _)| matches!(*s, "weapon" | "track")).unwrap_or(("feel", name));
        let table = table.entry(section).or_insert(toml::Table::new().into());
        let table = table.as_table_mut().ok_or_else(|| format!("`{section}` must be a table"))?;
        // `--set leads=0` turns a switch off.
        let value: toml::Value = if name == "leads" { (*value != 0.0).into() } else { (*value as f64).into() };
        table.insert(name.to_string(), value);
    }
    Ok(())
}

fn load_at(path: &Path, skeleton: &skeleton::Skeleton, set: &[(String, f32)], depth: u32, top: bool) -> Result<Loaded, String> {
    let fail = |e: String| format!("{}: {e}", path.display());
    if depth > 8 {
        return Err(fail("`after` chain is too long or forms a loop".into()));
    }
    let text = std::fs::read_to_string(path).map_err(|e| fail(e.to_string()))?;
    let table: toml::Table = text.parse().map_err(|e: toml::de::Error| fail(e.to_string()))?;
    load_parsed(path, table, skeleton, set, depth, top)
}

/// `load` of a motion already read, such as a changed copy: `path` places the files its
/// `after` and `then` name.
pub fn load_table(path: &Path, table: toml::Table, skeleton: &skeleton::Skeleton, set: &[(String, f32)]) -> Result<Loaded, String> {
    let first = load_parsed(path, table.clone(), skeleton, set, 0, true)?;
    arc_settled(first, set, |more| load_parsed(path, table.clone(), skeleton, more, 0, true))
}

fn load_parsed(path: &Path, mut table: toml::Table, skeleton: &skeleton::Skeleton, set: &[(String, f32)], depth: u32, top: bool) -> Result<Loaded, String> {
    let fail = |e: String| format!("{}: {e}", path.display());
    apply_set(&mut table, set).map_err(fail)?;
    let spec: spec::MotionSpec = table.clone().try_into().map_err(|e: toml::de::Error| fail(e.to_string()))?;
    let previous = match &spec.after {
        Some(file) => Some(load_at(&path.with_file_name(file), skeleton, set, depth + 1, false)?.clip),
        None => None,
    };
    // Only the motion asked for looks ahead, so `then` and `after` may name each other.
    let next = match (&spec.then, top) {
        (Some(file), true) => Some(load_at(&path.with_file_name(file), skeleton, set, depth + 1, false)?.clip),
        _ => None,
    };
    let clip = compile::compile(&spec, skeleton, previous.as_ref()).map_err(fail)?;
    Ok(Loaded { clip, previous, next, table })
}

/// A motion compiled, judged and written out.
pub struct Built {
    pub clip: Clip,
    pub report: serde_json::Value,
    /// No issue is an error.
    pub ok: bool,
    /// The tested fixes, as `report.fixes` lists them.
    pub fixes: Vec<repair::Edit>,
}

/// Builds, and while the report offers a fix tested on a copy, writes the first into the motion
/// file and builds again, at most `rounds` times: the agent reads one report instead of one per
/// fix. Returns the last build and each fix written, in order. A fix whose table the file does
/// not write under a header of its own is left in the report for the agent.
/// How many fixes `--fix` writes before it hands the report back.
pub const FIX_ROUNDS: usize = 4;

pub fn fixing(path: &Path, rounds: usize, build: impl Fn() -> Result<Built, String>) -> Result<(Built, Vec<serde_json::Value>), String> {
    let mut applied: Vec<serde_json::Value> = Vec::new();
    loop {
        let built = build()?;
        if applied.len() >= rounds {
            return Ok((built, applied));
        }
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let Some((edit, changed)) = built.fixes.iter().find_map(|e| repair::apply(&text, e).filter(|t| *t != text).map(|t| (e.clone(), t))) else {
            return Ok((built, applied));
        };
        std::fs::write(path, changed).map_err(|e| e.to_string())?;
        applied.push(serde_json::json!({
            "clears": edit.clears,
            "in": edit.section,
            "wrote": edit.set.iter().map(|(f, v)| format!("{f} = {v}")).collect::<Vec<_>>(),
        }));
    }
}

/// A motion's name goes into file names, so it cannot be a path.
pub(crate) fn safe_name(name: &str) -> Result<(), String> {
    if name.is_empty() || name.contains(['/', '\\', ':']) || name.contains("..") {
        return Err(format!("`name` = \"{name}\" cannot be used as a file name"));
    }
    Ok(())
}

/// Another harness than the one a motion names: `--kind` and `--profile file.toml`.
#[derive(Default, Clone)]
pub struct Harness {
    /// The kind to judge as, in place of the motion's own.
    pub kind: Option<String>,
    /// A profile file laid over last.
    pub layer: Option<toml::Table>,
    /// `--set tsume=`: a finished clip judged as if keyed with this tsume (a motion file
    /// compiles with it already).
    pub tsume: Option<f32>,
}

impl Harness {
    /// Command-line options into a harness: a `--profile` file's `base` is its kind unless
    /// `--kind` says otherwise.
    pub fn new(kind: Option<String>, profile: Option<&Path>) -> Result<Self, String> {
        let (base, layer) = match profile {
            Some(file) => {
                let text = std::fs::read_to_string(file).map_err(|e| format!("{}: {e}", file.display()))?;
                let (base, layer) = profile::read_file(&text).map_err(|e| format!("{}: {e}", file.display()))?;
                (base, Some(layer))
            }
            None => (None, None),
        };
        Ok(Self { kind: kind.or(base), layer, tsume: None })
    }

    /// Judge `clip` by this harness: its own `[checks]`, then the layer, over the kind.
    pub fn apply(&self, clip: &mut Clip) -> Result<(), String> {
        if let Some(t) = self.tsume {
            clip.tsume = t;
        }
        if self.kind.is_none() && self.layer.is_none() {
            return Ok(());
        }
        let kind = self.kind.clone().unwrap_or_else(|| clip.profile.kind.clone());
        let mut layers = vec![clip.checks.clone()];
        layers.extend(self.layer.clone());
        clip.profile = profile::resolve(&kind, &layers)?;
        Ok(())
    }
}

/// Compile the motion at `path`, judge it, and write `<name>.clip.json`, `<name>.vrma`
/// and `<name>.sheet.png` into `out`.
pub fn build(path: &Path, out: &Path, skeleton: &skeleton::Skeleton, set: &[(String, f32)]) -> Result<Built, String> {
    build_as(path, out, skeleton, set, &Harness::default())
}

/// `build`, judged by `harness`.
pub fn build_as(path: &Path, out: &Path, skeleton: &skeleton::Skeleton, set: &[(String, f32)], harness: &Harness) -> Result<Built, String> {
    build_media(path, out, skeleton, set, harness, true)
}

/// As `build`; with `media` false only the clip and the report are written, for searches that
/// compile many variants and never look at the sheet.
pub fn build_with(path: &Path, out: &Path, skeleton: &skeleton::Skeleton, set: &[(String, f32)], media: bool) -> Result<Built, String> {
    build_media(path, out, skeleton, set, &Harness::default(), media)
}

/// `build_as`, writing the sheet and VRMA only when `media` is true.
pub fn build_media(path: &Path, out: &Path, skeleton: &skeleton::Skeleton, set: &[(String, f32)], harness: &Harness, media: bool) -> Result<Built, String> {
    // Each build starts its aim afresh, so a file builds the same however often it is built.
    compile::forget_landed();
    let start = std::time::Instant::now();
    let Loaded { mut clip, previous, next, table } = load(path, skeleton, set)?;
    harness.apply(&mut clip)?;
    safe_name(&clip.name)?;
    let mut report = check::check(&clip, previous.as_ref());
    // The advice compiles changed copies of the motion, which is most of the time a build takes:
    // a check-only build leaves it out.
    if !clip.floating && media {
        report.issues.extend(advise::advise(&table, skeleton, previous.as_ref(), &clip));
    }
    report.issues.extend(next.as_ref().and_then(|n| check::handover(&clip, n)));
    settle(&clip, &mut report.issues);
    // A fix that works for the warnings one pose change can cure, tried on copies.
    let mut fixes: Vec<repair::Edit> = Vec::new();
    if media {
        // The arc the motion as written settled on, for the quick builds.
        let settled: Vec<(String, f32)> = {
            let arc = table.get("feel").and_then(|f| f.get("arc_keys")).and_then(|v| v.as_float()).map(|a| a as f32);
            set.iter().cloned().chain(arc.map(|a| ("arc_keys".to_string(), a))).collect()
        };
        let judge = |copy: toml::Table, exact: bool| -> Option<repair::Judged> {
            let mut c = if exact {
                settle_copy(&copy, set, skeleton, previous.as_ref(), next.as_ref())?
            } else {
                let mut t = copy;
                apply_set(&mut t, &settled).ok()?;
                compile::compile(&t.try_into().ok()?, skeleton, previous.as_ref()).ok()?
            };
            harness.apply(&mut c).ok()?;
            let mut r = check::check(&c, previous.as_ref());
            r.issues.extend(next.as_ref().and_then(|n| check::handover(&c, n)));
            let mut found = repair::Judged::new();
            for i in r.issues {
                if c.profile.judges(i.code) && (c.profile.level(i.level, i.code) != "hint" || i.code == "small_hit") {
                    *found.entry(i.code).or_insert(0) += 1;
                }
            }
            Some(found)
        };
        let written = std::fs::read_to_string(path).ok().and_then(|t| t.parse::<toml::Table>().ok());
        let tried = written.map_or(Vec::new(), |w| repair::repair(&w, &report.issues, 4, judge));
        for (issue, edit) in tried {
            report.issues.push(issue);
            fixes.push(edit);
        }
    }
    std::fs::create_dir_all(out).map_err(|e| e.to_string())?;
    let file = |suffix: &str| out.join(format!("{}{suffix}", clip.name));
    std::fs::write(file(".clip.json"), compile::export(&clip, skeleton).to_string()).map_err(|e| e.to_string())?;
    if media {
        std::fs::write(file(".vrma"), vrma::export(&clip, skeleton)).map_err(|e| e.to_string())?;
        preview::sheet(&clip).save(&file(".sheet.png"))?;
    }
    let ok = !report.issues.iter().any(|i| i.level == "error");
    let mut report = serde_json::to_value(&report).map_err(|e| e.to_string())?;
    report["clip"] = file(".clip.json").display().to_string().into();
    if media {
        report["vrma"] = file(".vrma").display().to_string().into();
        report["sheet"] = file(".sheet.png").display().to_string().into();
    }
    if media && !clip.hits.is_empty() {
        let moments = review_moments(&report);
        if !moments.is_empty() {
            preview::review(&clip, &moments).save(&file(".review.png"))?;
            report["review"] = review(&report, &file(".review.png"));
        }
    }
    report["fixes"] = serde_json::to_value(&fixes).map_err(|e| e.to_string())?;
    report["keys"] = compile::key_report(&clip);
    report["grip_deg"] = compile::grip_band(&clip).into();
    report["ms"] = (start.elapsed().as_millis() as u64).into();
    Ok(Built { clip, report, ok, fixes })
}

/// Each blow's gathered pose and hit, in seconds, as the report's `staging` gives them.
pub fn review_moments(report: &serde_json::Value) -> Vec<(f32, f32)> {
    report["staging"].as_array().into_iter().flatten()
        .filter_map(|s| Some((s["gather_t"].as_f64()? as f32, s["t"].as_f64()? as f32)))
        .collect()
}

/// What to ask of each blow by eye, from `review.png` (its gathered pose above its hit), with the
/// numbers that measure the same thing beside each question. The numbers do not say whether a
/// pose reads; these questions are for the looking the numbers cannot do, and an answer that
/// disagrees with its number is worth a second look at both.
fn review(report: &serde_json::Value, image: &Path) -> serde_json::Value {
    use serde_json::json;
    let round = |v: &serde_json::Value| v.as_array().map(|a| a.iter().map(|x| (x.as_f64().unwrap_or(0.0) * 100.0).round() / 100.0).collect::<Vec<_>>());
    let stance = report["stance"].as_array().cloned().unwrap_or_default();
    let blows: Vec<_> = report["staging"].as_array().into_iter().flatten().enumerate().map(|(n, s)| {
        // The first stance entry is the first frame; the rest are the hits in order.
        let feet = stance.get(n + 1).map(|s| s["feet_cm"].clone());
        json!({
            "hit": n + 1,
            "t": s["t"],
            "gather_t": s["gather_t"],
            "ask": [
                { "q": "In the game view, is the hit a different, larger shape than the gather, or the same body with only the arms moved?", "measured": { "extent_m": round(&s["extent_m"]), "hip_drop": round(&s["hip_drop"]) } },
                { "q": "Does the trunk lean into the blow at the hit and sink, or stand upright over the legs?", "measured": { "lean_deg": round(&s["lean_deg"]), "bend_deg": round(&s["bend_deg"]) } },
                { "q": "At the hit, does the weapon (or the striking limb) cross the screen in the game view, long and clear of the body, rather than pointing at the camera or hidden behind her?" },
                { "q": "From the game camera, do the legs read apart, the body set on them?", "measured": { "feet_cm_at_hit": feet } },
            ],
        })
    }).collect();
    json!({
        "image": image.display().to_string(),
        "how": "each blow is two columns: the game camera and three-quarter, gathered pose above, hit below. Look and answer each question in a word or two before the next edit; where the answer is no, push that key pose",
        "blows": blows,
    })
}

/// The report as an agent reads it each round: every error and warning in full, each hint only
/// as its code and how often, a few numbers that say what kind of blow it is, and where the full
/// report, the sheet and the clip are. The full report is written beside the clip, so nothing is
/// lost, only not read every time.
pub fn brief(report: &serde_json::Value, full: &Path) -> serde_json::Value {
    use serde_json::{Value, json};
    let issues = report["issues"].as_array().cloned().unwrap_or_default();
    let mut hints: std::collections::BTreeMap<String, usize> = Default::default();
    let mut shown = Vec::new();
    for i in issues {
        let level = i["level"].as_str().unwrap_or("");
        let code = i["code"].as_str().unwrap_or("");
        // A tested remedy is worth reading in full whatever its level.
        if level == "error" || level == "warning" || code == "try" || code == "whole_body" {
            let mut kept = json!({ "level": level, "code": code, "message": i["message"] });
            if let Some(t) = i["t"].as_f64() {
                kept["t"] = json!((t * 1000.0).round() / 1000.0);
            }
            shown.push(kept);
        } else {
            *hints.entry(code.to_string()).or_default() += 1;
        }
    }
    let errors = shown.iter().filter(|i| i["level"] == "error").count();
    let pick = |k: &str| report.get(k).cloned().unwrap_or(Value::Null);
    let mut numbers = serde_json::Map::new();
    for k in ["seconds", "hit_at", "swing_turn_deg", "silhouette_m2", "weight_on_left_at_hit", "peak_tip_speed_mps"] {
        if !pick(k).is_null() {
            numbers.insert(k.into(), pick(k));
        }
    }
    if let Some(worst) = report.get("foot_slide_worst") {
        numbers.insert("foot_slide_worst".into(), worst.clone());
    }
    if let Some(share) = report.pointer("/chain/trunk_share") {
        numbers.insert("trunk_share".into(), share.clone());
    }
    json!({
        "name": pick("name"),
        "errors": errors,
        "issues": shown,
        "hints": hints,
        "numbers": numbers,
        "applied": pick("applied"),
        "review": pick("review"),
        "files": { "report": full.display().to_string(), "sheet": pick("sheet"), "review": report.pointer("/review/image").cloned().unwrap_or(Value::Null), "clip": pick("clip") },
        "more": "hints are listed by code only; the full report, with every message, the keys and the grip, is in files.report",
    })
}

/// Writes the full report beside the clip and returns where.
pub fn save_report(report: &serde_json::Value, out: &Path) -> Result<std::path::PathBuf, String> {
    let name = report["name"].as_str().unwrap_or("motion");
    let file = std::path::absolute(out.join(format!("{name}.report.json"))).map_err(|e| e.to_string())?;
    std::fs::write(&file, serde_json::to_string_pretty(report).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    Ok(file)
}

/// The issues as the clip's profile judges them: the checks its kind turns off dropped, the
/// levels it changes changed. Every path that reports on a clip ends here, so a motion and its
/// clip.json are judged alike.
pub fn settle(clip: &Clip, issues: &mut Vec<check::Issue>) {
    issues.retain(|i| clip.profile.judges(i.code));
    for i in issues {
        i.level = clip.profile.level(i.level, i.code);
    }
}

/// A finished clip read from disk, as every command reads one.
pub struct Opened {
    pub clip: Clip,
    /// The body its rotations are tried on.
    pub skeleton: skeleton::Skeleton,
    /// The file as written, for what it left the judge to assume.
    pub text: String,
    /// The clip in this tool's format: a record laid into the world, a BVH file read.
    pub world: String,
    pub record: Option<record::Record>,
}

/// Read a finished clip: a `*.clip.json` (this tool's or an exporter's), a game's record, a
/// built-in reference (`ual:sword_b`) or motion capture in BVH, which is read onto this
/// skeleton and written to `out/<name>.clip.json`. A record is put on the skeleton it was taken
/// on unless `body` names another, and holds nothing unless it says what or `weapon` does.
/// Judged by `harness` over the clip's own kind.
pub fn open(path: &str, body: Option<&skeleton::Skeleton>, weapon: Option<spec::Weapon>, harness: &Harness, out: &Path) -> Result<Opened, String> {
    let fail = |e: String| format!("{path}: {e}");
    let text = if path.to_ascii_lowercase().ends_with(".bvh") {
        let raw = std::fs::read_to_string(path).map_err(|e| fail(e.to_string()))?;
        let name = Path::new(path).file_stem().map_or("bvh".into(), |s| s.to_string_lossy().to_string());
        safe_name(&name)?;
        let clip = bvh::to_clip(&raw, &name, &format!("{name}.bvh, read from BVH")).map_err(fail)?;
        std::fs::create_dir_all(out).map_err(|e| e.to_string())?;
        std::fs::write(out.join(format!("{name}.clip.json")), &clip).map_err(|e| e.to_string())?;
        clip
    } else {
        measure::read(path)?
    };
    let record = record::of(&text).map_err(fail)?;
    let (skeleton, world, weapon) = match &record {
        Some(_) => {
            let skeleton = match (body, record::skeleton(&text).map_err(fail)?) {
                (Some(b), _) => b.clone(),
                (None, Some(s)) => s,
                (None, None) => skeleton::Skeleton::default(),
            };
            let world = record::in_world(&text, &skeleton).map_err(fail)?;
            let named = serde_json::from_str::<serde_json::Value>(&world).map_err(|e| e.to_string())?.get("weapon").is_some();
            let held = weapon.or_else(|| (!named).then(|| spec::Weapon { kind: spec::Kind::Empty, ..Default::default() }));
            (skeleton, world, held)
        }
        None => (body.cloned().unwrap_or_default(), text.clone(), weapon),
    };
    let mut clip = measure::import(&world, &skeleton, weapon).map_err(fail)?;
    harness.apply(&mut clip)?;
    Ok(Opened { clip, skeleton, text, world, record })
}

/// A finished clip judged in full, as `tametsume <file>` prints it and the MCP server returns it:
/// joint limits, the report, for a game's record its own facts and sheets (written to `out`),
/// and what the file left the judge to assume.
pub fn judge_path(path: &str, body: Option<&skeleton::Skeleton>, weapon: Option<spec::Weapon>, harness: &Harness, out: &Path) -> Result<(serde_json::Value, Clip), String> {
    let Opened { clip, skeleton, text, world, record } = open(path, body, weapon, harness, out)?;
    let found = judge_with(&world, &skeleton, &clip.profile.joints).map_err(|e| format!("{path}: {e}"))?;
    let mut report = check::check(&clip, None);
    let mut judged = serde_json::json!({ "clip": path, "joint_limits": found });
    if let Some(record) = record {
        let mut played = record::judge(&record, &clip, &mut report.issues);
        // The strands round their worst moment, tick by tick, from behind and the side.
        let mut scratch = Vec::new();
        if let (_, Some(worst)) = strands::judge(&record.strands, record.strand_rest, &mut scratch) {
            if let Some(picture) = strands::sheet(&record.strands, worst.tick, &worst.why) {
                std::fs::create_dir_all(out).map_err(|e| e.to_string())?;
                let file = out.join(format!("{}.strands.png", clip.name));
                picture.save(&file)?;
                played["strands_sheet"] = serde_json::json!({ "file": file.display().to_string(), "tick": worst.tick, "why": worst.why });
            }
        }
        // The record on one clock: inputs, clips, events, still stretches and speeds.
        let (picture, mut lanes) = record::timeline(&record, &clip, &clip.name);
        std::fs::create_dir_all(out).map_err(|e| e.to_string())?;
        let file = out.join(format!("{}.timeline.png", clip.name));
        picture.save(&file)?;
        lanes["sheet"] = serde_json::json!(file.display().to_string());
        played["timeline"] = lanes;
        judged["record"] = played;
    }
    settle(&clip, &mut report.issues);
    judged["report"] = serde_json::to_value(&report).map_err(|e| e.to_string())?;
    judged["assumed"] = serde_json::json!(measure::assumed(&text));
    Ok((judged, clip))
}

/// Joint-limit report for a `*.clip.json`, whether this tool made it or an exporter did.
/// A clip holds no body, so `body` says whose arms and trunk its rotations are tried on.
pub fn judge(text: &str, body: &skeleton::Skeleton) -> Result<Vec<limits::Violation>, String> {
    judge_with(text, body, &Default::default())
}

/// `judge` with the ranges a kind replaces (its profile's `joints`).
pub fn judge_with(text: &str, body: &skeleton::Skeleton, ranges: &std::collections::BTreeMap<String, [f32; 2]>) -> Result<Vec<limits::Violation>, String> {
    #[derive(serde::Deserialize)]
    struct External {
        bones: Vec<String>,
        rotations: Vec<Vec<[f32; 4]>>,
    }
    let clip: External = serde_json::from_str(text).map_err(|e| e.to_string())?;
    let slot: Vec<Option<usize>> = skeleton::NAMES[..skeleton::BODY]
        .iter()
        .map(|name| clip.bones.iter().position(|b| b == name))
        .collect();
    if slot.iter().any(Option::is_none) {
        return Err("the clip does not drive all the body bones".into());
    }
    let frames: Vec<Vec<glam::Quat>> = clip
        .rotations
        .iter()
        .map(|f| slot.iter().map(|s| glam::Quat::from_array(f[s.unwrap()]).normalize()).collect())
        .collect();
    let mut found = limits::scan_with(frames.iter().map(Vec::as_slice), ranges);
    found.extend(limits::snaps(frames.iter().map(Vec::as_slice)));
    let popped = limits::pops(frames.iter().map(Vec::as_slice));
    found.extend(popped.into_iter().map(|mut v| {
        v.joint.push_str(" pop");
        v
    }));
    found.extend(limits::wings(frames.iter().map(Vec::as_slice), &[]));
    let places: Vec<_> = frames.iter().map(|f| limits::pose(body, f)).collect();
    found.extend(limits::buried(body, places.iter().map(Vec::as_slice).zip(frames.iter().map(Vec::as_slice))));
    Ok(found)
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod author_tests;
