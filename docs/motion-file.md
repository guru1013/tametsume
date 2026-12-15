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

One column per key and per moment between. Rows from the top:
- from above and the side, as a game camera sees it;
- three-quarter front;
- side;
- straight down;
- the game camera at game size;
- close-ups of the two hands, left then right.

Each view has a yellow arrow on the floor for the way she faces. An orange `R` and a blue `L`
mark her right and left sides, in the colours of her right and left limbs.

The close-ups keep one three-quarter camera in every frame, so a turning wrist shows as a turn.
Each one draws the weapon's handle and the start of its blade when they are within reach of that
hand. A second hand that should hold the haft and is more than 3 cm off it is captioned
`OFF` and the gap in cm, in red. While both hands hold the weapon, the left cell frames both hands
on the handle instead, from whichever side keeps one hand from hiding the other. That camera
changes side between columns, captioned with the side of her it looks from (`FROM L-FRONT`,
`FROM R-BACK`, ...), and each hand is marked `L` or `R`: use the cell to check the grip, not to
follow the motion. The
right-hand cell keeps its one camera. `GAP` is how
far apart the wrists are along the handle, in cm: about 10 is a fist's width between them,
under 7 the fists touch.

## Poses

A pose lists only what differs from the pose named in `from`. A pose without `from` starts from
the default: standing straight, arms down, sword in the right hand.

| field | value |
|---|---|
| `from` | name of another pose in this file |
| `hips` | pelvis offset from standing; `up` negative to crouch |
| `hips_turn`, `chest_turn`, `head_turn` | `[yaw, pitch, roll]` degrees. Positive: turn right, lean forward, lean right. The chest is relative to the pelvis; the head is relative to the character, so the eyes stay on target. Negative pitch arches back |
| `waist_turn` | the lower back, when it should bend differently from the chest (an S curve) |
| `spin` | degrees the whole character turns about the floor under the pelvis, feet included; positive turns right, count past 360. `spin`, `flip` and `tumble` run at an even rate through the keys on the way and only come to rest where the turn stops or reverses; the key's `ease` does not apply to them |
| `flip` | degrees the whole body turns head over heels about the pelvis; positive is a front flip, negative a back flip; count past 360. Use with `air = true` |
| `tumble` | degrees the whole body rolls sideways about the pelvis (cartwheels, side flips); positive rolls toward the right hand. Through a flip or a tumble a foot written on the same spot of the floor at two keys (its local position turned back by the turn) stays there between them, its sole kept level as far as the ankle rolls; an open free hand that comes down on the floor lies flat on it, the wrist bent back, and holds its spot against `track` (a fist stays a fist) |
| `right_hand`, `left_hand` | wrist position. `left_hand` is ignored while `two_handed` |
| `right_elbow`, `left_elbow` | direction the elbow points: `[0.8, -0.6, -0.4]` is out, down and back. For the left arm "out" is a negative first number |
| `left_wrist` | a free left hand bent at the wrist, degrees `[bend, sideways]`, read as the report's `left wrist bend` and `left wrist sideways` read them (bend -80 to 85, sideways -45 to 50): `[-55, 10]` lifts the palm, pushing. Unwritten, the hand hangs straight off the forearm; on a weapon it is ignored. The hand stays where `left_hand` puts it |
| `right_wrist` | the same for the right hand when it holds nothing (`[weapon] kind = "empty"`), read as `right wrist bend` and `right wrist sideways`: `right_wrist = [-60, 0]` turns the palm out for a palm strike. On a weapon it is ignored |
| `blade` | direction the weapon points from the grip |
| `grip` | degrees between the weapon hand's forearm and the weapon (its handle end when `[weapon] reversed`), 30 to 150, or 20 to 150 in a `carry`. The wrist's ulnar bend runs out first: at `lean` 15 a fist holds no less than about 30, and asking for less gets that. The solver swings the elbow and rolls the forearm to reach it instead of bending the wrist. Left out, the solver picks the grip itself: 30 to 50 in a guard or at the hit, as a kendo guard holds it. Captured katana cuts swing through 45 to 108 (median 78); write about 80 where the handle would otherwise point back along the forearm into the body |
| `arms` | `"floor"` (default) or `"chest"`. With `"chest"` this pose's `right_hand`, `left_hand`, elbow hints and `blade` are written as seen from the chest of a body standing straight (the chest is 1.22 m up; a hand at `[0.3, 1.1, 0.4]` is out to the right and in front of it): dropping `hips` or turning `hips_turn` and `chest_turn` then carries the arms along instead of leaving the hands where they were over the floor. The report's `keys` gives every key's hands seen from the chest, so a floor-written pose can be copied over |
| `left_knee`, `right_knee` | direction a knee points, as the elbow hints do. Left out, the knee points forward and a little toward its foot; a deep lunge's back knee wants down and in, `[-0.2, -0.8, 0.3]` for the right |
| `left_shrug`, `right_shrug` | the shoulder girdle, `[raise, forward]` degrees from the chest: up toward the ear, rounded forward. Left out, the solver shrugs it after where the hand goes; `tametsume keys` writes it from capture |
| `left_blade` | the second sword (`kind = "dual"`) |
| `two_handed` | `true` or `false`: the left hand holds the grip below the right |
| `left_foot`, `right_foot` | ankle position |
| `left_foot_turn`, `right_foot_turn` | `[yaw, pitch]` degrees. Positive yaw turns the toes right; positive pitch raises the heel, negative raises the toes. Off the floor (`air`) the pitch is from the shin, so a pointed foot stays pointed however the leg swings |
| `left_fingers`, `right_fingers` | `relax`, `grip`, `trigger`, `open`, `spread`, `blade`, `fist`, `claw`, `point`, `seal`, `victory`, `gun`, `thumbs_up`, or five curls 0..1, thumb first |
| `air` | `true` while off the ground: no floor for the feet or the weapon, no foot planting. The hips stay at standing height; the game moves the body |

