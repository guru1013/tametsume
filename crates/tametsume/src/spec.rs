//! The motion file. All positions and directions are `[right, up, forward]` from the
//! character's point of view, in metres.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub type V3 = [f32; 3];

/// A hand shape by name, or how far each finger is curled (0..1), thumb first.
#[derive(Deserialize, Clone)]
#[serde(untagged)]
pub enum HandSpec {
    Name(String),
    Curl([f32; 5]),
}

/// A pose lists only what differs from `from` (or from the standing default).
#[derive(Deserialize, Default, Clone)]
#[serde(deny_unknown_fields)]
pub struct PoseSpec {
    pub from: Option<String>,
    /// Pelvis offset from standing. `up` is negative to crouch.
    pub hips: Option<V3>,
    /// `[yaw, pitch, roll]` degrees. Positive: turn right, lean forward, lean right.
    pub hips_turn: Option<V3>,
    /// Degrees the whole character is rotated, feet and weapons included: spins. Positive
    /// turns right; keep counting past 360 so the turn does not unwind.
    pub spin: Option<f32>,
    /// Degrees the whole body turns head over heels about the pelvis: flips. Positive goes
    /// forward (a front flip), negative back; count past 360 as with `spin`. Off the ground.
    pub flip: Option<f32>,
    /// Degrees the whole body rolls sideways about the pelvis: cartwheels and side flips.
    /// Positive rolls toward the right hand.
    pub tumble: Option<f32>,
    /// Chest twist and bend relative to the pelvis.
    pub chest_turn: Option<V3>,
    /// The lower back, as `chest_turn`, when it should bend differently from the chest: an
    /// S curve or a pushed-out belly. Without it the spine bends evenly.
    pub waist_turn: Option<V3>,
    /// Head direction relative to the character, not the chest: the eyes stay on target.
    pub head_turn: Option<V3>,
    /// Right wrist, measured from the ground point under the pelvis.
    pub right_hand: Option<V3>,
    /// Where the elbow points. This and the other directions (`blade`, the knees) may be
    /// written as a vector or by name, as `reach`'s `toward` is: `"out_down"`.
    pub right_elbow: Option<Toward>,
    /// Direction the blade points.
    pub blade: Option<Toward>,
    /// Direction of the second sword (`dual`).
    pub left_blade: Option<Toward>,
    /// Left wrist. Ignored when `two_handed` is true.
    pub left_hand: Option<V3>,
    pub left_elbow: Option<Toward>,
    /// A free left hand bent at the wrist, in degrees: [bend, sideways], read as the report's
    /// `left wrist bend` and `left wrist sideways` read them (bend -80 to 85, sideways -45 to
    /// 50). Unwritten, the hand hangs straight off the forearm. Ignored on a weapon.
    pub left_wrist: Option<[f32; 2]>,
    /// The same for an empty right hand (`[weapon] kind = "empty"`), read as `right wrist bend`
    /// and `right wrist sideways`. Ignored while the hand holds a weapon.
    pub right_wrist: Option<[f32; 2]>,
    /// The left hand holds the grip below the right hand.
    pub two_handed: Option<bool>,
    /// Off the ground (a jump, a dive): the floor is not there for the feet or the weapon.
    /// The game moves the body; the pose stays at standing height.
    pub air: Option<bool>,
    /// Hand shapes, see `hand.rs`. Default: the weapon hand grips, a free hand relaxes.
    pub left_fingers: Option<HandSpec>,
    pub right_fingers: Option<HandSpec>,
    /// Ankle positions, measured from the character's origin (they do not follow the pelvis).
    pub left_foot: Option<V3>,
    pub right_foot: Option<V3>,
    /// `[yaw, pitch]` degrees of each foot. Positive pitch raises the heel; the ankle rises
    /// as far as needed to keep the toes out of the floor.
    pub left_foot_turn: Option<[f32; 2]>,
    pub right_foot_turn: Option<[f32; 2]>,
    /// Degrees between the weapon hand's forearm and the weapon, which the solver reaches by
    /// swinging the elbow and rolling the forearm rather than by bending the wrist. Captured
    /// katana cuts hold 70 to 105, about 80 most of the time (the default it steers toward
    /// unwritten); smaller points the blade along the forearm, larger cocks it back.
    pub grip: Option<f32>,
    /// Where each knee points, as the elbow hints do. Left out, a knee points forward and a
    /// little toward its foot. A deep lunge's back knee usually wants to point down and in.
    pub left_knee: Option<Toward>,
    pub right_knee: Option<Toward>,
    /// The shoulder girdle, `[raise, forward]` degrees from the chest: up toward the ear, and
    /// rounded forward. Left out, the solver shrugs it after where the hand goes. Written by
    /// `tametsume keys` from capture, whose shoulders move their own way.
    pub left_shrug: Option<[f32; 2]>,
    pub right_shrug: Option<[f32; 2]>,
    /// `"chest"` writes `right_hand`, `left_hand`, the elbow hints and `blade` as seen from the
    /// chest of a body standing straight: dropping the hips and turning the trunk then carry the
    /// arms along instead of leaving the hands where they were over the floor. `"floor"`, the
    /// default, measures hands from the floor under the pelvis.
    pub arms: Option<Arms>,

