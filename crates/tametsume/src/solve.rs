//! Turn a pose into bone rotations: two-bone IK for arms and legs, a natural wrist for the grip.

use crate::hand::Hand;
use crate::limits::{pronation, twist as twist_deg, winged, wrist as wrist_angles};
use crate::pose::{Pose, turn};
use crate::skeleton::{Bone, COUNT, PARENTS, Skeleton, finger};
use crate::spec::{Kind, Weapon};
use glam::{Mat3, Quat, Vec3};

#[derive(Clone)]
pub struct Solved {
    /// 0 on the floor, 1 off it.
    pub air: f32,
    /// Each bone's rotation away from the T-pose, in model space.
    pub rotation: [Quat; COUNT],
    pub position: [Vec3; COUNT],
    /// Where the right hand holds the weapon, and the blade tip.
    pub grip: Vec3,
    pub tip: Vec3,
    pub pommel: Vec3,
    pub kind: Kind,
    /// Grip and tip of the second sword.
    pub off: Option<[Vec3; 2]>,
    /// Wrist and palm of a left hand that holds nothing.
    pub free_hand: Option<[Vec3; 2]>,
    /// How far (m) the requested hand or foot was beyond the limb's reach.
    pub overreach: [f32; 4],
    /// What to add to each requested position to bring it within reach, `[right, up, forward]`.
    pub miss: [Vec3; 4],
    pub wrist_bend: f32,
    /// How each arm settled, left then right, for the next frame to start from.
    pub arms: [ArmMemory; 2],
    /// Degrees each hand had to turn from what was authored for a body to manage it, left
    /// then right. On the right that moves the weapon; on the left, a two-handed grip.
    pub gave: [f32; 2],
    /// The direction the weapon really points, `[right, up, forward]`.
    pub blade_used: Vec3,
    /// The way the edge faces, in model space.
    pub edge: Vec3,
    /// Degrees between the authored blade and the one held.
    pub blade_off: f32,
    /// Radius of a hammer's head.
    pub head: f32,
    /// How far the left palm is from the haft it should be holding.
    pub haft_gap: f32,
    /// Degrees between the weapon hand's forearm and the weapon (0 empty-handed): the end
    /// that leaves the thumb side, so the handle of a reversed grip.
    pub grip_deg: f32,
    /// The weapon is held reversed (`[weapon] reversed`): blade out of the little-finger side.
    pub reversed: bool,
}

fn frame(axis: Vec3, pole: Vec3) -> Mat3 {
    let x = axis.normalize();
    let y = (pole - x * pole.dot(x)).normalize_or(x.any_orthonormal_vector());
    Mat3::from_cols(x, y, x.cross(y))
}

/// Rotation taking (rest axis, rest pole) onto (axis, pole).
fn aim(rest_axis: Vec3, rest_pole: Vec3, axis: Vec3, pole: Vec3) -> Quat {
    Quat::from_mat3(&(frame(axis, pole) * frame(rest_axis, rest_pole).transpose())).normalize()
}

#[derive(Clone, Copy)]
struct Limb {
    root: Vec3,
    lengths: [f32; 2],
    rest: [Vec3; 2],
    rest_pole: Vec3,
}

/// Returns (upper rotation, lower rotation, middle joint, end joint, overreach).
fn two_bone(limb: Limb, target: Vec3, pole: Vec3) -> (Quat, Quat, Vec3, Vec3, f32) {
    let [a, b] = limb.lengths;
    let to = target - limb.root;
    let distance = to.length();
    let reach = distance.clamp((a - b).abs() + 0.01, a + b - 0.001);
    let along = to.normalize_or(Vec3::NEG_Y);
    let bend = (pole - along * pole.dot(along)).normalize_or(along.any_orthonormal_vector());
    let cos = ((a * a + reach * reach - b * b) / (2.0 * a * reach)).clamp(-1.0, 1.0);
    let sin = (1.0 - cos * cos).sqrt();
    let middle = limb.root + along * (a * cos) + bend * (a * sin);
    let end = limb.root + along * reach;
    // Each bone's own front, square to it in the plane of the bend. `bend` itself will not do:
    // in a tightly folded limb a bone swings past it and its roll would jump half a turn.
    let upper = aim(limb.rest[0], limb.rest_pole, middle - limb.root, bend * cos - along * sin);
    let lower = aim(limb.rest[1], limb.rest_pole, end - middle, bend * (reach - a * cos) + along * (a * sin));
    (upper, lower, middle, end, (distance - (a + b)).max(0.0))
}

/// The twist part of `q` around `axis`.
fn twist(q: Quat, axis: Vec3) -> Quat {
    let projected = axis * Vec3::new(q.x, q.y, q.z).dot(axis);
    Quat::from_xyzw(projected.x, projected.y, projected.z, q.w).normalize()
}

#[derive(Clone, Copy)]
struct Arm {
    upper: Quat,
    /// Forearm bone, already carrying its share of the wrist's roll.
    lower: Quat,
    elbow: Vec3,
    wrist: Vec3,
    over: f32,
    hand: Quat,
    gave: f32,
    /// Where the wrist was asked to be.
    aim: Vec3,
    /// How bad this arm is on its own.
    cost: f32,
    memory: ArmMemory,
}

/// What the next frame needs in order to move on smoothly from this one.
#[derive(Clone, Copy, Default)]
pub struct ArmMemory {
    /// Degrees the elbow was swung from the authored hint.
    swivel: f32,
    /// The hand seen from the forearm and from the upper arm, and the upper arm from the chest.
    wrist: Quat,
    arm: Quat,
    shoulder: Quat,
}

/// The price of getting from one frame's arm to the next. Squared, so a change that has to
/// happen is spread over frames instead of snapping in one.
fn travel(a: &ArmMemory, b: &ArmMemory) -> f32 {
    let angle = |p: Quat, q: Quat| 2.0 * p.dot(q).abs().min(1.0).acos().to_degrees();
    let step = |p: Quat, q: Quat, easy: f32| (angle(p, q) / easy).powi(2);
    // Faster than a wrist can turn, the price climbs steeply.
    let whip = ((angle(a.wrist, b.wrist) - 25.0).max(0.0) / 5.0).powi(2);
    step(a.wrist, b.wrist, 12.0)
        + whip
        + step(a.arm, b.arm, 25.0)
        + step(a.shoulder, b.shoulder, 25.0)
        + ((a.swivel - b.swivel) / 40.0).powi(2) * 0.3
}

/// Degrees on a circle, the short way round.
fn wrap(degrees: f32) -> f32 {
    (degrees + 540.0).rem_euclid(360.0) - 180.0
}