### Describing a pose

A pose can say what the body does instead of where each part goes. Each description is turned
into the fields above, measured on the body the file is written for (leg 0.77 m from hip joint
to ankle, arm 0.43 m from shoulder to wrist) and fitted to the character like the rest. A pose
may mix them with numbers; within one pose the description wins over the field it sets, and
`from` carries both on.

| field | says | sets |
|---|---|---|
| `crouch` | how low the body sinks, as a share of the leg: 0.12 a guard, 0.15 a fencing lunge, 0.3 a deep stance, 0.5 a squat. With the trunk pitched forward (`lean`) the pelvis also sits back behind the feet until the body's weight is over them, about 11 cm at `crouch` 0.3 and `lean` 40; upright, it stays over them. Writing `hips` places the pelvis by hand instead | the height of `hips`, and its forward place under a lean |
| `face` | which way the hips face, degrees right of forward: 0 square on, 90 side-on | the yaw of `hips_turn` |
| `lean` | how far the trunk leans, degrees forward (negative back), or `[forward, right]` to tilt it sideways too; half in the pelvis, half in the spine above it | the pitch (and roll) of `hips_turn` and `chest_turn` |
| `twist` | how far the chest turns against the hips, degrees right: the coil of a wind-up | the yaw of `chest_turn` |
| `stance` | `{ width = 0.34, depth = 0.44, front = "left" }`: metres between the ankles across and front to back, and which foot leads, around the pelvis | both feet, flat on the floor |
| `weight_on` | `{ foot = "left", share = 0.7 }`: which foot carries the body and how much of it (0.5 even, 1 all). The feet stay planted; the pelvis moves over that foot, the free hip drops (10 degrees with all the weight on one foot, past life as anime draws it) and the shoulders tilt back over the standing leg, and past 0.6 the other heel comes up off the floor as that leg goes slack. The way a body at rest shifts its weight in an idle | the across and front-to-back of `hips`, and the roll of `hips_turn` and `chest_turn` unless the same pose writes those |
| `step` | `{ foot = "left", forward = 0.62, side = 0, up = 0 }`: one foot moved from where the pose it comes from has it, metres (`side` is away from the body's middle) | that foot |
| `look` | where the eyes go: a direction by name (`"forward_down"`) or vector, or `"target"` | the yaw and pitch of `head_turn` |
| `hang` | `"left"`, `"right"` (an empty right hand only) or both: that arm hangs loose, plumb under its shoulder whatever the trunk does, a few centimetres ahead of the thigh, the elbow softly bent and pointing back, the wrist dropped and the fingers relaxed | that hand, and its elbow, wrist and fingers where this pose does not write them |
| `reach` | `{ hand = "right", toward = "forward", extend = 1.0 }`: a hand sent from its shoulder along a direction of the body, `[right, up, forward]` or named (`forward`, `back`, `up`, `down`, `out`, `across`, joined with `_`: `forward_up`), `extend` the share of the arm (0.2 to 1). The shoulder is where this pose's crouch, lean and twist put it. A list for both hands | that hand |

Directions can be named everywhere a pose takes one: `right_elbow = "out_down"`,
`left_knee = "forward_in"`, `blade = "forward_up"`. The words are `forward`, `back`, `up`,
`down`, `right`, `left`, `out` (away from the body's middle on that limb's side), `in` and
`across` (toward and past it), joined with `_`. A vector `[right, up, forward]` still works.

When the motion is aimed at someone, write where they stand once, at the top of the file:
`target = [right, up, forward]` metres in the world the character starts in, about the height
the blow should land. Then `reach = { ..., toward = "target" }`, `look = "target"` and a hit key's
`at = "target"` all follow it, and moving the opponent is one line. A blade is not pointed at it
from the hand (that lies along the forearm, which no wrist holds): the hit's `at = "target"`
turns it and moves the hand as far as the arm can, and `missed_target` says when it cannot.

`motions/anime/study/thrust.toml` writes its guard and its drive this way:

```toml
[poses.impact]
from = "stance"
crouch = 0.42
face = 16
lean = [50, -8]
twist = -10
step = { foot = "left", forward = 0.62 }
reach = { hand = "right", toward = [0, 0.35, 1], extend = 1.0 }
```

## Keys

At least two `[[keys]]`, in time order.

| field | value |
|---|---|
| `t` | seconds |
| `pose` | name of a pose |
| `ease` | how the motion arrives from the previous key: `smooth` (default), `out` (fast start, settles), `in` (arrives at full speed: into a hit), `snap` (explodes, brakes hard), `linear` |
| `follow` | overshoot after arriving, as a fraction of the distance travelled (0.05 to 0.15) |
| `hit` | `true` on the moment the blow lands |
| `strike` | what lands the blow at a `hit`: `weapon` (default: the tip, or the right fist empty-handed), `left_hand`, `right_hand`, `left_foot`, `right_foot`. Impact speed and `weak_impact` timing are measured on it; a kick's chain is not judged |
| `stop` | suggested hit-stop for the game, seconds: about 0.13 light, 0.2 heavy, 0.27 finisher (8, 12, 16 frames at 60 fps). Written to clip.json `stops` for the game to freeze on; the clip itself is not lengthened |
| `hold` | seconds to stay on this pose before moving on, so a game frame lands on it (an aim, a contact); the same as a second key on the same pose, but drift leaves it still. The trunk may stir a few millimetres at its end, leading into the next move |
| `at` | at a `hit`, where the blow lands: `[right, up, forward]` metres in the world the character starts in, as `[[contacts]]` write it. The weapon's tip lands there, or the wrist or toes of what `strike` names. The tool turns the blade toward the spot and moves the striking hand or foot (and the keys after it that keep that hand or foot where the hit put it) until it lands within a centimetre, through any `spin`, `flip` or `tumble`. A spot the limb cannot reach from the pose is not chased: the key stays as written and `missed_target` says how far short and how far the spot is from the pelvis, with a `try` that steps the hips and the front foot (the standing foot for a kick) toward it far enough to land, when one does. clip.json's hit `events` carry it as `at`. A wrist or limb that snaps or pops near the hit because of the aim is reported as `aim_strain`, with how far the blade was turned and the hand moved and the warning it stands for |
| `release` | `true` where the hands let go of something thrown |
| `tuck_ok` | `true` where the weapon is meant to lie against the body, from the key before this one to the key after: a draw from or return to a sheath. Silences `blade_tucked` there |
| `brace` | after a hit key, on a blow met and thrown back: `"compress"` (pressed furthest), `"rebound"` (driving out), `"recover"` (back on guard). The rebound is judged as the blow; the report's `brace` measures each stretch |
| `plane` | at a `hit`, the plane the cut is meant to travel in: `level`, `diagonal_down`, `diagonal_up` or `vertical`. A rising one (`diagonal_up`, `vertical`) silences `swing_scoop` |
| `arc` | which way round the weapon hand and the blade swing into this key: `short` (default), `long` (the other way round: a cut that passes over or behind), `front` or `back` (whichever passes in front of or behind the body). On a key with `arc` or `via` the weapon hand swings about the chest of the moment, carried by the hips and chest, so a dropping, turning trunk takes the arc with it; on other keys it swings about a fixed point at chest height |
| `via` | a point the weapon hand passes through on its way into this key, written as `right_hand` is, reached half way there in time. Widens a cut that the plain arc between two keys would cut short |

clip.json lists each hit and release under `events`: the time and frame, both hands, the point between them, the weapon tip, and the velocities of the hands and the tip, all `[right, up, forward]` in metres of the target body. A game launches a thrown object or spawns a hit effect from these, so it does not hard-code times.

clip.json's `grip` says how the weapon sits in the right hand, in that hand's own frame: `point` (grip to tip) and `edge` (the way the cutting side faces). A game or importer that hangs a weapon mesh on the hand turns it once so the mesh's own point and edge lie on these; the hand's rotation then carries the edge where the motion meant it in every frame. `edge` lists that direction per frame, to check against.

A strike is usually wind-up `out` → the same pose held → impact `in` → follow-through `snap` →
zanshin → recover.

## Contacts

A hand or foot that holds one spot of the world while the body moves over it is a
`[[contacts]]` entry rather than something the keys have to keep in place: a cartwheel's hands,
a vault over a rail, a foot pivoted on through a spin.

```toml
[[contacts]]
part = "right_hand"     # left_hand, right_hand, left_foot, right_foot
at = [0.95, 0.07, 0.0]  # [right, up, forward] in the world the character starts in
from = 0.60
to = 0.76
ease = 0.06             # seconds either side to come down onto the spot and lift off it
```

`at` is where the wrist or the ankle is: a foot flat on the floor at 0.101 up, a palm flat at
0.07. On every frame from `from` to `to` the tool turns the spot back by that frame's `spin`,
`flip` and `tumble` and the hips' travel, so that, turned again with the body, the part lands on
it; the keys only shape the body. Within `ease` either side the part comes down from above and
lifts straight off, rather than sliding along the floor. A free hand that bears on the floor
with open fingers lies flat on it, and `[feel] track` holds it on its spot. A cartwheel written
this way (`motions/anime/air/cartwheel.toml`) needs a key every 0.08 s or so for the body, not
one every two frames for the contacts.

## The rest

At the top: `name`; `cancel`, the time from which the next combo attack may take over (after the
hit); `loop = true` for a cycle such as an idle, whose last key names the same pose as its first (breath, leads and drags then carry across the seam); `windup = false` for a parry, counter or reflex swat that lands from wherever the character is (the checks stop asking for a bigger, lower hit than the first pose and report `early_travel_cm`, how far the weapon got in the first 0.1 s); `after`, the file of the attack this one follows; `then`, the file the game plays when this one ends, usually the idle (only checked: `end_gap` says how far the last frame is from that motion's first, with the ground travel taken out); `authored_hips`, the hips height the
positions were written for, if not the built-in body's.

`[weapon]`: `kind` (`sword`, `dual`, `hammer`, `staff`, `pistol`, `empty`), `length` grip to tip, `handle`
grip to butt (defaults 0.82 and 0.16), `gap` between the two hands (negative puts the second hand further up, as on a long gun), `head` the radius of a hammer head, and how it sits in the fist:
`lean` tips the point toward the fingertips, so more in line with the forearm (about 15 for a
katana, 35 for a level one-handed thrust, which otherwise droops), `tilt` the other way it can
come off square. In a game, copy both from how the weapon model is attached. `mass` is in
kilograms and matters only with `[physics]` (by kind if left out: sword 1.1, hammer 6, staff 1.5,
pistol 0.9). `edge` is the way the cutting side or a hammer's face points, in the weapon's own frame: `[0, 0, 1]` runs from the grip to the tip and `[0, -1, 0]`, the default, is the side the knuckles face; a weapon file gives it as `frame.edge`, and `flat_cut` judges the blow by it. For a pistol, `fires` is the fixed way a game sends the shot, `[right, up, forward]` in the body's frame, for a game that fires straight ahead (say) rather than down the barrel; left out, the shot is taken to go where `blade` aims at the hit. The report's `shots` gives the muzzle and barrel at each hit, and `muzzle_off` warns when the barrel misses the shot's direction by more than 5 degrees. `empty` (or `none`) is a bare hand for punches, slaps and swats: the hand follows the
forearm, `blade`, `length` and `handle` are ignored, and `two_handed` is refused. Shape it with
`right_fingers` (relaxed unless set).

`reversed = true` holds the weapon the other way round in the fist (sakate, a blade trailing
along the forearm): the blade leaves under the little finger and the handle's butt by the thumb.
`blade` still says where the blade points and `length` and `handle` keep their meaning; never
swap them to fake a reversed hold, since the report then takes the handle for the blade and
`grip_inverted` fires. Held reversed, `grip` and the grip bands are measured to the handle end,
the end that leaves the thumb side, so a reversed fist is judged by the same ranges as an
ordinary one. clip.json's `weapon` says `reversed`.

A weapon that floats by the hand instead of being held (a spellbook, an orb) is `kind = "empty"`
with `floats = { at = [0.16, 0.06, 0.12], facing = [0, 0, 1], up = [0, 1, 0], lag = 0.1 }`: the
right hand is free, so `right_fingers`, `right_wrist` and a palm strike work as on the left, and
the weapon hangs `at` metres `[right, up, forward]` from the right wrist in the chest's frame,
its front toward `facing` and its top toward `up`, trailing the hand by `lag` seconds. The sheet
draws it as a green slab. clip.json `floats` gives `at`, `facing` and `up` per frame in the space
of `smears`; in Godot, `floating_at(time, skeleton)` returns its transform. Giving a floating
weapon a `kind` that is held is an error: a held weapon curls the hand round it.

`kind`, at the top under `name`: what the motion is meant to be (`katana_cut`, `finisher`,
`iai_draw`, `sheathe`, `parry`, `launcher_rise`, `thrust`, `spin`, `aerial`, `acrobatics`, `kick`,
`punch`, `guard`, `hit_react`, `dash`, `carry`, `idle`, `dance`, `hammer_smash`; left out,
`default`). `carry` is a walk, run or dash cycle with a sword in hand: no blow, the feet not
judged for sliding (the game moves the root), and the blade kept at least 15 degrees off the
forearm, since arm and sword in one line cannot be held. A carry may write `grip` down to 20. It
picks the profile in `crates/tametsume/profiles/` the motion is judged by: which checks apply and
their limits, each with what it rests on. `--kind` and `--profile file.toml` override it from the
command line.

`[checks]`: this motion's own changes to its profile, with a comment saying why. `off = [codes]`
stops judging those codes, `on = [codes]` brings back ones the kind turned off, and any profile
value can be set: `tuck_cm`, `scoop_deg`, `foot_slide_cm`, `[checks.joints] "hip flex" = [-45, 160]`,
or a phase's grip band, `[checks.grip.impact] angle = [10, 90]` and `deviation = [-55, 10]`
(degrees between forearm and blade, 0 in line; wrist bend, negative toward the little finger).
The phases are `guard`, `windup`, `swing`, `impact` (the hit and two frames after) and `follow`.

```toml
[checks]
off = ["foot_slide"]   # the front foot glides on purpose (a slide-step)
```

`[physics]`: leave it out and the motion is played as drawn. With it, the written poses become the
goal of a body with limited strength, carrying real masses under gravity. A body strong enough
plays them as written; one that is not starts late, sags and overshoots.

```toml
[physics]
strength = 1.0      # 1 is an action hero; 0.5 struggles with a quick full cut
body_mass = 55      # kg; left out, the body file's, or 55
gravity = 1.0       # 0.4 for a floating, low-gravity feel
amount = 1.0        # blend between the drawn motion (0) and the simulated one (1)
snap = 1.0          # makes up a visible miss at hits and held poses (0 = never)
right_hand = 0.0    # extra kg hung on a hand (a gauntlet), likewise left_hand
torso = 0.0         # extra kg on the trunk (armour, a pack)
```

The simulation comes first and is left alone when it reads well: missing the hit by under 5 cm
and 8 degrees, nothing is changed. Past that, `snap` puts the hit and any held pose back as
written (`load.corrected` says so) and the lag, sag and overshoot stay between them. A body more
than a little short (10 cm or 15 degrees) loses the correction by degrees, and by twice that has
none: a blow meant to labour still does.

If a `<name>.body.json` sits beside the `--skeleton` file (`character.vrm` and
`character.body.json`), its volumes give the body's mass, the weight of an arm and how thick the
head, trunk, thighs and shins are for the clearance checks; the report shows what was used as
`body`. The format is `tametsume-body-1`: `total_mass_kg` and `volumes`, each with `name`,
`mass_kg` and a `shape` holding `radius` or `radii`.

The report's `load` gives what the motion asked of the arms, wrists, waist and legs, as a multiple
of what they have, and how far the hand and weapon fell short. Anime timing asks for more than a
body has for a frame or two, so judge by the shortfall (`too_heavy`), not the multiples. This is
not a ragdoll: it moves the hips, chest, hands and weapon, and the solver keeps the limbs
anatomical. It does not model balance or falling, and momentum does not carry into an `after`
attack.

`[feel] track` (0 to 1, off by default): tracked physics, a hand-held ragdoll laid over the
finished motion. The trunk (spine, chest), neck, head and arms are rigid masses on joints; each
joint is a damped spring with a limited pull, chasing the compiled pose, and the body feels the
motion's turns, the shove of the pelvis and the arms' and weapon's own weight through the
shoulders. What it does is kept at `track` of its size: the trunk and head lag a little behind a
big move, carry past where it stops and settle; a hand holding nothing swings after the body; the
elbows trail. The pelvis follows the compiled path except that each blow pushes back on it: after
the hit it sinks and tips toward the blow on its knees, by the momentum of what landed the blow
(an arm and its weapon, or a leg), and comes back up, at most 9 cm; the legs are solved again
from the moved hips so the feet stay exactly where they were (the body cannot fall). A hand on the weapon is put back exactly where it was by solving the arm again
from where the trunk carried the shoulder, so the weapon, its edge and every number about it are
as compiled; and the springs stiffen into every hit, held pose, the `cancel` frame and the last
frame, which come out exactly as compiled; after a hit they loosen (by `loosen` of their
frequency) for about a fifth of a second, so the weight carries through the follow-through, then
take hold again. Once the `cancel` frame has passed the springs are damped near critically and
the trunk and head may stray only about a third as far (about 10 degrees over the whole trunk),
so the way back to the guard does not swing past it if the game plays the clip to its end. The keys' own one-frame snaps are drawn, not felt:
the body responds to the motion's broad strokes (smoothed at 5 Hz), so `tsume` spacing survives.
Where the result would bend a joint further past its range, push an arm deeper into the body or
take a held hand out of reach than the compiled frame does, or move a hand faster against the
chest than anywhere in the compiled clip, less of it is kept there (the trunk gives way first,
the knees after). Fixed step
(1200 Hz), no randomness: the same file gives the same clip.

```toml
[feel]
track = 1

[track]          # stiffness per part, a multiple of the built-in (1); stiffer lags less
trunk = 0.35     # spine and chest (softer is also let stray further, up to twice)
head = 1.0       # neck and head
arms = 1.0       # arms with a hand on the weapon (only their elbows show it)
free = 1.0       # an arm holding nothing
loosen = 0.6     # how far the springs loosen after a hit, 0 to 0.9
root = 2.0       # how much of each blow's push the knees take; 0 keeps the pelvis as compiled
                 # (unset: the kind's `track_root`, 2, or 0 for launcher_rise and aerial)
bounce = 0.0     # anime overshoot, 0 to 1: the springs are damped less (by up to 45%) and the
                 # head's lag drawn up to twice as far, so the body swings past each stop and back
```

The values shown are the defaults. On a sword cut the knees give 2 to 4 cm (the arms, held to
the weapon, limit how far the shoulders can drop); on a kick, whose leg carries more mass, 6 to
9 cm.

`[float]`: the character hovers, floats or drifts weightless for the whole motion (a flying
caster, a ghost, a fighter in zero gravity). Every pose is off the ground unless it says
`air = false`. Legs left unwritten hang relaxed (knees soft, toes pointed, one higher than the
other); feet are measured from the pelvis and trail it by `dangle` seconds (0.1), turned as the
pelvis was then. Twisting the chest turns the hips and legs back by `reaction` of that twist
(0.35), since there is no floor to push from: a blow swings the legs the other way. The body
rises and sinks by `bob` metres (0.02) `rate` times a second (0.45; a loop gets a whole number).
Ground-driven measures are off: foot slide, the floor, `stiff_hit`, and the trunk chain and its
advice. An empty `[float]` table takes all the defaults.

`[feel]`: `tsume` (0 to 1, anime spacing, 溜め・詰め: the in-betweens are packed toward the keys, so the body lingers on each strong pose and crosses to the next in a few frames; a move eased `in` still arrives at speed, and a move under about 0.1 s is left as written so its crossing keeps two or three frames. From 0.5 up the fast crossings are hints rather than `limb_snap`, `blink_swing` and `hand_jump` warnings, and clip.json's `smears` lists each frame where a hand, foot or the weapon tip crosses more than 10 cm, with where it was before and after, `base_from`/`base_to` (the other end of what sweeps: the grip for the tip, the elbow for a hand, the knee for a foot) and `blow` (the part that lands a hit, over the 0.3 s into it), for the game to draw a smear or speed lines (`godot/tametsume_smear.gd` draws them: `smear.update(clip, clip.clip_time(played))`, the blade's sweep as a sheet held through a hit-stop, and in an unarmed motion the shin or forearm that lands the blow); clip.json's `accents` gives, per hit (`kind = "hit"`) and per landing (`"landing"`: a light blow's shake, straight down, with no flash and no hold), what the game layers on to sell it, scaled by the hit's `stop` (0.2 s is `strength` 1): `shake` (a camera offset along the blow, `direction * amplitude_m * e^(-t/decay_s) * cos(2 pi hz t)` from the hit), `flash` (the frame and how many frames an impact flash covers: a quarter of the hit-stop, 2 to 4) and `secondary` (hold spring bones and cloth for `hold_s`, the hit-stop, then give them `velocity`, the throw of the body stopping dead: 0.3 of the blow's speed, at most 4 m/s; `parts` gives it per thing that hangs: `hair` from the head, `cloth` from the pelvis, `scabbard` from the left hip, each the velocity its hanging point comes into the hit with over the last 4 frames plus that throw, all of it for hair, 0.7 of it for cloth, 0.35 for a scabbard tied at the belt, at most 8 m/s by the same share). The preview's ponytail is thrown the same way, and `--video` plays the hit-stop, shake and flash on the game camera as a game would. `godot/tametsume_clip.gd` plays them from the time the game has played, hit-stops included: `clip_time(played)` (the clip time to pose, held on each hit for its stop), `shake(played)`, `flash(played)` (0 to 1), `secondary_held(played)` (freeze spring bones and cloth through the hit-stop; `godot/tametsume_springs.gd` does it for `SpringBoneSimulator3D`, holding the bones where the stop caught them) and `secondary_push(played)` (the push per part from the end of the hit-stop, fading, for a spring bone simulator's external force or cloth's wind)), `weight` (0 anime, 1 physical), `punch` (exaggerate wind-up and follow-through),
`slack` (0 to 1: where nothing is meant, between blows and before the handover, the arms go loose at the shoulders and a held weapon's hands sink, up to 8 degrees), `stretch` (0 to 0.6, anime stretch: a hand crossing faster than 5 m/s draws its arm longer, up to this share at 12 m/s; with both hands on one haft the blade is drawn longer instead, never through the floor. The hit frame and the next are drawn as they are. Checks judge the body unstretched; the sheet, the video, clip.json `lengths` (per bone, length per frame as a multiple of rest) and `blade_lengths` (grip to tip per frame), the .vrma (translation tracks on those bones) and the Godot player (`Clip.blade_length(time)` for the weapon mesh) show it stretched), `squash` (0 to 0.3, anime squash: on each blow, weighted by its `stop`, and each landing the trunk is drawn shorter by up to this share and the hips sink with the knees bending, feet where they were; deepest on the contact and the two frames after, then it springs back a little past its length and settles within about 0.25 s. Drawn like `stretch`: the checks see the body as solved, clip.json `lengths` carries the spine and `rotations`/`hips` the deeper knees), `arc` (0 to 1, spine arc: the spine's bend, chest against hips in pitch and roll, is drawn this much further on every key but the first and the last, about the middle of the spine (the pelvis tips back by half, the chest on by half), deepening the C of the gather and the reverse C of the blow. Judged like any pose: where it would bring a warning the motion without it does not have, make a hint-level jump or pop a warning, or leave a joint out of range, jumping or popping in the finished clip.json that the clip without it does not, it is tried at half, then a quarter, then left off. On top of that the arc is drawn: each frame the spine bends up to half its own bend further (at most 15 degrees), the shoulders are put back where they stood and the pelvis moves the other way, the knees giving to keep the feet, and both arms are solved again so the hands, the weapon and the fingers stay exactly where they were (a straight arm may be drawn up to 4% longer, as `stretch` draws it, and an elbow swivels a little where the wrist would leave its range). Each frame takes as much as keeps its joints in range, its elbows down and its arms out of the trunk; the arc then changes at most 1.5 degrees a frame and is lowered where a joint would turn faster or pop where the solved body did not, and the whole is halved or dropped (then the squash) where the finished clip.json would still show a fault the solved body does not. Where only the posed arc brings a warning, it alone is lowered (`arc_keys`, the share of `arc` the key poses take, default 1) and the drawn arc stays), `drift` (how much a held pose keeps creeping), `step_lift` (how far a foot that moves between two keys is lifted on the way, as a share of the tool's own step, default 1; `tametsume keys` writes 0, its keys saying where the foot is), `step_fps` (12 for "on twos"), `breath`,
`hips_lead`, `chest_lead`, `blade_drag`, `head_drag`, `follow_hz`, `follow_decay`, `leads` (`true`;
`false` turns the leads, drags and the chain off, for keys copied from capture that carry their own;
they also fade out by themselves where keys sit two frames apart or closer), and `chain`
(1, the default, to 0): around each hit the hips and chest start the blow first and are already
braking when it lands, while the arm arrives at full speed, as in a real strike (pelvis, chest,
arm, weapon); on the hit frame every part is exactly on its authored pose. 0 keeps the old even
lead, under which the hips at the hit were already 45 ms into the follow-through.

The report's `impact` has one entry per hit: `speed_mps`, how fast the striking end arrives, and `momentum`, that times the weapon's mass (a bare fist counts 1.5 kg). Anime timing is faster than life, so compare blows within one set of motions, for instance to scale hit-stop, shake and knockback between a combo's hits, not with measurements of real strikes. A finisher landing with less momentum than the light hit before it is worth a look.

The report's `chain` has one entry per hit: `peak_ms`, when the hips, chest, upper arm, forearm
and weapon turn fastest, in milliseconds from the hand's fastest moment (`fastest_ms` from the
hit); `trunk_share`, how much of the hand's speed into the hit the trunk carries (the three
sword mocap cuts 0.37 to 0.67, arms only 0, negative against the blow; under 0.1 is `arms_only`,
except in `[float]`, where the body turns back against its blow by design); `elbow_deg` and
`wrist_off_deg` at the hit; `front_weight_pct`, the weight on the front foot 0.2 s before the
hit and at it; and for swords `edge_deg`, the edge's angle off the travel as held and as it
would be with the wrist straight (a small second number means the arm and body aimed the edge).
When `trunk_share` falls outside 0.2 to 0.65 or the trunk peaks after the weapon, the
`whole_body` hint compiles copies of the motion with the pose before the hit turned 0.6 to 1.3
times as far, its hand wound up further, and (if reversed) the follow-through turned less, and
prints the values of one that lands in 0.25 to 0.45 with the hips leading and no new warning.
It never changes the hit pose and never offers less trunk turn unless the trunk turns the wrong
way. This takes about a second per hit.