    // ---- The pose described: what the body does, in words and numbers. Each is turned into
    // the fields above, so a pose may mix them; a field written as a number in the same pose
    // is overridden by its description.
    /// How low the body sinks, as a share of the leg: 0 standing, 0.15 a fencing lunge, 0.3 a
    /// deep fighting stance, 0.5 a squat. Sets `hips`' height.
    pub crouch: Option<f32>,
    /// How far the trunk leans, degrees: forward (negative back), or `[forward, right]` to tilt
    /// it sideways too. Split evenly between the pelvis and the chest above it, as a spine
    /// bends. Sets the pitch (and the roll) of `hips_turn` and `chest_turn`.
    pub lean: Option<Lean>,
    /// Which way the hips face, degrees right of forward: 0 square on, 45 half side-on, 90
    /// side-on as in a thrust or a fencing guard. Sets the yaw of `hips_turn`.
    pub face: Option<f32>,
    /// How far the chest turns against the hips, degrees, positive to the right: the coil of
    /// a wind-up, the uncoil through a blow. Sets the yaw of `chest_turn`.
    pub twist: Option<f32>,
    /// Where the feet stand around the pelvis: `{ width = 0.5, depth = 0.6, front = "left" }`,
    /// metres between the ankles across and front to back, and which foot is in front. Sets
    /// both feet flat on the floor.
    pub stance: Option<Stance>,
    /// Which foot carries the body, and how much of it: `{ foot = "left", share = 0.7 }`. The
    /// feet stay where they are; the pelvis moves over that foot, drops on the free side and the
    /// chest tilts back over the standing leg, as a body at rest shifts its weight. 0.5 is even,
    /// 1 all of it. Sets the across and front-to-back of `hips` and the roll of `hips_turn` and
    /// `chest_turn`.
    pub weight_on: Option<WeightOn>,
    /// One foot moved from where the pose it comes from has it: `{ foot = "right", forward =
    /// 0.4, side = 0.1, up = 0 }`, metres. A step in, a step back (negative), a knee lifted.
    pub step: Option<Step>,
    /// Where the head looks: a direction of the body by name or vector, or `"target"`. Sets
    /// `head_turn`'s yaw and pitch.
    pub look: Option<Toward>,
    /// A hand sent out from its shoulder: `{ hand = "right", toward = "forward", extend = 0.9 }`.
    /// `toward` is a direction of the body, `[right, up, forward]` or named (`forward`, `back`,
    /// `up`, `down`, `out` away from the body's middle, `across` past it, joined with `_`:
    /// `forward_up`), or `"target"`; `extend` is the share of the arm's length, 1 straight. The shoulder is
    /// where the crouch, lean and twist of this pose put it. Several hands: a list.
    pub reach: Option<OneOrMany<Reach>>,
    /// `"left"`, `"right"` or both: that arm hangs loose from its shoulder, straight down under
    /// gravity whatever the trunk does, the elbow a little bent and pointing back, the wrist and
    /// fingers relaxed. A hand, elbow, wrist or fingers written in the same pose win.
    pub hang: Option<OneOrMany<Side>>,
}