/// Choose one arm per frame so that the whole motion is cheapest, looking ahead as well as
/// back: an elbow starts moving before it would otherwise have to jump.
fn path(options: &[Vec<Arm>], seed: Option<ArmMemory>) -> Vec<Arm> {
    // A combo must start where the last attack was cancelled, so hold on to that tightly.
    // Any other motion starts on the arm its first pose would take alone: what comes later must
    // not move it, or two clips that begin on the same idle would not meet.
    let alone = (0..options[0].len()).min_by(|&a, &b| options[0][a].cost.total_cmp(&options[0][b].cost));
    let mut total: Vec<f32> = options[0]
        .iter()
        .enumerate()
        .map(|(i, a)| match seed {
            Some(s) => a.cost + travel(&s, &a.memory) * 30.0,
            None if Some(i) == alone => a.cost,
            None => f32::INFINITY,
        })
        .collect();
    let mut back: Vec<Vec<usize>> = Vec::with_capacity(options.len());
    for pair in options.windows(2) {
        let (next, from): (Vec<f32>, Vec<usize>) = pair[1]
            .iter()
            .map(|arm| {
                let (i, c) = pair[0]
                    .iter()
                    .zip(&total)
                    .map(|(p, &t)| t + travel(&p.memory, &arm.memory))
                    .enumerate()
                    .min_by(|a, b| a.1.total_cmp(&b.1))
                    .expect("at least one candidate");
                (c + arm.cost, i)
            })
            .unzip();
        total = next;
        back.push(from);
    }
    // The last frame hands over to whatever the game plays next, usually the idle the motion
    // began on, so it too ends on the arm its pose would take alone. Otherwise an elbow
    // swung round during the blow stays round, and the arm pops when the idle starts.
    let home = (0..total.len()).min_by(|&a, &b| options[options.len() - 1][a].cost.total_cmp(&options[options.len() - 1][b].cost));
    let mut at = match home {
        Some(h) if total[h].is_finite() => h,
        _ => (0..total.len()).min_by(|&a, &b| total[a].total_cmp(&total[b])).unwrap_or(0),
    };
    let mut picked = vec![at];
    for from in back.iter().rev() {
        at = from[at];
        picked.push(at);
    }
    picked.reverse();
    let chosen: Vec<Arm> = picked.iter().enumerate().map(|(i, &k)| options[i][k]).collect();
    chosen
}

/// Turn a wanted hand until the forearm and wrist can take it. A forearm rolled past its
/// range can be brought back either way round; `far` takes the long one.
fn within_anatomy(upper: Vec3, forearm: Vec3, mut hand: Quat, side: f32, far: bool) -> Option<Quat> {
    const ROLL: f32 = 100.0;
    let mut held = 0.0;
    if let Some(roll) = pronation(upper, forearm, hand, side) {
        if roll.abs() > ROLL {
            held = if far {
                -ROLL.copysign(roll) - (roll - 360f32.copysign(roll))
            } else {
                ROLL.copysign(roll) - roll
            };
        } else if far {
            return None;
        }
        // Fade in as the elbow bends: a straight arm takes its roll from the shoulder.
        let hinge = upper.normalize().cross(forearm).length();
        held *= ((hinge - 0.3) / 0.2).clamp(0.0, 1.0);
        hand = Quat::from_axis_angle(forearm, held.to_radians()) * hand;
    } else if far {
        return None;
    }
    let [bend, sideways] = wrist_angles(forearm, hand, side);
    let (b, s) = (bend.clamp(-70.0, 75.0), sideways.clamp(-40.0, 45.0));
    if (b, s) != (bend, sideways) {
        let (b, s) = (b.to_radians(), s.to_radians());
        let wanted = Vec3::new(side * s.cos() * b.cos(), s.cos() * b.sin(), -s.sin());
        hand *= Quat::from_rotation_arc(wanted, hand.inverse() * forearm);
    }
    Some(hand.normalize())
}

/// The way a sword's edge should face while it is cutting.
#[derive(Clone, Copy)]
struct Cut {
    blade: Vec3,
    /// Direction of the blade's travel, square to the blade.
    travel: Vec3,
    weight: f32,
}

impl Cut {
    /// Radians about the blade from where the knuckles face to where the blade is going.
    fn turn_for(&self, fingers: Vec3) -> f32 {
        let facing = (fingers - self.blade * fingers.dot(self.blade)).normalize_or(self.travel);
        facing.cross(self.travel).dot(self.blade).atan2(facing.dot(self.travel))
    }
}

/// Which frames are cutting, read from the authored weapon around each hit.
fn cuts(poses: &[Pose], weapon: &Weapon, hits: &[usize]) -> Vec<Option<Cut>> {
    let tip = |p: &Pose| turn(Vec3::new(p.spin, 0.0, 0.0)) * (p.right_hand + carry(p) + p.blade * weapon.length);
    (0..poses.len())
        .map(|i| {
            if !matches!(weapon.kind, Kind::Sword | Kind::Dual) {
                return None;
            }
            // Ramp up ahead of the hit so the wrist has turned over by then.
            let near = hits
                .iter()
                .map(|&h| {
                    let ahead = h as f32 - i as f32;
                    if ahead < -4.0 { 0.0 } else { ((12.0 - ahead) / 5.0).clamp(0.0, 1.0) }
                })
                .fold(0.0, f32::max);
            let travel = tip(&poses[(i + 1).min(poses.len() - 1)]) - tip(&poses[i.saturating_sub(1)]);
            let travel = turn(Vec3::new(poses[i].spin, 0.0, 0.0)).inverse() * travel;
            let blade = poses[i].blade;
            let across = travel - blade * travel.dot(blade);
            let fast = ((travel.length() * 30.0 - 4.0) / 10.0).clamp(0.0, 1.0);
            let weight = near * fast * across.length() / travel.length().max(1e-6);
            (weight > 0.05).then(|| Cut { blade, travel: across.normalize(), weight: weight * 2.0 })
        })
        .collect()
}

/// Price of a bent wrist while cutting, against the other costs of an arm.
const BRACE: f32 = 1.0;

/// The angle a weapon hand wants between its forearm and the weapon.
#[derive(Clone, Copy)]
struct Grasp {
    /// The weapon's direction in the hand's own frame.
    along: Vec3,
    /// Degrees from the forearm.
    angle: f32,
    /// 0 where the pose leaves the grip to the solver, 1 where it writes `grip`.
    firm: f32,
}

impl Grasp {
    /// Only a written `grip` is steered to: the solver's own grip, 30 to 50 degrees off the
    /// forearm in a guard and at the hit, is how a kendo guard holds the sword too, and pushing
    /// it toward the mocap middle cost more turned blades and popping arms than it bought.
    /// The elbow swings to get the angle, so the wrist stays inside what captured cuts reach.
    fn cost(&self, forearm: Vec3, hand: Quat, wrist: Quat) -> f32 {
        if self.firm == 0.0 {
            return 0.0;
        }
        let angle = forearm.angle_between(hand * self.along).to_degrees();
        // The wrist's deviation as the report measures it, against what captured cuts reach.
        let deviation = crate::measure::degrees_of(wrist).y;
        let deviated = ((-48.0 - deviation).max(0.0) / 4.0).powi(2) + ((deviation - 26.0).max(0.0) / 4.0).powi(2);
        (((angle - self.angle) / 12.0).powi(2) + deviated) * self.firm
    }
}

