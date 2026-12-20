# Tametsume

**Describe a move in words and numbers; get a game-ready anime action clip.** An AI agent
writes what the body does — how low it sinks, how far it leans and twists, which foot steps how
far, where the blow lands — and Tametsume works out every joint on the character it is fitted
to, gives it anime timing, checks it against measured human and professional motion, and says
what to change in a line the agent can write back. One round takes about a second, with no
editor, engine or GPU. Two sibling tools do the same for characters and for the parts they wear
and hold.

Point your agent at [AGENTS.md](AGENTS.md) and ask for the move you want.

*Tame* (溜め) and *tsume* (詰め) are the animator's words for holding the anticipation and
snapping through the spacing. [한국어 설명](README.ko.md)

![six motions written as text: a thrust, a launcher, a cartwheel, a back kick, a spin cut, a palm blast](docs/gallery.gif)

### A pose is a description

The drive of the thrust above, from `motions/anime/study/thrust.toml` (a few lines left out):

```toml
[poses.impact]
from = "stance"
crouch = 0.42                                # sink 42% of the leg
face = 16                                    # hips 16 degrees off square
lean = [50, -8]                              # trunk 50 forward, 8 to the left
twist = -10                                  # chest against the hips
step = { foot = "left", forward = 0.62 }     # the front foot drives 0.62 m in
reach = { hand = "right", toward = [0, 0.35, 1], extend = 1.0 }   # the sword arm goes long
left_fingers = "fist"
```

Aim a blow at someone with `target = [right, up, forward]` once and `at = "target"` on the hit;
the tool turns the blade and moves the hand or foot until it lands there. Where a number is
the clearer way to say it, write the number: `hips`, `chest_turn`, `right_hand` and the rest
still work, in the same pose.

### What comes back

Every build prints one JSON line of measurements and problems, and a contact sheet to look at.
A problem that one pose change can cure comes with that change already tried on a copy:

```
missed_target | the blow lands 42 cm short of `at` (still [0.10, -0.33, 0.23] to go) ...
try           | clears `missed_target` (tried on a copy: 0 warnings left of 1, nothing new):
                write `hips = [0.06, -0.1, 0.36]` and `left_foot = [-0.04, 0.1, 0.52]` in `[poses.impact]`
```

- **Anime timing.** Holds on the key poses and a burst across, limbs and blade drawn longer in
  the fast frames, squash at the hit, a body on springs that overshoots and settles, the spine's
  C and reverse C, smears, camera shake, flash and hit-stop data for the game.
- **Checks that fit the move.** A thrust, a parry and a cartwheel are judged by different
  limits, each with the measurement it rests on (kendo film, golf and baseball studies, CC0
  mocap). A dry run seeds known faults into good motions to prove the checks catch them.
- **For the game.** `clip.json` with hit times, cancels, stops and events; `.vrma` for VRM 1.0
  players; Godot 4 scripts that play, bake, shake and smear; an MCP server for agents without
  a shell.

## Try it

```
cargo run --release -- motions/katana/slash_a.toml
cargo run --release -- motions/katana/slash_a.toml motions/katana/slash_b.toml motions/katana/finisher.toml --video --combo
```

