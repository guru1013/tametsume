//! What a report covers: which checks were switched off and why, what was judged only in part,
//! and what one clip on its own cannot show. A report with no issues says nothing about what it
//! did not look at; this says what that is, so a clean report is not read as a clean game.

use crate::compile::Clip;
use serde::Serialize;

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct Off {
    pub code: String,
    /// Who switched it off: the kind's profile, the motion's own `[checks]`, or a profile file.
    pub by: String,
    /// The reason written beside it (`[basis] off`, or a `[basis]` entry named after the code).
    pub why: Option<String>,
}

#[derive(Serialize, Debug, Clone)]
pub struct Coverage {
    pub kind: String,
    pub off: Vec<Off>,
    /// Checks that ran over only part of the clip, and why.
    pub partly: Vec<String>,
    /// What judging one clip cannot see, whatever it finds.
    pub unchecked: Vec<&'static str>,
}

/// What no check of a single clip sees.
pub const UNCHECKED: [&str; 5] = [
    "how the game enters and leaves this clip: blends, cancels and the pose it was drawn in before (judge a record: godot/tametsume_record.gd)",
    "the clip played otherwise than as written: a loop over part of it, another rate, a different length (tametsume play)",
    "the clip as exported and imported: keys dropped or resampled on the way into the game (tametsume compare <clip> <record>)",
    "the skinned surfaces: clothes, soles and hands against each other (tametsume-parts assemble --check)",
    "what the game camera, lights and effects show over it",
];

pub fn of(clip: &Clip) -> Coverage {
    let profile = &clip.profile;
    let kind_only = crate::profile::resolve(&profile.kind, &[]).ok();
    let motion_off: Vec<String> = clip.checks.get("off").and_then(|v| v.as_array()).map_or(Vec::new(), |a| a.iter().filter_map(|s| s.as_str().map(String::from)).collect());
    let motion_basis = clip.checks.get("basis").and_then(|b| b.as_table());
    let off = profile
        .off
        .iter()
        .map(|code| {
            let by_kind = kind_only.as_ref().is_some_and(|k| k.off.contains(code));
            let (by, why) = if by_kind {
                let basis = &kind_only.as_ref().unwrap().basis;
                (format!("kind `{}`", profile.kind), basis.get(code).or(basis.get("off")).cloned())
            } else if motion_off.contains(code) {
                let why = motion_basis.and_then(|b| b.get(code).or(b.get("off"))).and_then(|v| v.as_str()).map(String::from);
                ("the motion's [checks]".to_string(), why)
            } else {
                ("a profile file".to_string(), profile.basis.get(code).cloned())
            };
            Off { code: code.clone(), by, why }
        })
        .collect();
    let mut partly = Vec::new();
    let air = clip.frames.iter().filter(|f| f.air > 0.5).count();
    if air > 0 {
        partly.push(format!("{air} of {} frames are in the air: the feet are not held to the floor there (foot_slide, floor contact)", clip.frames.len()));
    }
    if clip.floating {
        partly.push("[float]: no floor the whole clip, so nothing that needs one is judged (foot_slide, stiff_hit, arms_only)".into());
    }
    if clip.looping {
        partly.push("a loop: its two ends are compared (loop_seam), as the whole clip played round; a loop over part of it is not".into());
    }
    if clip.tsume <= 0.0 {
        partly.push("no [feel] tsume: the staging checks (no_tame, stiff_spine, upright_trunk) are not judged".into());
    }
    Coverage { kind: profile.kind.clone(), off, partly, unchecked: UNCHECKED.to_vec() }
}