/// Every way of solving an arm and its hand together. The elbow hint is only a wish: the
/// elbow swings about the shoulder-wrist line to where the forearm and wrist can really take
/// the hand, the way a person adjusts their elbow to hold something.
fn reaches(
    limb: Limb,
    target: Vec3,
    pole: Vec3,
    chest: Quat,
    side: f32,
    cut: Option<Cut>,
    grasp: Option<Grasp>,
    seat: impl Fn(Quat) -> Vec3,
    hand_for: impl Fn(Vec3, Quat) -> Quat,
) -> Vec<Arm> {
    let along = Vec3::X * side;
    let axis = (target - limb.root).normalize_or(Vec3::NEG_Y);
    let over_range = |angle: f32, limit: f32| ((angle.abs() - limit).max(0.0) / 20.0).powi(2);
    let mut found = Vec::with_capacity(90);
    // The whole way round: an elbow kept to a part of the circle jumps across the gap.
    for step in -36..36 {
        let swivel = step as f32 * 5.0;
        let turned = Quat::from_axis_angle(axis, swivel.to_radians()) * pole;
        let solved = |aim: Vec3, turn: f32, far: bool| {
            let (upper, lower, elbow, wrist, over) = two_bone(limb, aim, turned);
            let forearm = (wrist - elbow).normalize();
            let natural = hand_for(forearm, lower);
            let wanted = match cut {
                Some(c) => Quat::from_axis_angle(c.blade, c.turn_for(natural * along) * turn) * natural,
                None => natural,
            };
            let hand = within_anatomy(elbow - limb.root, forearm, wanted, side, far)?;
            Some((upper, lower, elbow, wrist, over, forearm, wanted, hand))
        };
        // During a cut, also try the hand turned about the weapon until its edge leads.
        let turns: &[f32] = if cut.is_some() { &[0.0, 0.25, 0.5, 0.75, 1.0] } else { &[0.0] };
        for (&turn, far) in turns.iter().flat_map(|t| [(t, false), (t, true)]) {
            let mut aim = target;
            let Some(mut found_arm) = solved(aim, turn, far) else {
                continue;
            };
            // Where the wrist must be depends on how the hand ends up, and back again.
            for _ in 0..4 {
                let next = seat(found_arm.7);
                if next.distance(aim) < 0.004 {
                    break;
                }
                aim = next;
                match solved(aim, turn, far) {
                    Some(arm) => found_arm = arm,
                    None => break,
                }
            }
            let (upper, lower, elbow, wrist, over, forearm, wanted, hand) = found_arm;
            // A hand left short of its seat is a hand off the weapon.
            let adrift = seat(hand).distance(wrist);
            let gave = wanted.angle_between(hand).to_degrees();
            let flat = cut.map_or(0.0, |c| (c.turn_for(hand * along).to_degrees() / 35.0).powi(2) * c.weight);
            // The same measures the report uses; on a straight arm, how wrung the skin would be.
            let roll = pronation(elbow - limb.root, forearm, hand, side).unwrap_or_else(|| {
                twist_deg(upper.inverse() * lower, along) + twist_deg(lower.inverse() * hand, along)
            });
            let [bend, sideways] = wrist_angles(forearm, hand, side);
            // A bent elbow shows where it is, so moving it from the hint costs; a straight
            // arm can roll in the shoulder for free.
            let bent = (elbow - limb.root).normalize().cross(forearm).length();
            // While cutting, the edge is to be turned by the forearm, elbow and shoulder with the
            // wrist near straight, where a hand can push: a wrist bent to aim the edge cannot
            // hold it against a target.
            let braced = cut.map_or(0.0, |c| ((bend / 35.0).powi(2) + (sideways / 18.0).powi(2)) * c.weight * BRACE);
            let cost = braced
                + over_range(roll, 70.0)
                // Bending the wrist back into range can leave the forearm over-rolled.
                + over_range(roll, 100.0) * 10.0
                + over_range(bend, 55.0) * 2.0
                + over_range(sideways, 25.0) * 2.0
                + over_range(twist_deg(chest.inverse() * upper, along), 100.0)
                + bent * (swivel / 60.0).powi(2) * 0.6
                // No chicken wings: an elbow does not ride above the shoulder over a low hand.
                + (winged(chest.inverse() * (elbow - limb.root).normalize(), chest.inverse() * forearm) / 8.0).powi(2)
                // Moving the elbow is cheaper than not doing what was authored.
                + (gave / 20.0).powi(2) * 1.5
                + flat
                + (adrift / 0.02).powi(2);
            // Share the wrist's roll with the forearm so the skin does not pinch.
            let share = twist(hand * lower.inverse(), forearm);
            let lower = Quat::IDENTITY.slerp(share, 0.5) * lower;
            let cost = cost + grasp.map_or(0.0, |g| g.cost(forearm, hand, lower.inverse() * hand));
            let memory = ArmMemory {
                swivel,
                wrist: lower.inverse() * hand,
                arm: upper.inverse() * hand,
                shoulder: chest.inverse() * upper,
            };
            found.push(Arm { upper, lower, elbow, wrist, over, hand, gave, cost, memory, aim });
        }
    }
    found
}

/// Everything about one frame that does not depend on how the arms settle.
struct Frame {
    rotation: [Quat; COUNT],
    position: [Vec3; COUNT],
}

fn place(skeleton: &Skeleton, position: &mut [Vec3; COUNT], rotation: &[Quat; COUNT], bone: usize) {
    let parent = PARENTS[bone] as usize;
    position[bone] = position[parent] + rotation[parent] * skeleton.offset(bone);
}

fn torso(skeleton: &Skeleton, pose: &Pose) -> Frame {
    use Bone::*;
    let mut rotation = [Quat::IDENTITY; COUNT];
    let mut position = skeleton.rest;

    let hips = turn(pose.hips_turn);
    let part = |k: f32| (hips * Quat::IDENTITY.slerp(turn(pose.chest_turn), k)).normalize();
    rotation[Hips as usize] = hips;
    let waist = |k: f32, mix: f32| {
        let target = turn(pose.waist_turn.lerp(pose.chest_turn, mix));
        (hips * Quat::IDENTITY.slerp(target, k)).normalize()
    };
    rotation[Spine as usize] = waist(0.34, 0.0);
    rotation[Chest as usize] = waist(0.67, 0.5);
    let chest = part(1.0);
    rotation[UpperChest as usize] = chest;
    let head = turn(pose.head_turn);
    rotation[Neck as usize] = chest.slerp(head, 0.5);
    rotation[Head as usize] = head;
    rotation[LShoulder as usize] = chest;
    rotation[RShoulder as usize] = chest;
    position[Hips as usize] = skeleton.rest[Hips as usize] + pose.hips;

    for bone in [Spine, Chest, UpperChest, Neck, Head, LShoulder, RShoulder, LUpperArm, RUpperArm,
        LUpperLeg, RUpperLeg]
    {
        place(skeleton, &mut position, &rotation, bone as usize);
    }
    Frame { rotation, position }
}

/// Hand targets travel with the pelvis across the ground.
fn carry(pose: &Pose) -> Vec3 {
    Vec3::new(pose.hips.x, 0.0, pose.hips.z)
}