Each motion writes `<name>.clip.json` (for the game), `<name>.vrma` ([VRM Animation](https://vrm.dev/en/vrma/),
for VRM 1.0 players; body only, hit times and weapon stay in the clip) and `<name>.sheet.png`
(for review) to `out/`, and prints one JSON line of measurements and problems:

```
{"name":"katana_slash_a","hit_at":[0.31],"peak_tip_speed_mps":55.7,"blade_clearance_cm":14.0,"issues":[{"level":"hint","code":"small_silhouette","t":0.31,"message":"..."}, ...]}
```

Exit code 0: fine. 1: the weapon passes through the body. 2: bad input. `--video` needs ffmpeg.

![three-hit katana combo, from the second command](docs/combo.gif)

![contact sheet](docs/sheet.png)

The sheet draws a mannequin; `tametsume film my_move.toml --model character.glb` plays the motion on
the game's own character instead, rendered by Blender with its materials and the sword, from three
quarters and from the game camera (`out/<name>.film.png`). Judge how a pose reads there.

### As an MCP server

`tametsume mcp` speaks the Model Context Protocol on stdin and stdout, for agents without a
shell. Build once, then register the binary with your client, for example:

```
cargo build --release
claude mcp add tametsume -- /path/to/target/release/tametsume mcp
```

| tool | does |
|---|---|
| `guide` | the motion file format and what to change for each issue |
| `compile` | takes the motion's text or path; returns the report, the contact sheet and any `moments` large |
| `judge` | checks a finished `*.clip.json`, from this tool or another |

Relative paths are read from the directory the client starts the server in.

Motion capture in BVH is judged the same way: `tametsume capture.bvh` reads it onto this
skeleton (joints matched by name, each bone's turn found from where the joints are, resampled to
60 fps), writes `out/<name>.clip.json` and judges that. Pass `--kind` to judge it as a cut, a
punch or a kick.

Any finished clip or capture can be written back as a motion file to edit: `tametsume keys
capture.bvh` (or a `clip.json`) puts a key wherever the body strays more than 2 cm from a
straight path between keys (`--within cm`, or `--every frames`), so the keys land on the
extremes an animator would key, each pose spelled out in the fields an author writes. Mark the
hit, push a pose further, add `tsume`, and compile: the draft keeps the capture's timing and
weight shifts. `--strike right_hand --range a:b` does the first part for you: it finds the
fastest blow, keys it as the hit and holds the gathered pose before it, so the capture's blow
bursts out of a held pose. Compiled back unedited, hands and feet stay within a few centimetres. A clip that holds a weapon keeps it: `[weapon]` and each key's `blade`, `grip` and two-handed hold are written, with the height of the body it came from (`authored_hips`) so another `--skeleton` is fitted to it.

## The motion file

Positions are `[right, up, forward]` in metres from the character's point of view. A pose lists
only what differs from the pose named in `from`.

```toml
name = "katana_slash_a"
cancel = 0.48                     # the next combo attack may take over here

[poses.stance]
two_handed = true
right_hand = [0.08, 0.98, 0.29]
blade = [-0.1, 0.45, 1.0]

[poses.impact]
from = "stance"
hips = [-0.02, -0.17, 0.14]       # drop and drive forward
hips_turn = [-4, 10, 0]           # yaw, pitch, roll in degrees
right_hand = [0.02, 1.08, 0.48]
blade = [-0.15, 0.0, 1.0]

[[keys]]
t = 0.0
pose = "stance"

[[keys]]
t = 0.31
pose = "impact"
ease = "in"                       # arrive at full speed
hit = true
stop = 0.06                       # suggested hit-stop for the game

[[keys]]
t = 0.8
pose = "stance"
```

Keys: `ease` (`smooth`, `out`, `in`, `snap`, `linear`), `follow` (overshoot after arriving).
A strike is usually wind-up `out` → hold → impact `in` → follow-through `snap` → zanshin → recover.
A pose may describe what the body does instead of numbering every part: `crouch = 0.42` (a
share of the leg), `face = 16`, `lean = 50`, `twist = -10`, `stance = { width, depth, front }`,
`step = { foot = "left", forward = 0.62 }`, `weight_on = { foot = "right", share = 0.7 }`, `reach = { hand = "right", toward = "forward",
extend = 1.0 }`, `look = "forward_down"`. Directions take names (`right_elbow = "out_down"`),
and a motion aimed at someone writes `target = [right, up, forward]` once, then reaches, looks
and lands its hit `at = "target"`. The tool works out the hips, turns, feet and hands on the
body it fits to.
A hit key may say where the blow lands, `at = [right, up, forward]` in the world: the tool turns
the blade and moves the hand or foot so the tip, fist or foot arrives there. When it cannot,
`missed_target` comes with a `try` that steps the hips and front foot in far enough.
A warning that one key pose can cure comes with a `try` hint: the line to write (an elbow hint
or `blade` turned, a hand moved) that the tool already tried on a copy, which cleared it and
brought nothing new.
An arm let go is `hang = "left"`: it falls plumb from its shoulder, the elbow soft and the
fingers loose, as in a relaxed idle (`motions/anime/study/loose_idle.toml`).
A crouch under a leaning trunk sits back over the feet by itself, as a body keeps its balance,
so a deep gather reads as coiled rather than folding (`motions/hammer/jump_smash.toml`).
A weapon that floats by the hand (a spellbook, an orb) is `[weapon] floats`: the hand stays free
and clip.json gives the weapon's place per frame. Both empty hands take the same fields, a wrist
bend included (`left_wrist`, `right_wrist`), and the sheet marks each palm.
A hand or foot that holds a spot of the world while the body wheels over it is a `[[contacts]]`
entry (`part`, `at`, `from`, `to`): the tool keeps it there through any `spin`, `flip` or
`tumble`, so the keys only shape the body. The cartwheel is 13 keys and 6 contacts.
Every field, with its units and signs, is in [docs/motion-file.md](docs/motion-file.md).

### What the compiler adds

- Overlapping action: pelvis, chest, hands, weapon and head move in that order.
- Damped follow-through, and held poses that keep creeping (`drift`).
- Arms and legs solved from hand and foot targets; wrists follow the weapon.

### Joints and hands

Clips drive 52 joints: 22 for the body and 15 in each hand. You do not key them one by one.
Collarbones follow the arms, the twist climbs the spine, toes point once a foot leaves the
floor, and a hand is one word. The spine follows `chest_turn` evenly; give `waist_turn` as
well to bend the lower back differently, for an S curve:

```toml
left_fingers = "seal"                    # two fingers up
right_fingers = [0.4, 0.0, 1, 1, 1]      # or curl per finger, thumb first
```

Shapes: `relax`, `grip`, `trigger`, `open`, `spread`, `blade`, `fist`, `claw`, `point`, `seal`,
`victory`, `gun`, `thumbs_up`. By default the weapon hand grips and a free hand relaxes, and
fingers close one after another. The bottom row of the sheet shows both hands up close.
Hair and clothing are not keyed; leave them to the engine's spring bones.

### `[feel]`

| field | meaning | default |
|---|---|---|
| `weight` | 0 = anime, poses hit exactly · 1 = mass and inertia | 0 |
| `punch` | exaggerate wind-up and follow-through | 0 |
| `drift` | how far a held pose keeps creeping | 0.06 |
| `step_fps` | limited animation outside the strike (12 = on twos) | 0 (off) |

Override from the command line: `--set punch=0.2 --set step_fps=12`, or `--weight 0.5`.

### `[physics]`

`weight` only softens the timing. For mass, gravity and limited strength add
`[physics] strength = 1.0` and `[weapon] mass = 8`: the written poses become a goal the body can
fall short of, and the report says by how much (`load`, `too_heavy`).
[Details](docs/motion-file.md).

![the same finisher with a light sword, a heavy weapon, and a heavy weapon on a weaker body](docs/physics.gif)

### Weapons, bodies, combos

- `[weapon] kind` = `sword`, `dual`, `hammer`, `staff`, `pistol`, with `length`, `handle`,
  `tilt`, `lean` and `gap`. Match them to your game's attachment. `lean` tips the weapon
  toward the fingertips, as a haft lying across a palm does (the katana examples use 15).
- A sword's edge faces the knuckles. Through each hit the wrist turns over so the edge leads,
  and `flat_cut` reports a swing where no wrist can manage it.
- Hands never leave a human range. If no arm can hold the `blade` you wrote, the weapon is
  turned as far as it must be and the report says so, with the direction it used.
- One file fits characters of any size: positions are scaled to the target skeleton.
  `--skeleton model.vrm` reads a VRM 0.x or 1.0 file (or a VRoid `.glb`) directly, and
  `--weapon her.weapon.toml` (written by `assemble`) takes the length and handle of the weapon
  she really holds. `--check` writes only the report and the clip, for searching over variants.
  `--brief` prints what an agent needs each round (errors and warnings in full, hints by code,
  the files; the whole report goes to `<name>.report.json`), about a seventh of the full report
  on a clean motion, and is what MCP `compile` returns by default. `--fix` writes each fix the
  tool tested on a copy into the motion file, one line at a time, and compiles again (at most 4).
  Clips are written facing -Z, as VRM 0.x does; the Godot scripts turn them for a model that
  faces +Z.
- `after = "slash_a.toml"` starts from that attack's pose at its `cancel` time.
- `spin` turns the whole character, feet and weapons included.
- `[feel] slack` lets the arms go loose where the motion means nothing (between blows, before
  the handover): a held weapon's hands sink and its point drops.
- `[feel] stretch` draws a fast arm, or with both hands on the haft the blade, longer on the
  frames it crosses, as anime smears do. The checks judge the body unstretched; clip.json
  (`lengths`, `blade_lengths`), the .vrma and the Godot player carry the stretch.
- `[feel] squash` draws the trunk shorter and the knees deeper on each blow and landing, then
  springs back past length; `[track] bounce` damps the body's springs less so it swings past
  each stop and back. Both are drawn over the checked body.
- `[feel] arc` bends the spine's C and reverse C further, as far as the checks allow.
- clip.json `accents` gives each hit, and each landing, a camera shake, an impact flash and the velocity hair and
  cloth are thrown with after the hit-stop; `godot/tametsume_clip.gd` plays them from the time
  the game has played, hit-stops included: `clip_time(played)` for the pose, `shake(played)`,
  `flash(played)`.

### Warnings that fit the move

A warning on a motion that is right for what it is meant to be is a bug in the tool. So every
check's limit depends on the kind of motion: write `kind = "parry"` (or `katana_cut`,
`finisher`, `iai_draw`, `spin`, `dance`, `idle`, ... 18 in all) under `name`, or pass
`--kind`. Each kind is a file in [crates/tametsume/profiles](crates/tametsume/profiles) whose
every limit says what it rests on (kendo and iaido grip studies, joint ranges, measured clips).
Wrist limits differ by phase of the swing: wind-up, swing, impact, follow-through and guard.
`--profile my_game.toml` overrides any of it, and `clip.json` records the profile that judged it.