#[derive(Deserialize, Clone, Copy, Debug)]
#[serde(untagged)]
pub enum Lean {
    Forward(f32),
    Both([f32; 2]),
}

#[derive(Deserialize, Clone, Debug)]
#[serde(untagged)]
pub enum OneOrMany<T> {
    One(T),
    Many(Vec<T>),
}

impl<T> OneOrMany<T> {
    pub fn all(&self) -> &[T] {
        match self {
            OneOrMany::One(t) => std::slice::from_ref(t),
            OneOrMany::Many(v) => v,
        }
    }
}

#[derive(Deserialize, Clone, Copy, PartialEq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    Left,
    Right,
}

#[derive(Deserialize, Clone, Copy, Debug)]
#[serde(deny_unknown_fields)]
pub struct Stance {
    pub width: f32,
    #[serde(default)]
    pub depth: f32,
    #[serde(default = "left")]
    pub front: Side,
}

fn left() -> Side {
    Side::Left
}

#[derive(Deserialize, Clone, Copy, Debug)]
#[serde(deny_unknown_fields)]
pub struct WeightOn {
    pub foot: Side,
    pub share: f32,
}

#[derive(Deserialize, Clone, Copy, Debug)]
#[serde(deny_unknown_fields)]
pub struct Step {
    pub foot: Side,
    #[serde(default)]
    pub forward: f32,
    #[serde(default)]
    pub side: f32,
    #[serde(default)]
    pub up: f32,
}

#[derive(Deserialize, Clone, Debug)]
#[serde(untagged)]
pub enum Toward {
    Named(String),
    Vector(V3),
}

impl Toward {
    /// `"target"`: toward the motion's `target`, settled once the rest of the pose is.
    pub fn is_target(&self) -> bool {
        matches!(self, Toward::Named(n) if n == "target")
    }
}

#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct Reach {
    pub hand: Side,
    pub toward: Toward,
    #[serde(default = "full")]
    pub extend: f32,
}

fn full() -> f32 {
    0.9
}

#[derive(Deserialize, Clone, Copy, Default, PartialEq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum Arms {
    #[default]
    Floor,
    Chest,
}

/// Which way round a weapon swings into a key.
#[derive(Deserialize, Clone, Copy, PartialEq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum Arc {
    /// The shorter way, the default.
    Short,
    /// The longer way round: a big cut that passes behind or over.
    Long,
    /// Whichever way passes in front of the body.
    Front,
    /// Whichever way passes behind the body.
    Back,
}

#[derive(Deserialize, Serialize, Clone, Copy, Default, PartialEq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum Strike {
    /// The weapon's tip, or the right fist when empty-handed.
    #[default]
    Weapon,
    LeftHand,
    RightHand,
    LeftFoot,
    RightFoot,
}

impl Strike {
    pub fn is_foot(self) -> bool {
        matches!(self, Strike::LeftFoot | Strike::RightFoot)
    }
    pub fn name(self) -> &'static str {
        match self {
            Strike::Weapon => "blade",
            Strike::LeftHand => "left hand",
            Strike::RightHand => "right hand",
            Strike::LeftFoot => "left foot",
            Strike::RightFoot => "right foot",
        }
    }
}

#[derive(Deserialize, Clone, Copy, Default, PartialEq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum Ease {
    Linear,
    #[default]
    Smooth,
    /// Fast start, long settle into the pose: winding up, absorbing.
    Out,
    /// Explodes then brakes hard.
    Snap,
    /// Slow start, arrives at full speed: swinging into a hit.
    In,
}