fn limb(skeleton: &Skeleton, position: &[Vec3; COUNT], [root, mid, end]: [Bone; 3], rest_pole: Vec3) -> Limb {
    let (u, m) = (skeleton.offset(mid as usize), skeleton.offset(end as usize));
    Limb { root: position[root as usize], lengths: [u.length(), m.length()], rest: [u, m], rest_pole }
}

/// The collarbone helps the arm: it shrugs for a raised hand and rolls into a reach.
fn shrug(skeleton: &Skeleton, frame: &mut Frame, side: usize, target: Vec3, free: bool, written: Vec3) {
    use Bone::*;
    let [shoulder, upper, lower, hand] = [[LShoulder, LUpperArm, LLowerArm, LHand],
        [RShoulder, RUpperArm, RLowerArm, RHand]][side].map(|b| b as usize);
    let chest = frame.rotation[UpperChest as usize];
    let length = skeleton.offset(lower).length() + skeleton.offset(hand).length();
    let to = chest.inverse() * (target - frame.position[upper]) / length;
    let outward = if side == 0 { -1.0 } else { 1.0 };
    // An empty arm raised over its shoulder lifts the girdle further, toward a third of the arm's
    // rise (the humerus two degrees to the shoulder blade's one, Inman 1944), so arms raised
    // overhead come up beside the ears. A hand on a weapon keeps the shrug its cuts were judged with.
    // From a hand a third of the arm over the shoulder: a guard at the chest keeps its shoulder.
    let above = if free { ((to.y - 0.3) / 0.7).clamp(0.0, 1.0).asin().to_degrees() } else { 0.0 };
    let raise = (to.y * 28.0).clamp(-5.0, 24.0) + above * 0.07;
    // Reaching forward, or across the body, rounds the shoulder forward.
    // Raised, an empty arm travels in the shoulder blade's plane, which lies about 30 degrees
    // ahead of the side: the blade slides round the ribs as it turns up, and the shoulder comes
    // forward.
    let forward = ((-to.z).max(0.0) * 12.0 + (-to.x * outward).max(0.0) * 14.0 - to.z.max(0.0) * 10.0 + above.max(0.0) * 0.06)
        .clamp(-10.0, 18.0 + above * 0.03);
    // A girdle the pose wrote, as far as its weight says.
    let raise = raise + (written.x - raise) * written.z;
    let forward = forward + (written.y - forward) * written.z;
    frame.rotation[shoulder] = chest
        * Quat::from_rotation_z((outward * raise).to_radians())
        * Quat::from_rotation_y((outward * forward).to_radians());
    place(skeleton, &mut frame.position, &frame.rotation, upper);
}

/// A foot as authored, and where its ankle goes when it pitches.
struct Step {
    at: Vec3,
    yaw: f32,
    /// Height of the ankle of a foot standing flat.
    ankle: f32,
    /// From the ankle to the ball of the foot at rest.
    toe: Vec3,
    airborne: f32,
}

/// Where a pose writes a foot (`left_foot`, `right_foot`) to put its ankle at `ankle`, turned
/// `yaw` and pitched `pitch` as `foot_turn` writes them: the inverse of the roll over ball or
/// heel the solver applies, found by stepping the written point until the ankle lands.
pub fn foot_for(skeleton: &Skeleton, side: usize, ankle: Vec3, yaw: f32, pitch: f32) -> Vec3 {
    let (foot, toe) = if side == 0 { (Bone::LFoot, Bone::LToe) } else { (Bone::RFoot, Bone::RToe) };
    let rest = skeleton.rest[foot as usize].y;
    let step = |at: Vec3| {
        let tiptoe = 0.12 * pitch.max(0.0).to_radians().sin();
        let airborne = ((at.y - rest - tiptoe - 0.04) / 0.1).clamp(0.0, 1.0);
        Step { at, yaw, ankle: rest, toe: skeleton.offset(toe as usize), airborne }.ankle_at(pitch)
    };
    let mut at = ankle;
    for _ in 0..30 {
        let miss = ankle - step(at);
        if miss.length() < 1e-4 {
            break;
        }
        at += miss * 0.7;
    }
    at
}

impl Step {
    /// A foot on the floor rolls over what touches it: the ball when the heel lifts, the
    /// heel when the toes do. That point stays put and the ankle travels round it.
    fn ankle_at(&self, pitch: f32) -> Vec3 {
        let sole = turn(Vec3::new(self.yaw, pitch, 0.0));
        let pivot = if pitch > 0.0 {
            self.toe
        } else {
            Vec3::new(0.0, -self.ankle, self.ankle * 0.5)
        };
        let tiptoe = 0.12 * pitch.max(0.0).to_radians().sin();
        let stand = Vec3::new(self.at.x, self.at.y.min(self.ankle).max(self.at.y - tiptoe), self.at.z);
        let rolled = stand + turn(Vec3::new(self.yaw, 0.0, 0.0)) * pivot - sole * pivot;
        // In the air the ankle is where it was put, still never leaving the toes underground.
        let toe_at = self.at.y + (sole * self.toe).y;
        let free = self.at + Vec3::Y * (self.ankle + self.toe.y - toe_at).max(0.0);
        rolled.lerp(free, self.airborne)
    }
}

/// Where a closed fist holds a haft, from the wrist, in the hand's own frame: level with
/// the knuckles and a third of that length into the palm. `side` 0 is left.
pub(crate) fn palm(skeleton: &Skeleton, side: usize) -> Vec3 {
    let hand = if side == 0 { Bone::LHand } else { Bone::RHand } as usize;
    let knuckle = skeleton.rest[finger(side, 2, 0)].x - skeleton.rest[hand].x;
    Vec3::new(knuckle * 1.04, -knuckle.abs() * 0.31, 0.0)
}

/// Shape of the grip, shared by both hands.
#[derive(Clone, Copy)]
struct Grip {
    lean: [f32; 2],
    /// The weapon's direction in the right hand's own frame.
    held_along: Vec3,
    /// The way its edge faces in that frame.
    edge: Vec3,
    /// Held reversed: the blade leaves the little-finger side.
    reversed: bool,
}

impl Grip {
    fn new(weapon: &Weapon) -> Self {
        let (lean_sin, lean_cos) = weapon.lean.to_radians().sin_cos();
        let held_along = if weapon.kind == Kind::Pistol {
            Vec3::X
        } else {
            let (sin, cos) = weapon.tilt.to_radians().sin_cos();
            Vec3::new(lean_sin, -sin * lean_cos, -cos * lean_cos)
        };
        // The weapon's frame has the tip at +Z and the knuckle side at -Y; held level, the tip
        // points down the hand's -Z and the knuckles face the hand's +X.
        let [x, y, z] = weapon.edge;
        let level = Vec3::new(-y, x, -z);
        let edge = Quat::from_rotation_arc(Vec3::NEG_Z, held_along.normalize()) * level.normalize_or(Vec3::X);
        // A reversed grip is the same fist turned half round the fingers: the blade leaves the
        // little-finger side, the edge still faces the way the knuckles do.
        let reversed = weapon.reversed && weapon.kind != Kind::Pistol;
        let flip = if reversed { Quat::from_rotation_x(std::f32::consts::PI) } else { Quat::IDENTITY };
        Self { lean: [lean_sin, lean_cos], held_along: flip * held_along, edge: flip * edge, reversed }
    }