For a warning that one key pose can cure (a popping or snapping limb, a raised elbow, a bent or
off-grip wrist, a blade held other than written, a blade or handle in the body, an edge that
trails, a joint past its limit) the report adds a `try` hint beside it: the change it tried on a
copy that cleared the warning and brought no new one, as a line to write (``write `right_elbow = [0.71, 0, -0.68]` in `[poses.handstand]` ``), and how
many warnings that leaves.
It turns the elbow hint or `blade` by 15 to 60 degrees or moves the hand 6 to 12 cm out or
forward, in the two key poses nearest the warning (never the first or last), smallest first,
and builds each copy as a build would, with its `after`, `then` and arc. Up to four warnings are
tried, for 3 s in all; on seeded faults in the shipped motions it found a change for three in
four, and every change it offered worked when written.

### The rest of the report

- `kind` and `profile` (in clip.json): the kind judged by and the resolved harness, every value
  with its `basis`.
- `grip` (swords): `blade_forearm_deg` and `wrist_deviation_deg`, the 5th, 50th and 95th
  percentiles over the clip of the angle between forearm and blade (0 in line) and the wrist's
  sideways bend (negative toward the little finger); `per_frame`, [angle, deviation, phase] for
  every frame, the phase an index into `guard, windup, swing, impact, follow`; `by_phase`, the
  same percentiles and a frame count per phase. `grip_off` judges each phase by the profile's
  `grip.<phase>` band. With `[weapon] reversed` the angle is to the handle end.