/// Keys as written, with each `hold` spelled out as a second key on the same pose.
fn held_keys<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<KeySpec>, D::Error> {
    let written: Vec<KeySpec> = Deserialize::deserialize(d)?;
    let mut out = Vec::with_capacity(written.len());
    for k in written {
        if k.hold < 0.0 {
            return Err(serde::de::Error::custom(format!("key at t = {}: `hold` must not be negative", k.t)));
        }
        let end = (k.hold > 0.0).then(|| KeySpec {
            t: k.t + k.hold,
            pose: k.pose.clone(),
            ease: Ease::Linear,
            follow: 0.0,
            hit: false,
            // What the key it holds strikes with, so a blow aimed with `at` stays where it landed.
            strike: k.strike,
            at: None,
            release: false,
            stop: 0.0,
            hold: 0.0,
            tuck_ok: k.tuck_ok,
            plane: None,
            brace: None,
            via: None,
            arc: None,
            held: true,
        });
        out.push(k);
        out.extend(end);
    }
    Ok(out)
}

#[derive(Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct KeySpec {
    /// Seconds.
    pub t: f32,
    pub pose: String,
    /// How the motion travels from the previous key to this one.
    #[serde(default)]
    pub ease: Ease,
    /// Overshoot after arriving, as a fraction of the distance just travelled.
    #[serde(default)]
    pub follow: f32,
    /// This key is the moment the blow lands.
    #[serde(default)]
    pub hit: bool,
    /// Hit-stop to hold on this key when the blow connects, in seconds. Not baked into the
    /// clip: the game freezes at run time, and only the preview video holds it.
    #[serde(default)]
    pub stop: f32,
    /// Seconds to stay exactly on this pose before moving on, so a game frame lands on it
    /// (an aim, a contact). Written as a second key on the same pose; drift leaves it still.
    #[serde(default)]
    pub hold: f32,
    /// What lands the blow at a hit key: the weapon (default), or a hand or foot for a punch
    /// or kick. The impact speed, its timing and the whole-body chain are measured on it.
    #[serde(default)]
    pub strike: Strike,
    /// At a hit: where the blow lands (or `"target"`, the motion's `target`), `[right, up,
    /// forward]` metres in the world the
    /// character starts in (as `[[contacts]]` write it): the weapon's tip, or the wrist or the
    /// toes of what `strike` names. The tool moves that hand or foot in this key until it
    /// arrives there, through any `spin`, `flip` or `tumble`; the rest of the pose is kept.
    #[serde(default)]
    pub at: Option<Toward>,
    /// The hands let go of a thrown object here. The clip's `events` give the time, where the
    /// hands are and how fast they move, for the game to launch it from.
    #[serde(default)]
    pub release: bool,
    /// The weapon may lie in the pocket between the arm and the trunk from the key before this
    /// one to the key after (a draw from or return to a sheath): no `blade_tucked` there.
    #[serde(default)]
    pub tuck_ok: bool,
    /// At a hit: the plane the cut should travel in, checked by `swing_plane`.
    #[serde(default)]
    pub plane: Option<Plane>,
    /// A blow met and thrown back (a parry that takes the hit, then drives it off): this key is
    /// where the body is pressed furthest (`"compress"`), drives back out (`"rebound"`) or is
    /// back on guard (`"recover"`), after the hit key that is the contact. The rebound is then
    /// judged as the blow, and the report's `brace` measures each stretch apart.
    #[serde(default)]
    pub brace: Option<Brace>,
    /// A point the weapon hand passes through on its way into this key, `[right, up, forward]`
    /// measured as `right_hand` is: half way there in time. Swings it wider than the plain arc.
    #[serde(default)]
    pub via: Option<V3>,
    /// Which way round the hand and the blade swing into this key: `"short"` (default),
    /// `"long"`, `"front"` or `"back"`.
    #[serde(default)]
    pub arc: Option<Arc>,
    /// Made by `hold`, not written.
    #[serde(skip)]
    pub held: bool,
}

/// A stage of a blow met and thrown back, after its contact (`Key::brace`).
#[derive(Deserialize, Clone, Copy, PartialEq, Debug, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Brace {
    Compress,
    Rebound,
    Recover,
}

/// The plane a cut travels in, as a hit key may ask for it.
#[derive(Deserialize, Clone, Copy, PartialEq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum Plane {
    /// Within 25 degrees of level.
    Level,
    /// 25 to 70 degrees, the tip falling through the hit (kesa-giri).
    DiagonalDown,
    /// 25 to 70 degrees, the tip rising through the hit (kiri-age).
    DiagonalUp,
    /// Over 65 degrees: straight down or up.
    Vertical,
}