    /// The weapon's end that leaves the thumb side, in the hand's frame: the blade, or the
    /// handle of a reversed grip. The grip angle is measured to it.
    fn thumb_end(&self) -> Vec3 {
        if self.reversed { -self.held_along } else { self.held_along }
    }

    /// The hand's own axis the blade leaves along, for a hand that holds with its thumb toward
    /// the blade (`-Z`) or, reversed, toward the butt (`+Z`).
    fn out_of_fist(&self) -> Vec3 {
        if self.reversed { Vec3::Z } else { Vec3::NEG_Z }
    }

    /// Fingers that follow the forearm while holding something that points `blade`.
    fn fingers(&self, blade: Vec3, forearm: Vec3, fallback: Vec3) -> Vec3 {
        blade * self.lean[0] + (forearm - blade * forearm.dot(blade)).normalize_or(fallback) * self.lean[1]
    }
}

/// The elbow hint for an arm raised above its shoulder. The written default points the elbow
/// out and back, as an arm at the side carries it; raised overhead, an arm moves in the shoulder
/// blade's plane and its elbow comes out and forward. A hint the motion writes is kept.
fn raised_elbow(frame: &Frame, upper: Bone, target: Vec3, hint: Vec3, side: f32, free: bool) -> Vec3 {
    let default = Vec3::new(0.5 * side, -0.2, 1.0).normalize();
    // Only an empty hand: a hand on a weapon keeps the elbow its cut was written and judged with.
    if !free || hint.distance(default) > 1e-3 {
        return hint;
    }
    let shoulder = frame.position[upper as usize];
    let up = ((target.y - shoulder.y) / 0.3).clamp(0.0, 1.0);
    let up = up * up * (3.0 - 2.0 * up);
    let over = frame.rotation[Bone::UpperChest as usize] * Vec3::new(0.25 * side, 0.1, -1.0).normalize();
    hint.lerp(over, up).normalize_or(hint)
}

fn right_options(skeleton: &Skeleton, frame: &mut Frame, pose: &Pose, weapon: &Weapon, cut: Option<Cut>) -> Vec<Arm> {
    use Bone::*;
    let target = pose.right_hand + carry(pose);
    // Right arm. The elbow's rest "point" direction is backward (+Z).
    shrug(skeleton, frame, 1, target, weapon.kind == Kind::Empty, pose.shrug[1]);
    let arm = limb(skeleton, &frame.position, [RUpperArm, RLowerArm, RHand], Vec3::Z);
    let grip = Grip::new(weapon);
    // Grip: a weapon leaves the fist at a right angle to the fingers, and the fingers
    // continue the forearm as far as the weapon's direction allows. A pistol instead
    // points where the fingers do, slide up.
    let blade = pose.blade;
    let chest = frame.rotation[UpperChest as usize];
    let grasp = (!matches!(weapon.kind, Kind::Empty | Kind::Pistol))
        .then(|| Grasp { along: grip.thumb_end().normalize(), angle: pose.grip, firm: pose.grip_firm });
    reaches(arm, target, raised_elbow(frame, RUpperArm, target, pose.right_elbow, 1.0, weapon.kind == Kind::Empty), chest, 1.0, cut, grasp, |_| target, |forearm, lower| {
        if weapon.kind == Kind::Empty {
            // As the left hand's `left_wrist`, mirrored: the forearm runs along +X here.
            let [bend, sideways] = pose.right_wrist.to_array().map(f32::to_radians);
            let from = Vec3::new(sideways.cos() * bend.cos(), sideways.cos() * bend.sin(), -sideways.sin());
            lower * Quat::from_rotation_arc(from, Vec3::X)
        } else if weapon.kind == Kind::Pistol {
            aim(Vec3::X, Vec3::NEG_Z, blade, Vec3::Y)
        } else {
            let fingers = grip.fingers(blade, forearm, blade.any_orthonormal_vector());
            aim(Vec3::X, grip.held_along, fingers, blade)
        }
    })
}

/// The weapon where the right hand really holds it: grip point and direction.
fn weapon_in(skeleton: &Skeleton, right: &Arm, weapon: &Weapon) -> (Vec3, Vec3) {
    let blade = (right.hand * Grip::new(weapon).held_along).normalize();
    (right.wrist + right.hand * palm(skeleton, 1), blade)
}

/// The left arm's choices.
fn left_options(skeleton: &Skeleton, frame: &mut Frame, pose: &Pose, weapon: &Weapon, right: &Arm) -> Vec<Arm> {
    use Bone::*;
    let holder = Grip::new(weapon);
    let carry = carry(pose);
    let (grip, blade) = weapon_in(skeleton, right, weapon);

    // Left arm: free, or holding the handle below the right hand.
    let on_grip = grip - blade * weapon.gap;
    let across = (on_grip - frame.position[LUpperArm as usize]).normalize();
    let along_hand = (across - blade * across.dot(blade)).normalize_or(blade.any_orthonormal_vector());
    let held = palm(skeleton, 0);
    let target = (pose.left_hand + carry).lerp(on_grip - along_hand * held.x.abs(), pose.two_handed);
    shrug(skeleton, frame, 0, target, weapon.kind != Kind::Dual && pose.two_handed < 0.01, pose.shrug[0]);
    let arm = limb(skeleton, &frame.position, [LUpperArm, LLowerArm, LHand], Vec3::Z);
    let around = |forearm: Vec3| holder.fingers(blade, forearm, along_hand);
    // On the haft the wrist goes wherever it leaves the palm around the grip.
    let free = pose.left_hand + carry;
    let seat = move |hand: Quat| free.lerp(on_grip - hand * held, pose.two_handed);
    let chest = frame.rotation[UpperChest as usize];
    let options = reaches(arm, target, raised_elbow(frame, LUpperArm, target, pose.left_elbow, -1.0, weapon.kind != Kind::Dual && pose.two_handed < 0.01), chest, -1.0, None, None, seat, |forearm, lower| {
            let free = if weapon.kind == Kind::Dual {
                let blade = pose.left_blade;
                let fingers = holder.fingers(blade, forearm, blade.any_orthonormal_vector());
                aim(Vec3::NEG_X, holder.out_of_fist(), fingers, blade)
            } else {
                // Turned the shortest way so that the forearm, seen from the hand, comes in
                // where limits::wrist reads these angles back.
                let [bend, sideways] = pose.left_wrist.to_array().map(f32::to_radians);
                let from = Vec3::new(-sideways.cos() * bend.cos(), sideways.cos() * bend.sin(), -sideways.sin());
                lower * Quat::from_rotation_arc(from, Vec3::NEG_X)
            };
            free.slerp(aim(Vec3::NEG_X, holder.out_of_fist(), around(forearm), blade), pose.two_handed)
        });
    options
}

