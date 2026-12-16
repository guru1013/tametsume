//! What a motion is meant to be, and so which checks judge it and how strictly.
//!
//! A motion file says `kind = "katana_cut"` (or `--kind` on the command line). The kind names a
//! profile under `profiles/`, which starts from `default.toml` (or from the kind named in its
//! `base`) and changes only what that kind of motion does differently. The motion's own
//! `[checks]` table and a `--profile file.toml` are laid over it last. Every value says in
//! `[basis]` what it rests on: reference clips of that kind, accepted clips, or measurements.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The built-in profiles, by kind.
pub const KINDS: &[(&str, &str)] = &[
    ("default", include_str!("../profiles/default.toml")),
    ("katana_cut", include_str!("../profiles/katana_cut.toml")),
    ("finisher", include_str!("../profiles/finisher.toml")),
    ("iai_draw", include_str!("../profiles/iai_draw.toml")),
    ("sheathe", include_str!("../profiles/sheathe.toml")),
    ("parry", include_str!("../profiles/parry.toml")),
    ("launcher_rise", include_str!("../profiles/launcher_rise.toml")),
    ("thrust", include_str!("../profiles/thrust.toml")),
    ("spin", include_str!("../profiles/spin.toml")),
    ("aerial", include_str!("../profiles/aerial.toml")),
    ("acrobatics", include_str!("../profiles/acrobatics.toml")),
    ("kick", include_str!("../profiles/kick.toml")),
    ("punch", include_str!("../profiles/punch.toml")),
    ("guard", include_str!("../profiles/guard.toml")),
    ("hit_react", include_str!("../profiles/hit_react.toml")),
    ("idle", include_str!("../profiles/idle.toml")),
    ("dance", include_str!("../profiles/dance.toml")),
    ("dash", include_str!("../profiles/dash.toml")),
    ("carry", include_str!("../profiles/carry.toml")),
    ("hammer_smash", include_str!("../profiles/hammer_smash.toml")),
    ("playback", include_str!("../profiles/playback.toml")),
];

/// The resolved harness a motion is judged by.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    /// The kind it was resolved from.
    pub kind: String,
    /// Codes not judged at all for this kind.
    pub off: Vec<String>,
    /// Codes this kind raises from a hint to a warning: what is a matter of taste elsewhere is
    /// a fault here (`swing_scoop` in a sword cut).
    #[serde(default)]
    pub warn: Vec<String>,
    /// How a sword may sit in the fist in each phase of a cut (`grip_off`), by the names in
    /// `measure::PHASES`: `[grip.impact] angle = [10, 80]`.
    pub grip: BTreeMap<String, Band>,
    /// Frames out of the grip band in a row before `grip_off` (any number at a hit).
    pub grip_frames: usize,
    /// The most degrees the edge may be off the way the tip travels on a cutting frame:
    /// `swing` before the hit and `after` it (`edge_trails`), `hit` on the hit frame
    /// (`flat_cut`). Left out, not judged.
    pub edge: BTreeMap<String, f32>,
    /// Frames over it in a row before `edge_trails`.
    pub edge_frames: usize,
    /// Centimetres of weapon in the arm pocket that count as tucked (`blade_tucked`).
    pub tuck_cm: f32,
    /// Tucked frames in a row before `blade_tucked` (any number at a hit).
    pub tuck_frames: usize,
    /// Degrees the tip may rise through a hit before `swing_scoop`.
    pub scoop_deg: f32,
    /// `stiff_hit`: the hit reads like the first pose unless the hips drop this far...
    pub stiff_hit_drop_cm: f32,
    /// ...or the feet spread this much further.
    pub stiff_hit_step_cm: f32,
    /// Degrees the weapon may turn in one frame (`blink_swing`).
    pub blink_swing_deg: f32,
    /// A hand crossing more than this share of its arm in one frame (`hand_jump`).
    pub hand_step: f32,
    /// Centimetres a planted foot must move in one frame to count as sliding (`foot_slide`).
    pub foot_slide_step_cm: f32,
    /// Centimetres planted feet may drag over the whole motion (`foot_slide`).
    pub foot_slide_cm: f32,
    /// Frames held still before a blow under `tsume` (`no_tame`).
    pub tame_frames: u32,
    /// Degrees the spine must curve gathered or at the hit under `tsume` (`stiff_spine`).
    pub spine_bend_deg: f32,
    /// Degrees the trunk must lean gathered or at the hit under `tsume` (`upright_trunk`).
    pub trunk_lean_deg: f32,
    /// Degrees of lean and share of the leg the pelvis drops at a grounded hit, one of which
    /// it must reach (`small_hit`).
    pub small_hit: [f32; 2],
    /// Seconds by which the first hit must land (`late_hit`), for a parry; none for most kinds.
    #[serde(default)]
    pub hit_by_s: Option<f32>,
    /// Seconds a loop may run, shortest and longest (`loop_length`).
    pub loop_s: [f32; 2],
    /// How much of each blow's push the knees take under `[feel] track` when the motion's
    /// `[track] root` does not say: 0 keeps the pelvis as compiled.
    #[serde(default = "knees_give")]
    pub track_root: f32,
    /// Joint ranges in place of the general body's, by joint name without its side
    /// (`"hip flex" = [-45, 160]`), for kinds a trained body does (`joint_limit`).
    #[serde(default)]
    pub joints: BTreeMap<String, [f32; 2]>,
    /// What each value rests on, by field name.
    #[serde(default)]
    pub basis: BTreeMap<String, String>,
}