#[derive(Deserialize, Clone, Copy, Default, PartialEq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    #[default]
    Sword,
    /// A second sword in the left hand, aimed with `left_blade`.
    Dual,
    Hammer,
    Staff,
    /// `blade` aims the barrel: it continues the fingers.
    Pistol,
    /// Nothing held: the hand follows the forearm, and the palm is what hits. `blade`,
    /// `length` and `handle` are ignored.
    #[serde(alias = "none")]
    Empty,
}

#[derive(Deserialize, Clone, Copy)]
#[serde(default, deny_unknown_fields)]
pub struct Weapon {
    pub kind: Kind,
    /// Distance from the grip to the far end, and from the grip to the butt.
    pub length: f32,
    pub handle: f32,
    /// Degrees the weapon is mounted off square to the hand; match the game's attachment.
    pub tilt: f32,
    /// Degrees the weapon leans from square toward the fingertips, as a haft lying
    /// diagonally across a palm does. Also part of the game's attachment.
    pub lean: f32,
    /// Two-handed: how far below the right hand the left one holds. Negative holds further up.
    pub gap: f32,
    /// Radius of a hammer's head, for the body and floor checks.
    pub head: f32,
    /// Kilograms, for `[physics]`. 0 takes the usual weight of the kind.
    pub mass: f32,
    /// The way the cutting side (or a hammer's face) points, in the weapon's own frame:
    /// `[0, 0, 1]` runs from the grip to the tip and `[0, -1, 0]`, the default, is the side
    /// the knuckles face, as in an ordinary sword grip. A weapon file gives it as `frame.edge`.
    pub edge: [f32; 3],
    /// Pistol only: the way the game sends the shot at each hit, `[right, up, forward]` in the
    /// body's frame, when the game fires along a fixed direction (straight ahead, say) rather
    /// than down the barrel. Left out, the shot goes where `blade` aims at the hit. Either way
    /// `muzzle_off` warns when the barrel points elsewhere.
    pub fires: Option<[f32; 3]>,
    /// A reversed grip (sakate, the blade trailing along the forearm): the blade leaves the
    /// fist on the little-finger side and the handle's butt on the thumb side. `length` and
    /// `handle` keep their meaning, grip to tip and grip to butt.
    pub reversed: bool,
    /// A weapon that floats by the right hand instead of being held (a spellbook, an orb):
    /// `{ at = [0.12, 0.08, 0.2], facing = [0, 0, 1], up = [0, 1, 0], lag = 0.1 }`. With
    /// `kind = "empty"`: the hand is free (`right_fingers`, `right_wrist`, a palm that strikes)
    /// and the weapon hangs `at` metres `[right, up, forward]` from the right wrist in the
    /// chest's frame, its front toward `facing` and its top toward `up` (also in the chest's
    /// frame), trailing the hand by `lag` seconds. clip.json `floats` gives it per frame for
    /// the game to place the weapon.
    pub floats: Option<Floats>,
}

#[derive(Deserialize, Clone, Copy, Debug, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Floats {
    pub at: [f32; 3],
    #[serde(default = "ahead")]
    pub facing: [f32; 3],
    #[serde(default = "upward")]
    pub up: [f32; 3],
    #[serde(default = "trail")]
    pub lag: f32,
}

fn ahead() -> [f32; 3] {
    [0.0, 0.0, 1.0]
}

fn upward() -> [f32; 3] {
    [0.0, 1.0, 0.0]
}

fn trail() -> f32 {
    0.1
}

impl Default for Weapon {
    fn default() -> Self {
        Self {
            kind: Kind::Sword, length: 0.82, handle: 0.16, tilt: 0.0, lean: 0.0, gap: 0.10, head: 0.06, mass: 0.0,
            edge: [0.0, -1.0, 0.0], fires: None, reversed: false, floats: None,
        }
    }
}