/// Solve a whole motion at once, so the arms can move through it without snapping. `seed`
/// is how the arms were left by the attack this one cancels out of.
pub fn solve(
    skeleton: &Skeleton,
    poses: &[Pose],
    weapon: &Weapon,
    seed: Option<[ArmMemory; 2]>,
    hits: &[usize],
    // A frame another motion takes over from, which must stay as the search chose it.
    pinned: Option<usize>,
) -> Vec<Solved> {
    let mut frames: Vec<Frame> = poses.iter().map(|p| torso(skeleton, p)).collect();
    if frames.is_empty() {
        return Vec::new();
    }
    let options: Vec<_> = frames
        .iter_mut()
        .zip(poses)
        .zip(cuts(poses, weapon, hits))
        .map(|((f, p), cut)| right_options(skeleton, f, p, weapon, cut))
        .collect();
    let right = path(&options, seed.map(|s| s[1]));
    let options: Vec<_> = frames
        .iter_mut()
        .zip(poses)
        .zip(&right)
        .map(|((f, p), r)| left_options(skeleton, f, p, weapon, r))
        .collect();
    let mut left = path(&options, seed.map(|s| s[0]));
    let mut right = right;
    // A hand holding nothing hangs off its forearm and turns with it; a hand on a weapon is
    // placed by the weapon and stays.
    let free_left = |i: usize| poses[i].two_handed < 0.01 && weapon.kind != Kind::Dual;
    let free_right = |_: usize| weapon.kind == Kind::Empty;
    even_out(&mut left, pinned, |i| frames[i].position[Bone::LUpperArm as usize], free_left);
    even_out(&mut right, pinned, |i| frames[i].position[Bone::RUpperArm as usize], free_right);
    frames
        .into_iter()
        .enumerate()
        .map(|(i, f)| finish(skeleton, f, &poses[i], weapon, [left[i], right[i]]))
        .collect()
}

/// The elbow is chosen in steps of a few degrees, and a step taken in one frame of a slow
/// motion shows as a twitch. Spread it over the frames around: the elbow turns about the line
/// from shoulder to wrist, so the hand and the weapon stay exactly where they were.
fn even_out(arms: &mut [Arm], pinned: Option<usize>, shoulder: impl Fn(usize) -> Vec3, free: impl Fn(usize) -> bool) {
    const SPAN: usize = 6;
    let swivel: Vec<f32> = arms.iter().map(|a| a.memory.swivel).collect();
    for (i, arm) in arms.iter_mut().enumerate() {
        // Narrowing toward the ends leaves the first and last frames as they were.
        let mut reach = SPAN.min(i).min(swivel.len() - 1 - i);
        if let Some(pin) = pinned {
            reach = reach.min(pin.abs_diff(i));
        }
        // Measured from this frame's elbow, the short way round the circle.
        let window: Vec<f32> = swivel[i - reach..=i + reach].iter().map(|s| wrap(s - swivel[i])).collect();
        // An elbow that jumps more than a couple of steps between two frames was moved on
        // purpose. One that travels a step at a time is turning, and the average over the
        // window is the same turn without the stairs.
        if window.windows(2).any(|w| (w[1] - w[0]).abs() > 10.0) {
            continue;
        }
        let by = (window.iter().sum::<f32>() / window.len() as f32).clamp(-5.0, 5.0);
        let root = shoulder(i);
        let Some(axis) = (arm.wrist - root).try_normalize() else { continue };
        let turn = Quat::from_axis_angle(axis, by.to_radians());
        arm.upper = turn * arm.upper;
        arm.lower = turn * arm.lower;
        arm.elbow = root + turn * (arm.elbow - root);
        if free(i) {
            arm.hand = turn * arm.hand;
        }
    }
}