fn knees_give() -> f32 {
    2.0
}

/// The grip one phase of a cut accepts.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Band {
    /// Degrees between the forearm (elbow to wrist) and the blade, 0 in line.
    pub angle: [f32; 2],
    /// Sideways wrist bend, negative toward the little finger (ulnar).
    pub deviation: [f32; 2],
}

impl Band {
    /// How far a grip lies outside this band, degrees, and which measure: 0 inside.
    pub fn outside(&self, angle: f32, deviation: f32) -> (f32, &'static str) {
        let a = (self.angle[0] - angle).max(angle - self.angle[1]).max(0.0);
        let d = (self.deviation[0] - deviation).max(deviation - self.deviation[1]).max(0.0);
        if d >= a { (d, "deviation") } else { (a, "angle") }
    }
}

impl Default for Profile {
    fn default() -> Self {
        resolve("default", &[]).expect("the default profile parses")
    }
}

impl Profile {
    /// Whether issues with this code are reported.
    pub fn judges(&self, code: &str) -> bool {
        !self.off.iter().any(|c| c == code)
    }

    /// The level an issue is reported at under this kind.
    pub fn level(&self, level: &'static str, code: &str) -> &'static str {
        if level == "hint" && self.warn.iter().any(|c| c == code) { "warning" } else { level }
    }
}

/// The names of the built-in kinds.
pub fn kinds() -> impl Iterator<Item = &'static str> {
    KINDS.iter().map(|k| k.0)
}

fn table_of(kind: &str, depth: u32) -> Result<toml::Table, String> {
    let text = KINDS
        .iter()
        .find(|k| k.0 == kind)
        .map(|k| k.1)
        .ok_or_else(|| format!("unknown kind `{kind}`; the kinds are {}", kinds().collect::<Vec<_>>().join(", ")))?;
    let own: toml::Table = text.parse().map_err(|e: toml::de::Error| format!("profile `{kind}`: {e}"))?;
    if kind == "default" {
        return Ok(own);
    }
    if depth > 8 {
        return Err(format!("profile `{kind}`: `base` chain too long"));
    }
    let base = own.get("base").and_then(|b| b.as_str()).unwrap_or("default");
    let mut table = table_of(base, depth + 1)?;
    lay(&mut table, &own);
    Ok(table)
}

fn names(v: Option<&toml::Value>) -> Vec<String> {
    v.and_then(|v| v.as_array()).map(|a| a.iter().filter_map(|s| s.as_str().map(String::from)).collect()).unwrap_or_default()
}

/// Lay `over` on `table`: `off` and `warn` add codes, `on` takes codes out of `off` again,
/// tables (`basis`, `joints`, `grip`) merge entry by entry, and every other value replaces.
pub fn lay(table: &mut toml::Table, over: &toml::Table) {
    for (key, value) in over {
        match key.as_str() {
            "base" | "kind" => {}
            "off" | "warn" => {
                let mut list = names(table.get(key));
                for code in names(Some(value)) {
                    if !list.contains(&code) {
                        list.push(code);
                    }
                }
                table.insert(key.clone(), list.into());
            }
            "on" => {
                let on = names(Some(value));
                let off: Vec<String> = names(table.get("off")).into_iter().filter(|c| !on.contains(c)).collect();
                table.insert("off".into(), off.into());
            }
            // Tables (`basis`, `joints`) merge entry by entry.
            _ if value.is_table() => {
                let mut merged = table.get(key).and_then(|b| b.as_table()).cloned().unwrap_or_default();
                merged.extend(value.as_table().cloned().unwrap_or_default());
                table.insert(key.clone(), merged.into());
            }
            _ => {
                table.insert(key.clone(), value.clone());
            }
        }
    }
}

/// The profile of `kind` with `layers` laid over it in order (the motion's `[checks]`, then a
/// `--profile` file).
pub fn resolve(kind: &str, layers: &[toml::Table]) -> Result<Profile, String> {
    let mut table = table_of(kind, 0)?;
    for layer in layers {
        lay(&mut table, layer);
    }
    table.insert("kind".into(), kind.into());
    table.remove("base");
    let profile: Profile = table.try_into().map_err(|e: toml::de::Error| format!("profile `{kind}`: {e}"))?;
    if let Some(name) = profile.edge.keys().find(|k| !["swing", "hit", "after"].contains(&k.as_str())) {
        return Err(format!("profile `{kind}`: no edge limit `{name}`; they are swing, hit, after"));
    }
    if let Some(name) = profile.grip.keys().find(|k| !crate::measure::PHASES.contains(&k.as_str())) {
        return Err(format!("profile `{kind}`: no phase `{name}`; the phases are {}", crate::measure::PHASES.join(", ")));
    }
    if let Some(name) = crate::measure::PHASES.iter().find(|p| !profile.grip.contains_key(**p)) {
        return Err(format!("profile `{kind}`: no grip band for the `{name}` phase"));
    }
    Ok(profile)
}

/// A `--profile file.toml`: its `base` (if any) and the rest as a layer.
pub fn read_file(text: &str) -> Result<(Option<String>, toml::Table), String> {
    let table: toml::Table = text.parse().map_err(|e: toml::de::Error| e.to_string())?;
    let base = table.get("base").and_then(|b| b.as_str()).map(String::from);
    Ok((base, table))
}