#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Feel {
    /// 0 = anime: poses are hit exactly, snaps are instant. 1 = physical: mass and inertia.
    pub weight: f32,
    /// Exaggeration: wind up and follow through this much further than authored (0.2 = 20%).
    pub punch: f32,
    /// Moving hold: while a pose is held it keeps creeping this much further from the next
    /// pose, so a wind-up never freezes.
    pub drift: f32,
    /// Drawings per second outside the strike (12 = "on twos", 8 = "on threes"). 0 = every frame.
    pub step_fps: f32,
    /// Seconds by which the pelvis and chest start ahead of the hands.
    pub hips_lead: f32,
    pub chest_lead: f32,
    /// Seconds by which the blade and head trail the hands.
    pub blade_drag: f32,
    pub head_drag: f32,
    /// The kinetic chain around each hit, 0..1: the hips and chest start the blow first and are
    /// already slowing when it lands, the arm arrives at full speed and the blade turns over
    /// last. Every part is still on the authored pose at the hit. 0 shifts the parts in time
    /// evenly, as before.
    pub chain: f32,
    /// Frequency (Hz) and decay time (s) of the overshoot wobble.
    pub follow_hz: f32,
    pub follow_decay: f32,
    /// Breathing amplitude in metres, so held poses are not frozen.
    pub breath: f32,
    /// Anime spacing, 0..1 (溜め・詰め): the in-betweens are packed toward the keys, so the body
    /// lingers on each strong pose and crosses to the next in a few frames. 0 spaces them as the
    /// key's `ease` says; 1 is hand-drawn action. The fast crossings it makes are exported as
    /// `smears` for the game to draw, and are not reported as snaps.
    pub tsume: f32,
    /// Cartoon exaggeration, 0..1 (the cartoon animation filter, Wang et al. 2006): every change
    /// of pose is pushed further, with a small move the other way before it (anticipation) and a
    /// pass beyond its end that settles back (follow-through), worked out from the frames alone,
    /// so keys copied every frame get it too. The planted feet, each hit and the clip's ends stay
    /// as written. 0 is off.
    pub cartoon: f32,
    /// `false` turns off the leads and drags (`hips_lead`, `chest_lead`, `blade_drag`,
    /// `head_drag`) and the chain built from them: for keys copied from capture, which carry
    /// their own. They also fade out by themselves where keys sit two frames apart or closer.
    pub leads: bool,
    /// Tracked physics, 0..1: the body is simulated as jointed masses, each joint a spring
    /// chasing the compiled pose, and this much of what the simulation does is kept for the
    /// trunk, head, elbows and a free arm. The pelvis, the feet, the hands on the weapon and every
    /// hit stay exactly as compiled. 0 is off. Stiffness per part: `[track]`.
    pub track: f32,
    /// 0..1: where nothing is meant (the guard before and after, an idle) the body lets go,
    /// the hands sinking under the weapon and its point dropping. 0 is off.
    pub slack: f32,
    /// 0..0.6: a hand crossing fast draws its arm longer, by up to this share at 12 m/s
    /// (anime stretch). clip.json `lengths` and the .vrma carry it. 0 is off.
    pub stretch: f32,
    /// 0..0.3: each blow and landing draws the trunk shorter by up to this share, then lets it
    /// spring back past its length (anime squash). clip.json `lengths` and the .vrma carry it.
    pub squash: f32,
    /// 0..1: the spine's bend (chest against hips, pitch and roll) is drawn this much further on
    /// every key but the first and last, deepening the C of the gather and the reverse C of the
    /// blow. The checks judge the result.
    pub arc: f32,
    /// The share of `arc` the key poses take, 0..1 (default all of it); the rest of the bend
    /// is still drawn over the solved body. The tool lowers it where the posed arc brings a
    /// warning the motion without it does not have.
    pub arc_keys: f32,
    /// How far a foot that moves between two keys is lifted on the way, as a share of the
    /// tool's own step (default 1). 0 for keys copied from capture, which say where the foot is.
    pub step_lift: f32,
}