### Edge, grip and weight

A sword's edge is judged on every cutting frame, not only at the hit: `edge_trails` fires when
the flat or the back leads through the swing or the follow-through, and says why (a follow pose
that sends the blade back the way it came, or a burst that starts before the blade has turned).
`grip_inverted` catches a weapon held end for end; `[weapon] reversed = true` is a real reverse
grip, and the `carry` kind judges a sword carried at a run. `[feel] cartoon = 1` pushes every change of pose further from the frames alone (the cartoon animation filter: a wind-back before each move, an overshoot after), so keys copied every frame get it too; it backs off where the body cannot follow. `[feel] track = 1` passes the
compiled motion through a light physical body: the trunk lags and settles after a blow and the
knees give under it, while the hands, the blade and every hit frame stay exactly as written.

### Dry runs: does the agent notice?

`tametsume dryrun <motion.toml | dir>` plants known defects (a cranked wrist, a blade through
the body, a sliding foot, a popping elbow, ...) into good motions and reports which checks
catch each one, so a check that misses a defect, or fires on a good clip, shows up before an
agent relies on it. Clips with a known, not yet fixed defect are listed with the reason, and a
fix that clears one is noticed.

The sheet is drawn for an agent to read: her left and right sides and facing are marked in
every view, and the bottom row shows each hand from one fixed camera, with the handle, and
both hands together with the gap between them when the weapon is held in two.

