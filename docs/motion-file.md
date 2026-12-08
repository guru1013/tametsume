# The motion file

A TOML file: named poses, then keys that place them in time. Unknown fields are errors.

## Space

Every position and direction is `[right, up, forward]`, in metres, from the character's point of
view: `[-0.2, 1.0, 0.4]` is a little to their left, chest high, in front. Hands are measured from
the floor point under the pelvis, so they travel with `hips`: after a 0.4 m lunge, a hand at
`forward = 0.5` is 0.9 m from the start. Feet are measured from the character's origin and stay put
when the pelvis moves. On the built-in body a hand hangs at about `[0.22, 0.80, 0.02]`, an ankle standing on the
floor is `up = 0.101`, and a hand reaches about 0.5 m forward, less with both on the grip. A foot's
`up` is not the ankle's height on your character: `0.101` stands it on the floor on any skeleton,
and what you write above that is the lift (scaled with the body).
Its shoulders are 1.27 m up, the arm is 0.43 m from shoulder to wrist and the leg 0.77 m from hip
to ankle.

## A whole file

A plain two-handed thrust: the hand travels along the blade, so the point leads.

```toml
name = "thrust"                   # also the file names written
cancel = 0.55

[weapon]
lean = 15

[poses.stance]
hips = [0.0, -0.07, 0.0]
hips_turn = [20, 4, 0]
chest_turn = [-6, 4, 0]
left_foot = [-0.14, 0.101, 0.22]
right_foot = [0.16, 0.101, -0.18]
left_foot_turn = [-8, 0]
right_foot_turn = [35, 0]
right_hand = [0.08, 0.98, 0.29]
right_elbow = [0.8, -0.6, -0.4]
blade = [-0.1, 0.45, 1.0]
two_handed = true
left_elbow = [-0.8, -0.6, -0.3]

[poses.windup]
from = "stance"
hips = [0.02, -0.12, -0.08]
hips_turn = [35, 4, 0]
chest_turn = [10, 2, 0]
right_hand = [0.11, 0.91, 0.19]
right_elbow = [0.5, -0.64, -0.53]
blade = [-0.15, 0.27, 1.0]

[poses.impact]
from = "windup"
hips = [-0.02, -0.18, 0.16]
hips_turn = [-2, 10, 0]
chest_turn = [-10, 10, 0]
left_foot = [-0.14, 0.101, 0.44]
right_foot_turn = [30, 28]
right_hand = [0.09, 0.9, 0.43]
right_elbow = [0.73, -0.93, 0.06]
blade = [-0.05, 0.21, 1.0]

[[keys]]
t = 0.0
pose = "stance"
[[keys]]
t = 0.14
pose = "windup"
ease = "out"
[[keys]]
t = 0.20
pose = "windup"
[[keys]]
t = 0.30
pose = "impact"
ease = "in"
hit = true
stop = 0.06
[[keys]]
t = 0.55
pose = "impact"
[[keys]]
t = 0.90
pose = "stance"
ease = "out"
```

## The sheet

One column per key and per moment between. Rows from the top: from above and the side as a game
camera sees it, three-quarter front, side, straight down, then close-ups of the two hands.

## Poses

A pose lists only what differs from the pose named in `from`. A pose without `from` starts from
the default: standing straight, arms down, sword in the right hand.

| field | value |
|---|---|
| `from` | name of another pose in this file |
| `hips` | pelvis offset from standing; `up` negative to crouch |
| `hips_turn`, `chest_turn`, `head_turn` | `[yaw, pitch, roll]` degrees. Positive: turn right, lean forward, lean right. The chest is relative to the pelvis; the head is relative to the character, so the eyes stay on target. Negative pitch arches back |
| `waist_turn` | the lower back, when it should bend differently from the chest (an S curve) |
| `spin` | degrees the whole character turns, feet included; positive turns right, count past 360 |
| `right_hand`, `left_hand` | wrist position. `left_hand` is ignored while `two_handed` |
| `right_elbow`, `left_elbow` | direction the elbow points: `[0.8, -0.6, -0.4]` is out, down and back. For the left arm "out" is a negative first number |
| `blade` | direction the weapon points from the grip |
| `left_blade` | the second sword (`kind = "dual"`) |
| `two_handed` | `true` or `false`: the left hand holds the grip below the right |
| `left_foot`, `right_foot` | ankle position |
| `left_foot_turn`, `right_foot_turn` | `[yaw, pitch]` degrees. Positive yaw turns the toes right; positive pitch raises the heel, negative raises the toes |
| `left_fingers`, `right_fingers` | `relax`, `grip`, `trigger`, `open`, `spread`, `blade`, `fist`, `claw`, `point`, `seal`, `victory`, `gun`, `thumbs_up`, or five curls 0..1, thumb first |

## Keys

At least two `[[keys]]`, in time order.

| field | value |
|---|---|
| `t` | seconds |
| `pose` | name of a pose |
| `ease` | how the motion arrives from the previous key: `smooth` (default), `out` (fast start, settles), `in` (arrives at full speed: into a hit), `snap` (explodes, brakes hard), `linear` |
| `follow` | overshoot after arriving, as a fraction of the distance travelled (0.05 to 0.15) |
| `hit` | `true` on the moment the blow lands |
| `stop` | suggested hit-stop for the game, seconds |

A strike is usually wind-up `out` → the same pose held → impact `in` → follow-through `snap` →
zanshin → recover.

## The rest

At the top: `name`; `cancel`, the time from which the next combo attack may take over (after the
hit); `loop = true` for a cycle such as an idle, whose last key names the same pose as its first (breath, leads and drags then carry across the seam); `after`, the file of the attack this one follows; `authored_hips`, the hips height the
positions were written for, if not the built-in body's.

`[weapon]`: `kind` (`sword`, `dual`, `hammer`, `staff`, `pistol`), `length` grip to tip, `handle`
grip to butt (defaults 0.82 and 0.16), `gap` between the two hands (negative puts the second hand further up, as on a long gun), `head` the radius of a hammer head, and how it sits in the fist:
`lean` tips the point toward the fingertips, so more in line with the forearm (about 15 for a
katana, 35 for a level one-handed thrust, which otherwise droops), `tilt` the other way it can
come off square. In a game, copy both from how the weapon model is attached.

`[feel]`: `weight` (0 anime, 1 physical), `punch` (exaggerate wind-up and follow-through),
`drift` (how much a held pose keeps creeping), `step_fps` (12 for "on twos"), `breath`,
`hips_lead`, `chest_lead`, `blade_drag`, `head_drag`, `follow_hz`, `follow_decay`.