impl Default for Feel {
    fn default() -> Self {
        Self {
            weight: 0.0,
            punch: 0.0,
            drift: 0.06,
            step_fps: 0.0,
            hips_lead: 0.045,
            chest_lead: 0.022,
            blade_drag: 0.018,
            head_drag: 0.04,
            chain: 1.0,
            follow_hz: 4.5,
            follow_decay: 0.11,
            breath: 0.006,
            tsume: 0.0,
            cartoon: 0.0,
            leads: true,
            track: 0.0,
            slack: 0.0,
            stretch: 0.0,
            squash: 0.0,
            arc: 0.0,
            arc_keys: 1.0,
            step_lift: 1.0,
        }
    }
}

fn yes() -> bool {
    true
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MotionSpec {
    pub name: String,
    /// What the motion is meant to be (`katana_cut`, `parry`, `idle`, ...): picks the profile
    /// of checks and limits it is judged by. Left out: `default`.
    pub kind: Option<String>,
    /// Per-motion changes to that profile: `off = ["code", ...]`, `on = [...]`, or any of its
    /// values (`grip_band = [30, 120]`). Say why in a comment.
    #[serde(default)]
    pub checks: toml::Table,
    /// Hips height (m) of the body the positions were written for. They are scaled to the
    /// target skeleton, so one file fits characters of any size. Default: the built-in body.
    pub authored_hips: Option<f32>,
    /// Combo: the motion file this one follows, relative to this file. The first key's
    /// pose is replaced by that motion's pose at its `cancel` time.
    pub after: Option<String>,
    /// The motion file the game plays when this one ends, usually the idle, relative to this
    /// file. Only checked: the last frame should be that motion's first (`end_gap`).
    pub then: Option<String>,
    /// Seconds from the start at which the next combo attack may take over.
    pub cancel: Option<f32>,
    /// A cycle, such as an idle: the last key must name the same pose as the first, and the
    /// motion is computed as if it had always been repeating.
    #[serde(default, rename = "loop")]
    pub looping: bool,
    /// `false` for a blow that lands from wherever the character is, with no wind-up: a
    /// parry, a counter, a reflex swat. The checks then stop asking for a bigger, lower hit
    /// than the first pose and report how far the weapon gets in the first 0.1 s instead.
    #[serde(default = "yes")]
    pub windup: bool,
    #[serde(default)]
    pub feel: Feel,
    #[serde(default)]
    pub weapon: Weapon,
    pub poses: BTreeMap<String, PoseSpec>,
    #[serde(deserialize_with = "held_keys")]
    pub keys: Vec<KeySpec>,
    /// Mass, gravity and strength. Absent, the poses are played as written.
    pub physics: Option<Physics>,
    /// Hovering, floating or drifting weightless for the whole motion. There is no floor:
    /// every pose is off the ground unless it says `air = false`, unwritten legs hang relaxed,
    /// the feet are measured from the pelvis and trail it, and a blow turns the hips and legs
    /// back against it, since nothing pushes from the ground.
    pub float: Option<Float>,
    /// How stiff each part is under `[feel] track`, as a multiple of the built-in stiffness.
    #[serde(default)]
    pub track: Track,
    /// Where the one this motion is aimed at is, `[right, up, forward]` metres in the world the
    /// character starts in: about chest height of the opponent. Poses may then `reach` and
    /// `look` at `"target"`, and a hit may land `at = "target"`.
    pub target: Option<V3>,
    /// Expressions over time.
    #[serde(default)]
    pub face: Vec<FaceKey>,
    /// Hands and feet held on one spot of the world from one time to another, whatever the
    /// body does over them: a cartwheel's hands, a vault, a foot pivoted on through a spin.
    #[serde(default)]
    pub contacts: Vec<Contact>,
}

/// A hand or foot on one spot of the world from `from` to `to` seconds: `at` is where its
/// wrist or ankle is, `[right, up, forward]` metres in the world the character starts in (a
/// foot flat on the floor at 0.101 up, a palm flat at 0.07). The tool turns the spot back by
/// the body's spin, flip and tumble on every frame, so the keys only shape the body; within
/// `ease` seconds either side the part is drawn onto the spot and let go.
#[derive(Deserialize, Clone, Copy, Debug)]
#[serde(deny_unknown_fields)]
pub struct Contact {
    pub part: Limb,
    pub at: [f32; 3],
    pub from: f32,
    pub to: f32,
    #[serde(default = "contact_ease")]
    pub ease: f32,
}

fn contact_ease() -> f32 {
    0.06
}

#[derive(Deserialize, Clone, Copy, PartialEq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum Limb {
    LeftHand,
    RightHand,
    LeftFoot,
    RightFoot,
}