fn finish(
    skeleton: &Skeleton,
    frame: Frame,
    pose: &Pose,
    weapon: &Weapon,
    [left, right]: [Arm; 2],
) -> Solved {
    use Bone::*;
    let Frame { mut rotation, mut position } = frame;
    let hips = rotation[Hips as usize];
    let holder = Grip::new(weapon);
    let [lean_sin, lean_cos] = holder.lean;
    let mut overreach = [0.0; 4];
    let mut miss = [Vec3::ZERO; 4];
    let toward = |end: Vec3, target: Vec3| Vec3::new(end.x - target.x, end.y - target.y, target.z - end.z);
    for (arm, [upper, lower, hand]) in [(&right, [RUpperArm, RLowerArm, RHand]), (&left, [LUpperArm, LLowerArm, LHand])] {
        rotation[upper as usize] = arm.upper;
        rotation[lower as usize] = arm.lower;
        rotation[hand as usize] = arm.hand;
        position[lower as usize] = arm.elbow;
        position[hand as usize] = arm.wrist;
    }
    overreach[0] = right.over;
    miss[0] = toward(right.wrist, pose.right_hand + carry(pose));
    overreach[1] = left.over;
    miss[1] = toward(left.wrist, left.aim);
    let wrist_bend = (right.wrist - right.elbow).angle_between(right.hand * Vec3::X).to_degrees();
    let grip_deg = if weapon.kind == Kind::Empty {
        0.0
    } else {
        (right.wrist - right.elbow).angle_between(right.hand * holder.thumb_end()).to_degrees()
    };

    let (grip, blade) = weapon_in(skeleton, &right, weapon);
    // An empty hand strikes with itself: palm to fingertips.
    let empty = weapon.kind == Kind::Empty;
    let blade = if empty { (right.hand * Vec3::X).normalize() } else { blade };
    let tip = grip + blade * if empty { 0.08 } else { weapon.length };
    let pommel = if empty { grip } else { grip - blade * weapon.handle };
    let off = (weapon.kind == Kind::Dual).then(|| {
        let grip = left.wrist + left.hand * palm(skeleton, 0);
        [grip, grip + (left.hand * (Vec3::new(-lean_sin, 0.0, 0.0) + holder.out_of_fist() * lean_cos)) * weapon.length]
    });

    // Legs. The knee points forward (-Z), slightly following the foot.
    for (s, [up, low, foot, toe]) in [
        [LUpperLeg, LLowerLeg, LFoot, LToe],
        [RUpperLeg, RLowerLeg, RFoot, RToe],
    ]
    .into_iter()
    .enumerate()
    {
        let yaw = pose.foot_turn[s].x;
        let facing = turn(Vec3::new(yaw, 0.0, 0.0));
        let pole = (facing * Vec3::NEG_Z + hips * Vec3::NEG_Z * 0.4).normalize();
        // A leg off the floor swung out along that forward (a kick, legs thrown out in the air)
        // leaves the knee no side to bend to, and it rolls aside or flips over. There the knee
        // faces the way the leg is swinging from: up on a leg out in front, down on one behind.
        let along = (pose.feet[s] - position[up as usize]).normalize_or(Vec3::NEG_Y);
        let swung = (facing * Vec3::X).cross(along).normalize_or(pole);
        // Only off the floor: a planted foot keeps its knee over the toes, however far forward.
        let lifted = ((pose.feet[s].y - skeleton.rest[foot as usize].y - 0.04) / 0.1).clamp(0.0, 1.0).max(pose.air);
        let lined = ((along.dot(pole).abs() - 0.5) / 0.4).clamp(0.0, 1.0) * lifted;
        let pole = pole.lerp(swung, lined * lined * (3.0 - 2.0 * lined)).normalize_or(pole);
        // An aimed knee, faded in by the length of the aim so a key without one blends in.
        let aimed = pose.knees[s];
        let pole = (pole * (1.0 - aimed.length().min(1.0)) + aimed).normalize_or(pole);
        let leg = limb(skeleton, &position, [up, low, foot], Vec3::NEG_Z);
        let offset = skeleton.offset(toe as usize);
        let tiptoe = 0.12 * pose.foot_turn[s].y.max(0.0).to_radians().sin();
        let height = pose.feet[s].y - skeleton.rest[foot as usize].y - tiptoe;
        let airborne = ((height - 0.04) / 0.1).clamp(0.0, 1.0).max(pose.air);
        let step = Step { at: pose.feet[s], yaw, ankle: skeleton.rest[foot as usize].y, toe: offset, airborne };
        let mut pitch = pose.foot_turn[s].y;
        // A planted foot a stretched leg cannot keep flat comes up onto its ball.
        let reach = skeleton.offset(low as usize).length() + skeleton.offset(foot as usize).length();
        let short = |p: f32| position[up as usize].distance(step.ankle_at(p)) - reach * 0.999;
        let limit = pitch + 40.0;
        while airborne < 0.5 && pitch < limit && short(pitch) > 0.0 && short(pitch + 2.0) < short(pitch) {
            pitch += 2.0;
        }
        // Only as far as the leg needs: whole steps made the heel, and the knee with it, tick up
        // a few degrees in one frame as the hips sank past each one.
        if pitch > pose.foot_turn[s].y && short(pitch) <= 0.0 {
            let (mut lo, mut hi) = (pitch - 2.0, pitch);
            for _ in 0..12 {
                let mid = (lo + hi) * 0.5;
                if short(mid) > 0.0 { lo = mid } else { hi = mid }
            }
            pitch = hi;
        }
        let sole = turn(Vec3::new(yaw, pitch, 0.0));
        let target = step.ankle_at(pitch);
        let (upper, lower, knee, ankle, over) = two_bone(leg, target, pole);
        overreach[2 + s] = over;
        miss[2 + s] = toward(ankle, target);
        rotation[up as usize] = upper;
        rotation[low as usize] = lower;
        // Off the floor the foot's pitch is measured from the shin, as an ankle bends: a pointed
        // foot stays pointed however far the leg swings, instead of being set against the floor
        // that is not there and wrenching the ankle past its range.
        // Only as the foot actually rises: at take-off and landing `air` is already partly on
        // while the toes are still on the floor, and turning the foot with the shin there slid them.
        let lifted = ((height - 0.04) / 0.1).clamp(0.0, 1.0);
        let sole = if lifted > 0.0 { sole.slerp(lower * turn(Vec3::new(0.0, pitch, 0.0)), lifted) } else { sole };
        rotation[foot as usize] = sole;
        // The foot bends at the ball: the toes stay flat while the heel is up. With the toes
        // up, or off the floor, they go with the foot.
        rotation[toe as usize] = if pitch < 0.0 { sole } else { facing.slerp(sole, airborne) };
        position[low as usize] = knee;
        position[foot as usize] = ankle;
        place(skeleton, &mut position, &rotation, toe as usize);
    }

    // Fingers last: they hang off the finished hands.
    let shapes = [pose.fingers[0].lerp(Hand::GRIP, pose.two_handed), pose.fingers[1]];
    for side in 0..2 {
        let hand = rotation[if side == 0 { LHand } else { RHand } as usize];
        for (digit, local) in shapes[side].rotations(skeleton, side).into_iter().enumerate() {
            for (joint, q) in local.into_iter().enumerate() {
                let bone = finger(side, digit, joint);
                rotation[bone] = hand * q;
                place(skeleton, &mut position, &rotation, bone);
            }
        }
    }

    let free_hand = (pose.two_handed < 0.01 && weapon.kind != Kind::Dual)
        .then(|| [left.wrist, left.wrist + left.hand * palm(skeleton, 0)]);
    // Spins turn the whole character about the floor under the pelvis; flips and tumbles turn it
    // about the pelvis, which stays where it is (the game carries the body through the air).
    let spin = turn(Vec3::new(pose.spin, 0.0, 0.0));
    let over = turn(Vec3::new(0.0, pose.flip, pose.tumble));
    let pivot = position[Hips as usize];
    // A spin turns about the floor under the pelvis, so a body that has travelled turns where it
    // stands instead of swinging round the origin.
    let ground = Vec3::new(pivot.x, 0.0, pivot.z);
    let whole = |p: Vec3| ground + spin * (pivot - ground + over * (p - pivot));
    let spin = spin * over;
    let rotation = rotation.map(|q| spin * q);
    let position = position.map(whole);
    let off = off.map(|o| o.map(whole));
    let free_hand = free_hand.map(|h| h.map(whole));
    let (grip, tip, pommel) = (whole(grip), whole(tip), whole(pommel));
    let arms = [left.memory, right.memory];
    // A free hand has nothing authored to fall short of.
    let gave = [if pose.two_handed > 0.5 || weapon.kind == Kind::Dual { left.gave } else { 0.0 }, if empty { 0.0 } else { right.gave }];
    let blade_used = Vec3::new(blade.x, blade.y, -blade.z);
    let edge = rotation[RHand as usize] * holder.edge;
    let haft_gap = if pose.two_handed > 0.99 && weapon.kind != Kind::Dual {
        let from = left.wrist + left.hand * palm(skeleton, 0) - (right.wrist + right.hand * palm(skeleton, 1));
        let along = (right.hand * holder.held_along).normalize();
        (from - along * from.dot(along)).length()
    } else {
        0.0
    };
    Solved {
        rotation, position, grip, tip, pommel, kind: weapon.kind, off, free_hand, overreach, miss, wrist_bend,
        arms, gave, blade_used, haft_gap, edge, grip_deg,
        air: pose.air,
        reversed: holder.reversed && !empty,
        blade_off: if empty { 0.0 } else { pose.blade.angle_between(blade).to_degrees() },
        head: weapon.head,
    }
}