- `edge` (swords): on every cutting frame, the degrees between the edge and the way the tip
  travels, both measured square to the blade (0 the edge leads, 90 the flat, 180 the back).
  Cutting frames are those of `swing`, `impact` and `follow` where the tip, with the body's
  travel over the floor taken out, moves across the blade at 8 m/s or more: the wind-up and the
  slow return cut nothing, and a pull straight along the blade is not a cut. A fast recoil that
  sweeps sideways is judged. `per_frame` is [frame, degrees, phase]; `by_phase` gives per
  phase [frames, 5th, 50th and 95th percentile, largest]. The profile's `edge` holds the
  limits: `hit` for the hit frame (`flat_cut`, 20), `swing` before it (45) and `after` past it
  (60) for `edge_trails`, which fires on `edge_frames` (2) frames running over the limit or on
  any one frame over 90. Off for parries and thrusts. `tametsume look file.toml 12 13 14 --edge` draws the edge (yellow) and
  the travel (cyan) on those frames, from the game camera and down the blade.
  `grip_inverted` (swords) watches which side of the fist each end leaves, from the hand's
  own frame: the butt (the shorter end) under the little finger in an ordinary grip, by the
  thumb in a reversed one. It warns when the butt leaves by the thumb without `reversed` (the
  weapon held end for end, as `length` and `handle` swapped give it), under the little finger
  with `reversed`, or within 35 degrees of the forearm's line out past the knuckles (the handle
  sticking out ahead of the arm), for `grip_frames` frames in a row or at a hit.
- `swings` (swords, one per hit): `from_t` and `to_t`, the frames where the tip moves faster than
  30% of its peak; `tilt_deg`, the plane of the cut from level (0 level, 90 vertical);
  `off_plane`, how far the tip strays from it as a share of its radius; `contact_cm`, the striking
  part at the hit above (or below) the right shoulder; `span_deg` and `sweep_deg`, the largest
  angle between two blade directions in the window and the summed turn; `peak_tip_mps`;
  `rise_deg`, degrees the tip travels above level through the hit (`swing_scoop` past the
  profile's `scoop_deg`, a warning in `katana_cut`); `hand_cm`, the right hand at the hit above the
  upper chest.
- `tucked_frames`: frames with the weapon lying in the pocket between the arm and the trunk
  (`blade_tucked`).
- `blade_clearance_cm`: the nearest the blade comes to the head, trunk or legs;
  `handle_depth_cm`, the deepest the handle end goes into them past the clothes
  (`handle_in_body` over 3).
- `staging` (under `tsume`), `stance`, `weight_on_left_at_hit`, `swing_turn_deg`, `silhouette_m2`,
  `early_travel_cm`, `seam_cm`, `shots`, `load` and `impact` are described where their settings
  are, above and in AGENTS.md.