#[derive(Deserialize, Clone, Copy)]
#[serde(default, deny_unknown_fields)]
pub struct Physics {
    /// All motors at once. 1 is an action hero who manages a katana with ease.
    pub strength: f32,
    /// Kilograms. Left out: the body file's, or 55.
    pub body_mass: f32,
    /// 1 is the Earth's; less hangs in the air.
    pub gravity: f32,
    /// 0 plays the poses as written and only reports the load; 1 plays what the body manages.
    pub amount: f32,
    /// The anime correction, used only when plain physics misses the hit visibly: hits and held
    /// poses then arrive as drawn, mass showing on the way. It lets go when the body is far too
    /// weak for the blow. 0 is plain simulation.
    pub snap: f32,
    /// Extra kilograms carried: in each hand (a gauntlet), and on the trunk (armour, a pack).
    pub right_hand: f32,
    pub left_hand: f32,
    pub torso: f32,
}

#[derive(Deserialize, Clone, Copy)]
#[serde(default, deny_unknown_fields)]
pub struct Float {
    /// Metres the body rises and sinks while hovering.
    pub bob: f32,
    /// Rises per second (a loop gets a whole number of them).
    pub rate: f32,
    /// Seconds the hanging legs trail the pelvis.
    pub dangle: f32,
    /// How far the hips and legs turn back against the chest's turn, 0..1. With nothing to
    /// push from, a swing one way turns the rest of the body the other.
    pub reaction: f32,
}

/// Stiffness of the tracked-physics joints, each a multiple of the built-in value: 2 is twice
/// as stiff (it lags and overshoots less), 0.5 half as stiff. The torque limits scale with it.
#[derive(Deserialize, Clone, Copy, PartialEq, Debug)]
#[serde(default, deny_unknown_fields)]
pub struct Track {
    /// Spine and chest.
    pub trunk: f32,
    /// Neck and head.
    pub head: f32,
    /// Arms whose hands hold the weapon: only their elbows show it.
    pub arms: f32,
    /// An arm holding nothing.
    pub free: f32,
    /// How much the springs loosen in the follow-through after a hit, 0..0.9 of their
    /// frequency, so the weight carries through.
    pub loosen: f32,
    /// How much of each blow's push the knees take: the pelvis sinks and tips into the blow
    /// after the hit and comes back up, the feet staying where they were. 0 keeps the pelvis
    /// as compiled. Unset, the kind's profile says (`track_root`).
    pub root: Option<f32>,
    /// 0..1, anime overshoot: the springs are damped less (by up to 45%) and the head's lag is
    /// drawn up to twice as far, so the body carries further past each stop and swings back
    /// before it settles. Pinned frames (hits, holds, the cancel) stay exactly as compiled.
    pub bounce: f32,
}

impl Default for Track {
    fn default() -> Self {
        Self { trunk: 0.35, head: 1.0, arms: 1.0, free: 1.0, loosen: 0.6, root: None, bounce: 0.0 }
    }
}

impl Default for Float {
    fn default() -> Self {
        Self { bob: 0.02, rate: 0.45, dangle: 0.1, reaction: 0.35 }
    }
}

impl Default for Physics {
    fn default() -> Self {
        Self { strength: 1.0, body_mass: 0.0, gravity: 1.0, amount: 1.0, snap: 1.0, right_hand: 0.0, left_hand: 0.0, torso: 0.0 }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FaceKey {
    /// Seconds, on the same clock as the body keys. The face is complete at this time.
    pub t: f32,
    /// Seconds the change takes, ending at `t`.
    #[serde(default = "face_over")]
    pub over: f32,
    /// Expression or blend shape name to weight, 0..1. Empty is the resting face.
    #[serde(default)]
    pub set: BTreeMap<String, f32>,
}

fn face_over() -> f32 {
    0.08
}