/// A free hand that bears on the floor lies flat on it, the wrist bent back, instead of
/// running on from the forearm with its fingers into the ground (a cartwheel, a handstand, a
/// hand landing). It starts to as it comes within 32 cm of the floor and is flat from 8, and
/// it never changes by more than a quarter of the way in a frame, so a hand slapped down
/// starts to open before it lands instead of whipping the wrist. As far as the wrist bends;
/// the fingers along the floor the way the hand already pointed, leaning to the body's front
/// where it pointed straight down, so they do not swing from frame to frame. Runs on the
/// solved frames, where the floor is where it is: a tumble or a flip may have put a hand on it.
pub fn hands_on_floor(frames: &mut [Solved], poses: &[Pose], weapon: &Weapon) {
    for side in 0..2 {
        // A fist punched into the floor stays a fist: only an open hand lies flat on it.
        let open = |i: usize| poses[i].fingers[side].curl[1..].iter().sum::<f32>() < 2.0;
        let free = |i: usize| open(i) && if side == 0 { poses[i].two_handed < 0.01 && weapon.kind != Kind::Dual } else { weapon.kind == Kind::Empty };
        let want: Vec<f32> = frames
            .iter()
            .enumerate()
            .map(|(i, f)| if free(i) { crate::track::on_floor(f.position[[Bone::LHand, Bone::RHand][side] as usize].y) } else { 0.0 })
            .collect();
        // Each frame takes the most its neighbours ask for, less a quarter a frame away.
        let amount: Vec<f32> = (0..frames.len())
            .map(|i| (0..frames.len()).map(|j| want[j] - 0.25 * i.abs_diff(j) as f32).fold(0.0, f32::max))
            .collect();
        for (i, f) in frames.iter_mut().enumerate() {
            if amount[i] <= 0.0 || !free(i) {
                continue;
            }
            // Where the character faces: its spin only, which a flip or a tumble leaves alone.
            let front = turn(Vec3::new(poses[i].spin, 0.0, 0.0)) * Vec3::NEG_Z;
            if let Some((wrist, turn)) = flat_on_floor(&mut f.rotation, &mut f.position, side, amount[i], front) {
                // An empty right hand's "weapon" is the hand itself: it lies down with it.
                if side == 1 {
                    for p in [&mut f.grip, &mut f.tip, &mut f.pommel] {
                        *p = wrist + turn * (*p - wrist);
                    }
                    f.edge = turn * f.edge;
                }
            }
        }
    }
}

/// A foot near the floor in a tumble or a flip stands on it: the turn that carries the body
/// over would roll the sole with it, the edge of the foot dug in and the toes sweeping along
/// the floor while the ankle stays put (a cartwheel's landing). The sole is turned level about
/// the ankle as far as the ankle rolls, from 28 cm above the floor down to 13, never by more
/// than a quarter of the way in a frame. An upright pose plants its feet itself.
pub fn feet_on_floor(frames: &mut [Solved], poses: &[Pose]) {
    use Bone::*;
    let over = |p: &Pose| [p.tumble, p.flip].iter().any(|a| a.rem_euclid(360.0).min(360.0 - a.rem_euclid(360.0)) >= 1.0);
    for (shin, foot, toe) in [(LLowerLeg, LFoot, LToe), (RLowerLeg, RFoot, RToe)] {
        let (shin, foot, toe) = (shin as usize, foot as usize, toe as usize);
        let want: Vec<f32> = frames
            .iter()
            .zip(poses)
            .map(|(f, p)| if over(p) { ((0.28 - f.position[foot].y) / 0.15).clamp(0.0, 1.0) } else { 0.0 })
            .collect();
        let amount: Vec<f32> = (0..frames.len())
            .map(|i| (0..frames.len()).map(|j| want[j] - 0.25 * i.abs_diff(j) as f32).fold(0.0, f32::max))
            .collect();
        for (i, f) in frames.iter_mut().enumerate() {
            if amount[i] <= 0.0 || !over(&poses[i]) {
                continue;
            }
            let up = f.rotation[foot] * Vec3::Y;
            let full = Quat::from_rotation_arc(up, Vec3::Y);
            let fits = |k: f32| {
                let ankle = f.rotation[shin].inverse() * Quat::IDENTITY.slerp(full, k) * f.rotation[foot];
                let ahead = ankle * Vec3::NEG_Z;
                let side = (ankle * Vec3::Y).x;
                (-62.0..=47.0).contains(&ahead.y.clamp(-1.0, 1.0).asin().to_degrees()) && side.abs() < 0.6
            };
            let on = amount[i];
            let k = if fits(on) {
                on
            } else {
                let (mut lo, mut hi) = (0.0, on);
                for _ in 0..12 {
                    let mid = (lo + hi) / 2.0;
                    if fits(mid) { lo = mid } else { hi = mid }
                }
                lo
            };
            let turn = Quat::IDENTITY.slerp(full, k);
            let ankle = f.position[foot];
            for b in [foot, toe] {
                f.rotation[b] = turn * f.rotation[b];
                f.position[b] = ankle + turn * (f.position[b] - ankle);
            }
        }
    }
}

/// `front`: the way the character faces, level, whatever flip or tumble it is in.
fn flat_on_floor(rotation: &mut [Quat; COUNT], position: &mut [Vec3; COUNT], side: usize, on: f32, front: Vec3) -> Option<(Vec3, Quat)> {
    use Bone::*;
    let (lower, hand) = if side == 0 { (LLowerArm as usize, LHand as usize) } else { (RLowerArm as usize, RHand as usize) };
    let wrist = position[hand];
    let d = (position[finger(side, 2, 0)] - wrist).try_normalize()?;
    if d.y >= 0.0 {
        return None;
    }
    let forearm = wrist - position[lower];
    let along = (Vec3::new(d.x, 0.0, d.z) + front * 0.4).try_normalize()?;
    let full = Quat::from_rotation_arc(d, along);
    let sign = if side == 0 { -1.0 } else { 1.0 };
    let fits = |k: f32| {
        let [bend, sideways] = crate::limits::wrist(forearm, Quat::IDENTITY.slerp(full, k) * rotation[hand], sign);
        (-78.0..=78.0).contains(&bend) && (-43.0..=48.0).contains(&sideways)
    };
    // The most of it the wrist takes, found finely so that it does not step between frames.
    let k = if fits(on) {
        on
    } else {
        let (mut lo, mut hi) = (0.0, on);
        for _ in 0..12 {
            let mid = (lo + hi) / 2.0;
            if fits(mid) { lo = mid } else { hi = mid }
        }
        lo
    };
    let turn = Quat::IDENTITY.slerp(full, k);
    let mut bones = vec![hand];
    for digit in 0..5 {
        for joint in 0..3 {
            bones.push(finger(side, digit, joint));
        }
    }
    for b in bones {
        rotation[b] = turn * rotation[b];
        position[b] = wrist + turn * (position[b] - wrist);
    }
    Some((wrist, turn))
}

#[cfg(test)]
mod fold_tests {
    use super::*;

    #[test]
    fn folding_a_limb_tightly_never_rolls_its_bones_over() {
        // A shin longer than the thigh: near the end the thigh points back past the bend.
        let limb = || Limb {
            root: Vec3::ZERO,
            lengths: [0.40, 0.41],
            rest: [Vec3::NEG_Y * 0.40, Vec3::NEG_Y * 0.41],
            rest_pole: Vec3::NEG_Z,
        };
        let at = |reach: f32| two_bone(limb(), Vec3::NEG_Y * reach, Vec3::NEG_Z);
        let mut last = at(0.5);
        for step in 1..=84 {
            let next = at(0.5 - step as f32 * 0.005);
            assert!(last.0.angle_between(next.0) < 0.2, "thigh jumps at reach {}", 0.5 - step as f32 * 0.005);
            assert!(last.1.angle_between(next.1) < 0.2, "shin jumps at reach {}", 0.5 - step as f32 * 0.005);
            last = next;
        }
    }
}