## Characters and parts

Both tools follow the same loop as motions: a TOML file in, a VRM and a sheet out, a JSON
report of what is wrong, and an MCP server (`mcp`) for agents.

- **`tametsume-character`** builds an adult anime character from measured drawing
  proportions (every key with its range: [PARAMETERS.md](crates/tametsume-character/PARAMETERS.md)),
  or starts from an existing VRoid model (`[base]`) and changes it: recolour hair, skin, eyes
  and each piece of clothing (trims kept), legwear, hair tips, and the drawn face (lash weight,
  iris ring, highlights, brows, mouth, nose). `--flat` shows the colours without lighting
  and a map of which material is where.
- **`tametsume-parts`** makes hair, clothing, shoes, accessories and weapons from named,
  ranged values, fitted to the body that wears them, and `assemble` dresses a character with
  them, checks the dressed character as a whole, and writes one VRM. [CONTRACT.md](crates/tametsume-parts/CONTRACT.md) says what
  every part harness must have. Its native output is a `.glb` with helper bones beyond the
  humanoid ones (the deltoids keep a raised shoulder full, the shoulder
  blades slide with the arm, and roll bones spread a twisted arm's skin along it) and each `--clip` baked into it as a
  glTF animation of every bone; the `.vrm` beside it is the same model for VRM tools, without
  the helpers. The hair keeps its spring chains as the model's own spring bones, and the
  checks and the film swing them as the hair part's simulation does; a coat's tails or a skirt hang the same way
  from the hips on the clothing part's hem chains. `assemble ... --clip move.clip.json --video` also plays the
  clip on the dressed character as an mp4 (compile the clip with `--skeleton` set to the
  character's VRM first).
  Bangs may come down over the eyes as anime games draw them: `[eyes] over_hair = 0.05` in the
  head file adds the eyes and brows again as a surface drawn over hair up to 5 cm in front of
  them (the material's `extras.over_hair` and `render_queue` tell a game to do the same), and
  `bangs.over_eyes = true` in the hair file lets `eyes_covered` warn only past 60%.
  `tametsume-parts hair.toml --settle` treats the file as what the hair should be: the values
  its warnings name are moved inside their ranges, as little as clears them (a step past, then
  back toward what was written), and the report's `settled` lists each value moved, the codes
  before and after, and the table to `write` back (hair so far).
  `body` names a preset, or says what the body is on top of one:
  `body = { base = "standard", legs = 0.54 }` puts the crotch at that share of the height
  (0.42 to 0.6) and the tool works out the rest (the trunk's loops, the hip and knee joints
  of the skeleton), keeping the neck, head and height. The report's `rest.crotch_over_height`
  measures where the legs begin as the trunk carries the skin, not where touching thighs
  part.
- **How the clothes fit, frame by frame.** `assemble --check model.glb --clip a.clip.json
  --out dir` poses any VRM 0.x model (a VRoid export included: each material of its merged
  body is judged as its own mesh) by each clip and judges its garments: where the skin, or a
  garment worn under another, shows through (`cloth_through`), and where a hand goes into a
  garment, finger by finger (`hand_in_cloth`). Each comes with its frames, depth, the frames
  before and after, and `dir/<model>.fit.png`, the frame from four sides with the place marked.
  The report's `fit` also gives the least room between each layer and the one over it, at rest
  and posed, and the garment's width and depth over the trunk. Garments are ranked from the
  skin out by their names, and where two lie the other way round at rest (a shirt tucked into
  the trousers) by how they were made; `--fit fit.toml` gives the order (`layers = ["SKIN", "Tops",
  "Bottoms"]` for a tucked shirt) and contacts that are meant (`[[allow]] part = "Bottoms"
  with = "left_hand" frames = [100, 140] why = "hand in the pocket"`).

```
cargo run --release -p tametsume-character -- crates/tametsume-character/characters/aoi.toml
cargo run --release -p tametsume-parts -- assemble crates/tametsume-parts/examples/assemble/kaede_standard.toml
```

## Playing a clip in Godot 4

Copy the scripts in `godot/` into your project. Bones may be named as VRoid names them
(`J_Bip_*`) or as Godot's `SkeletonProfileHumanoid` does, which is what a retargeted import
gives. Rest axes, facing and `motion_scale` are read from the skeleton. Baked animations carry
`hit_1`, `hit_2`, ... and `cancel` markers. Tested in Godot 4.7 on a VRoid model and on a copy
of it with humanoid names, random rest axes and +Z facing; not yet with the godot-vrm add-on.

Expressions written in `[[face]]` drive blend shapes (VRM preset names are mapped to VRoid's).
A VRoid file imported without an add-on loses the shape names; call
`TametsumeClip.name_shapes($Model/Skeleton3D, "res://model.vrm")` once before playing or baking.

```gdscript
var clip := TametsumeClip.load_file("res://katana_slash_a.clip.json")
clip.apply($Model/Skeleton3D, time)                           # drive the skeleton directly
var anim := TametsumeBake.bake($Model/Skeleton3D, clip)       # or bake a Godot Animation
```

The weapon is attached by your game; secondary motion such as hair and cloth is best left to
`SpringBoneSimulator3D`, timed to the hits by `godot/tametsume_springs.gd`: it holds the spring
bones where each hit-stop caught them and throws them on after it with
`clip.secondary_push(played)`. (Switching a simulator off for the stop is not enough: its bones
drop back to their unsimulated pose.)

```gdscript
var springs := TametsumeSprings.new($Model/Skeleton3D, {"hair": $HairSprings, "cloth": $SkirtSprings})
func _process(delta):
    played += delta
    clip.apply($Model/Skeleton3D, clip.clip_time(played))     # held on each hit for its stop
    springs.update(clip, played)
```

The native `.glb` from `tametsume-parts assemble` carries every clip baked at 60 fps. Godot
imports a glTF's animations at 30 fps by default, which drops every other frame: an anime burst
written to cross in two frames is smeared over four and planted feet slide. Set the file's
`animation/fps` to 60 in the Import dock, or for every model in `project.godot`:

```
[importer_defaults]

scene={
"animation/fps": 60
}
```

### What a report did not judge, and the clip played as the game plays it

Every report has `coverage`: the checks switched off, by the kind or the motion's own `[checks]`,
with the reason written in `[checks.basis]`; the checks run over only part of the clip; and what
judging one clip never sees (transitions, a loop over part of it, export and import, the skinned
surfaces). `tametsume play idle.toml --loop 0.3:0.75 --for 2.4` plays a clip as the game will: the
part of the take it has (`--range`), the part it loops, for as long as the state lasts, at its
rate (`--rate`), with or without the pelvis's travel (`--in-place`), and warns `play_seam` at a
jump back that moves a part more than its own steps do, drawing the ticks either side.
`tametsume compare source.clip.json record.clip.json` puts the source and what the game played
on one clock and traces the head, hands and feet round the pelvis (`trace`): `path_reversed`
where one moves the opposite way, `path_off` where it leaves the path.

### The game's see-through pass

`godot/tametsume_xray.gd` takes, at one tick from the game's own camera, the frame with the
see-through pass on and off and an ID picture of the character's parts in flat colours, without a
wall and with walls at several distances. `tametsume xray probe.json` judges the pass by its own
pixels, not its colour: `xray_without_wall`, `xray_gap`, `xray_excess`, and `xray_probe_failed`
when a wall shot shows no pass at all, with `<probe>.xray.png` (green: drawn on a part, red: a
part left undrawn behind the wall, magenta: drawn on nothing).

### The face as the game draws it

`godot/tametsume_face.gd` renders each expression from angles fixed to the head bone, with and
without the hair, beside an ID picture of the face's parts by material; `tametsume face
face.json` overlays the parts on the frame and warns `eye_open_when_closed`, `teeth_leak`,
`face_hole` and hints `brow_broken`, with each part's brightest patch and, from the side, the
profile's landmarks for comparing with the art.

### Judging what the game showed

A single clip passing its checks says nothing of how the game plays it: cut in by input,
cross-faded, layered, sped up, carried by the character node, re-imported. `godot/tametsume_record.gd`
records the pose on screen every tick, after every blend, spring and IK, with the clips asked for
and drawn, the node's place and turn, game events and the lowest point of each skinned shoe, as
a clip.json with a `record` table. `tametsume record.clip.json` judges it with every check, on
the skeleton it was taken on and where the game moved it, and adds `name_clash` (one clip name
played from two files), `sole_in_floor` and `sole_slide` (the shoe as the game skinned it), what
was on screen at each warning (`record.at_issues`: clip and time, how long after the clip before
it, what was asked that tick and not drawn) and what the record could not judge (`unchecked`).
A record names no weapon unless the game sets `rec.weapon`. Given the held prop (`rec.prop(node)`, its axis measured from
its own meshes) and what each hand is meant to do (`rec.hold("left", 0.08)`, `rec.release("left")`),
it follows each hand against the prop as drawn, tick by tick (`record.hands`: free, approach,
hold, off, touch, with the distance), and adds `hand_off_prop` (a hand meant to hold left the
haft), `late_regrip` (it came back later than allowed) and the hint `open_grip` (on the haft
with the fingers open). Without a `hold`, the distances are reported and nothing is judged. Anything
else the player sees move, an effect, a shield, a spellbook (`rec.node("shield", node)`), and the
face's blend shapes (`rec.face(mesh)`) are recorded too: `record.nodes` and `record.face` give
each one's largest change in one tick, and each entry of `record.at_issues` where they were
(from the pelvis) and which expression was on, so a warning can be read against the whole picture. The ground under her per tick (`rec.ground`) puts a kerb or a step under the
feet's checks; `record.contacts` gives each foot's every stretch of support (ticks, lowest-point
changes heel to ball, how far one point slid, toe travel, body move and turn, pivot), and every
`sole_slide` stretch is its own warning. `out/<clip>.timeline.png` lays the record on one clock: inputs, drawn clips, every event, still stretches inside and outside a stop, and pelvis, chest, head and hand speeds with their peaks (`record.timeline`). Afterimages named with `rec.ghost` are laid against the body at the clip moment each shows (`record.ghosts`: delay, hand and prop distance; hint `ghost_off`). A blink or a dash through a foe is `event("teleport")` in its tick: everything recorded after it is laid back onto the stretch before it, so the jump is not taken for a slide or a swing, and `record.teleports` lists each (an unmarked jump over a metre is the hint `teleport_unmarked`). With the player's camera (`rec.camera`), `record.camera` gives the share of
her joints in the picture each tick, the camera's cuts and the body's jumps: `off_camera` when it
loses her, `prop_left_behind` when she is put somewhere and a named thing is not. Hair strands named with `rec.strand` are recorded after the springs and followed in the
head's frame against their own shape at rest: `strand_fold` (a tip bent over that was not at
rest), `strand_stretch`, the hint `strands_swap` (neighbours crossed over), the strands checked
and the bones missing, and `<clip>.strands.png`, the strands tick by tick round the worst moment.

```gdscript
var rec := TametsumeRecord.new($Model/Skeleton3D, self)
rec.watch($Model/AnimationPlayer)            # or rec.layer(...) for what an AnimationTree draws
rec.prop($Model/Skeleton3D/RightHand/Sword)  # the prop the hands hold
rec.node("shield", $IceShield)               # effects and other things that move
rec.face($Model/Face)                        # the face's blend shapes
func _physics_process(delta):                # at 60 Hz, after the animation, IK and springs
    rec.request("combo_1")                   # every animation asked for, in order
    rec.event("hit")                         # hit, stop, air, land, release, ...
    rec.hold("left", 0.08)                   # the left hand is to be on the haft within 0.08 s
    rec.release("left")                      # and lets go on purpose
    rec.capture(game_time)
rec.save("user://combo.record.clip.json")
```

The smears clip.json lists are drawn by `godot/tametsume_smear.gd`: the blade's sweep as a
sheet from part way up the blade to the tip, fading over two frames and held through a
hit-stop, and for an unarmed blow the shin or forearm that lands it, swept from the knee or elbow.

```gdscript
var smear := TametsumeSmear.new($Model/Skeleton3D)
$Model.add_child(smear)
# each frame, after clip.apply:
smear.update(clip, clip.clip_time(played))
```

## Status

Early. Attacks, guards, aerials, floating fighters and expressions (`[[face]]`) work, with smear
data for the game to draw; locomotion does not exist yet. Characters and parts are newer and
rougher than motions. See the [roadmap](ROADMAP.md). MIT licensed.
