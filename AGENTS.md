# Making motion assets with Tametsume

This is the working guide for a coding agent asked to make a motion. The loop is: write a TOML
file, compile it, read the JSON report, look at the sheet, edit, repeat. One round takes
about a second.

```
cargo run --release -- my_move.toml --skeleton character.vrm
```

Two options save rounds and reading. `--brief` prints errors and warnings in full, hints by
code only, a few numbers and the files; the whole report is always written to
`out/<name>.report.json` (over MCP, `compile` returns the brief by default and `full = true` the
whole). `--fix` writes each fix the tool has tested on a copy (the `try` lines, `report.fixes`)
into the motion file and compiles again, at most 4 times, changing only those lines; `applied`
says what it wrote. Look at the sheet after: a fix clears a number, not necessarily the picture.

`out/<name>.sheet.png` shows every key and the moments between, from four views, with the hit
marked. Open it and look; the numbers do not tell you whether a pose reads well. In each view the
yellow floor arrow is the way she faces; the orange `R` is her right side and the blue `L` her left.
The bottom row shows her hands from one fixed camera, with the handle when a hand is near it. A
red `OFF` there means the second hand has left the haft; in a two-handed hold the left cell shows
both hands on the handle, wrist to wrist along it in cm (`GAP`; about 10 is a fist apart). That cell is seen from the side its `FROM` caption names, which
can change between columns.

`out/<name>.review.png` puts each blow's gathered pose above its hit, from the game camera and
from three-quarter, and the report's `review` (in `--brief` too) asks four questions of each: is
the hit a different, larger shape than the gather; does the trunk lean in and sink; does the
weapon cross the screen clear of the body; do the legs read apart. Each comes with the number
that measures the same thing. Look and answer them in a word before the next edit; where the
answer is no, push that key pose. An answer that disagrees with its number is worth a second
look at both.

The sheet shows a mannequin. A pose that fills the mannequin's frame can still read small on the
character, so before calling a motion done, play it on the game's own model:
`tametsume film my_move.toml --model character.glb` (or a clip.json) renders it with the model's
materials in Blender (set `TAMETSUME_BLENDER` or pass `--blender`), from three quarters and from the
game camera, every 3rd frame and each hit, as `out/<name>.film.png`. The model is a `.glb` whose
bones carry the VRM names (`J_Bip_*`) and are unturned at rest, as a VRoid export is; the sword is
drawn from the clip's own record of where it points.

## Before writing anything

Collect these from the target game. Guessing them is the main source of rework.

1. **Skeleton**: pass the character's `.vrm` or `.glb` file to `--skeleton`.
2. **Weapon**: grip-to-tip `length`, grip-to-butt `handle`, and how it is mounted (`tilt`, `lean`).
3. **The idle pose** the game returns to. Make it the first and last key, or the clip will pop;
   name the idle's file in `then` and `end_gap` checks it.
4. **Timing** the game expects: when the blow lands and when the next input is accepted. Put the
   hit key on the former and `cancel` on the latter.

## Writing an attack

Describe the pose before you number it: `crouch` (share of the leg), `face` and `twist`
(degrees), `lean`, `stance` and `step` (metres between and by the feet), `reach` (a hand sent
along a direction for a share of the arm) say what the body does, and the tool works out where
each part goes on the body it is fitted to (docs/motion-file.md, "Describing a pose"). Name
directions instead of writing vectors (`right_elbow = "out_down"`, `look = "forward_down"`), and
when the move is aimed at someone write `target = [right, up, forward]` once at the top and
`reach`, `look` and the hit's `at` at `"target"`. Fall back
to `hips`, `hips_turn`, `right_hand` and the rest where a description does not say enough.

Order of keys: idle → wind-up (`out`) → hold → impact (`in`, `hit = true`) → follow-through
(`snap`, `follow`) → zanshin → idle (`out`). Name the hold with the same pose as the wind-up so
it keeps creeping (`drift`).

- Feet roll as real ones do: raise a heel with a positive `foot_turn` pitch and the ball stays
  planted while the ankle travels over it; a negative pitch rolls on the heel. A back leg too
  short to stay flat lifts its own heel. `weight_on_left_at_hit` says which leg carries the
  blow: a cut that steps in should have most of it on the front foot.
- Compared with idle, acting poses sit lower, step wider and lean more. Otherwise the move
  reads weightless however fast it is (the `stiff_hit` hint).
- Twist the chest against the hips in the wind-up and let it pass through in the follow-through.
  The report's `swing_turn_deg` is [chest, hips] over the whole cut, wind-up to finish; the three
  CC0 mocap cuts turn [180, 131], [178, 133] and [179, 144]. (Golf measures only the backswing:
  torso 99, pelvis 46.) A cut that turns half that tends to read as arms only.
- Write the trunk into the keys and leave the timing to the tool: around each hit the hips start
  first and brake into the blow, the chest follows and the arm arrives fastest (`[feel] chain`).
  The report's `chain` says whether it worked: `peak_ms` should run from negative (hips) to about
  0 (weapon), `trunk_share` near 0.2 to 0.7 (the mocap cuts 0.37 to 0.67; no published sword
  figure exists). Baseball swings peak the pelvis 70 to 90 ms before contact, the trunk 57 to 65,
  the bat 10 to 15. A share over 1 means the trunk turns far more than the
  hand travels: the arm is being carried, not swinging.
- The hit is the picture the game freezes on: the blade should already be at the target there,
  arm long. When the game knows where the target stands, write it on the hit key as `at`
  (`[right, up, forward]` in the world): the tool turns the blade and moves the hand, fist or
  foot so the blow lands there; write the rest of the pose (the lean, the step) for that reach. Check that frame on the sheet. If `blade_adjusted` names the hit, the hand is too
  high or too close for that blade; lower it or reach further.
- Two hands on the haft cannot drop the point below the forearms: in a downward two-handed cut,
  write the hit with the hands at chest to navel height, in front of the body's middle, and
  `blade` forward and at most a little below level (along the forearms or above them). A blade
  written pointing at the floor from hands at the waist is turned back up (`blade_adjusted`) or
  breaks the second hand's grip (`left_hand_adjusted`); cut lower by bending the knees and the
  trunk, not the wrists.
- For anime action set `[feel] tsume = 1`: the body lingers on each key pose and crosses in a few frames, and the game draws the crossing from clip.json `smears`. That spacing only pays off with strong key poses: a pose that does not read held still will not read faster. The report's `staging` gives, for each hit, the frames held still before the burst (`held_frames`, `no_tame` under 3), how far the trunk leans gathered and at the hit (`lean_deg`, `upright_trunk` under 20), how far the spine itself curves (`bend_deg`, `stiff_spine` under 30) and whether that curve reverses into the blow (`bend_flips`) and how far the limbs spread from the pelvis (`extent_m`). A raised overhead wind-up is as open as the hit; the spread is for comparing, not a target. It also gives the line of action through the legs (`line_deg`, how far head, pelvis and the far foot bend off one line: a lunge pitched along its back leg is 10 to 30 at the hit), the shoulder line against the hip line (`contrapposto_deg`, `[twist, tilt]`) and how far the pelvis sits below standing as a share of the leg (`hip_drop`: a real fencing lunge drops about 0.15; grounded anime hits here drop 0.25 to 0.5). These three are for comparing with the motion you replace; nothing is judged on them.
- After the hit the blade carries on along the cut, edge first, and slows there; it turns back
  toward guard only once the tip moves under 8 m/s. A follow or zanshin pose that points the
  blade back where it came from makes it rebound off the hit with the back leading
  (`edge_trails`). Under `tsume` every change of pose is a burst, the settle into the handover
  too: ease that key `linear` and give it at least 0.1 s, or it whips the blade round. A cut
  that is named rising has to rise: the tip goes up through the contact, not across.
- Heavier blows hold longer: `stop` about 0.13 light, 0.2 heavy, 0.27 finisher, the 8, 12 and
  16 frames at 60 fps that fighting games freeze for by strength (measured ranges: light 0.08 to
  0.15, heavy 0.15 to 0.22, finisher 0.25 to 0.5; a parry on success 0.15 to 0.25). `stop` does not lengthen the
  clip: it goes to clip.json `stops` for the game to freeze on at run time. Do not also bake
  hit-stop into the poses.
- An idle or hover is a `loop = true` motion: start and end on one pose, two to four seconds,
  a slow shift of the hips against the chest. Breath is added for you; a pose keyed once each
  way is enough. A standing idle shifts its weight, it does not step: keep the feet where they
  are and write `weight_on = { foot = "right", share = 0.68 }` on one key and the other foot on
  the next, so the pelvis rocks over each foot and tilts (`motions/anime/attack/idle.toml`).
  A foot lifted and set down again reads as fidgeting. A relaxed idle sinks most of the weight
  on one leg (`share` 0.85 to 0.95), lets the free arm hang (`hang = "left"`) and tips the head;
  a body evenly on both feet with its arms held reads as a mannequin waiting
  (`motions/anime/study/loose_idle.toml`).
- A guard reaches its pose in about 0.08 s and then barely moves. If the hands start far from it
  and `hand_jump` fires, ease with `out` or take a few frames more rather than `snap`.
- A parry is a short strike that knocks the blow aside, not a held guard: set `windup = false`, put the
  hit within the first 0.1 s and check `early_travel_cm` (a parry that has not moved has met nothing).
- A parry that takes the blow and throws it back says so on its keys: after the hit key (the
  contact) mark where the body is pressed furthest `brace = "compress"`, where it drives out
  `brace = "rebound"` and where it is back on guard `brace = "recover"`
  (`motions/anime/study/parry_rebound.toml`). The contact may then give way and turn the trunk
  against the blow; the rebound is judged as the blow instead (`arms_only`, `trunk_against`,
  `chain_reversed` prefixed "the rebound", `no_rebound` when it never comes), and the report's
  `brace` gives each stretch's pelvis, chest and hand travel and the trunk's share. A plain
  parry or a quick beat needs none of this.
- A pose a game frame must land on (an aim, a contact) gets `hold` on its key. A throw marks the
  frame the hands let go with `release = true`; clip.json's `events` then say where the hands are and
  how fast they move, for the game to launch from.
- Combos: the next attack uses `after`; its wind-up should start where the last one ended.
- Spins use `spin`, counting past 360, about the pelvis. Lift the feet while turning, or pivot on one: a foot written on the same spot of the floor at two keys (its local position turned back by the spin) stays there between them; any other foot left on the floor is dragged round and reported as `foot_slide`. Moving the hips during a spin moves that spot too. Keep the final value (`flip = 360`) on every later pose, or the body turns back (`turn_unwinds`).
- Flips use `flip` (head over heels, negative for a back flip) and cartwheels `tumble`, both
  about the pelvis and counting past 360. Tuck the feet toward the hips while upside down and
  key `air = true` from take-off to landing; the pelvis stays put and the game carries the body.
  A hand or foot that carries the body on the floor (a cartwheel, a vault, a handspring) is a
  `[[contacts]]` entry: which part, which spot of the world, from when to when. The tool turns
  the spot back by the body's turn on every frame; the keys shape only the body. Give the free
  hand an open shape and it lies flat (`motions/anime/air/cartwheel.toml`, docs/motion-file.md).
- A character that hovers or floats the whole motion gets `[float]` (docs/motion-file.md): no floor, hanging legs that trail the pelvis, and a body that turns back against its own blows. Write the legs only where they act (a kick, a tuck); the hang is supplied. Exaggerate the reaction for anime: a big swing should fold the whole body round it.
- A jump that reads as powerful gathers and then drives (`motions/hammer/jump_smash.toml`). The
  gather is deep and sat back: `crouch` 0.35 to 0.4 with `lean` 35 to 45, which carries the
  pelvis behind the feet; a deep `crouch` under an upright trunk pushes the knees out past the
  toes and reads as the legs giving way. Hold it a few frames, then key a push-off before the
  tuck: `crouch = 0`, the trunk upright, both heels up (`foot_turn` pitch about 45), the hands
  driving up. Legs that go from bent straight to tucked never push, and the jump floats.
- Off the ground (jumps, dives) set `air = true` on those poses. The game moves the body, so keep
  the hips at standing height and tuck or trail the feet; the floor checks and foot planting are
  off there. Drop it again on the landing pose.
- When replacing a clip, compare `stance` (feet and knee spread on the first frame and at each
  hit) with what you replace: it says in numbers whether the new one stands wider.
- Judge from the game's camera, not eye level (top row of the sheet). The row above the hands is
  the same camera at the size a game draws the character, about 50 pixels tall: what does not
  read there does not read in play. From above and far
  away only the outline reads: at the hit and follow-through keep the weapon arm long and the
  blade across the screen, and the legs apart. Two hands bunched at the chest look small however
  well timed. `silhouette_m2` measures this; compare it with the motion you are replacing.
- A thrust has no swing: pull the hand straight back along the line it will travel, keep `blade`
  on that line through wind-up and hit, and drive with the hips and the front foot. A hand that
  moves across the blade turns the stab into a slap (`flat_cut`).
- The free arm balances the swing; it is not a second thing to look at. Flung straight out or
  up for a bigger outline, it reads as a pose, not a blow.
- Give the free hand a shape that says something (`left_fingers`: `claw` gathering power,
  `spread` releasing it, `seal` along a blade, `fist` tucked back). A relaxed hand in a big
  pose looks unfinished. Check the close-up row at the bottom of the sheet.
- A hammer, axe or staff held in both hands lies diagonally across the palms, as a real haft
  does: write `[weapon] lean` about 30 (and mount it in the game the same way). Held square
  across the fist, the wrists cannot keep the haft in the body's middle through an overhead
  smash, and it is tipped aside (`blade_adjusted`); the report's `try` offers the lean.
- A long weapon has two ends: the butt points opposite the head. Check where it goes.
- A blade carried trailing along the forearm (sakate) is `[weapon] reversed = true`, not `length`
  and `handle` swapped: swapped, the report takes the handle for the blade and `grip_inverted`
  fires. An ordinary fist sends the blade out by the thumb and the butt under the little finger.
- A weapon that floats by the hand (a spellbook, an orb) is not held: `[weapon] kind = "empty"`
  with `floats = { at = [...] }`, so the right hand stays free to open and turn its palm out
  (`right_fingers`, `right_wrist`). A held kind curls the fingers round a handle that is not
  there. The sheet's close-up draws a dark mark on each palm: check which way it faces.
- A walk, run or dash holding a sword is `kind = "carry"`. Arm and sword in one straight line
  cannot be held: carried, the arm hangs about 20 degrees off the body and the sword about 40.
  Below 15 degrees between forearm and blade `grip_off` fires. A carry may write `grip = 20`;
  at `lean` 15 the wrist stops near 30, which from the side reads as about 20
  (`motions/anime/move/run_carry_20.toml`).

## Say what the motion is: `kind`

Every motion file names its kind right under `name`, and is judged by that kind's profile
(`crates/tametsume/profiles/<kind>.toml`): which checks apply and with what limits. A warning on
a motion that does what its kind is for is a fault of the tool, so pick the kind honestly and do
not switch kinds to silence a warning.

| kind | for | differs from a plain cut |
|---|---|---|
| `katana_cut` | a sword cut: wind-up, one blow, follow-through | the reference kind; hip spread to 75 for a deep lunge |
| `finisher` | the last, heaviest blow of a combo | the gathered hold before it is 10 frames (`no_tame`) |
| `iai_draw`, `sheathe` | a cut drawn from the scabbard, the blade put back | key `tuck_ok = true` where the blade is in the scabbard |
| `parry` | a short beat that knocks a blow aside | `flat_cut`, `edge_trails` and `swing_scoop` off; the hit must land by 0.17 s (`late_hit`) |
| `launcher_rise` | a cut that rises through the foe, any rising cut | `swing_scoop` off; 8-frame tame; under `track` the knees do not sink |
| `thrust` | a straight stab | `swing_scoop` off |
| `spin`, `aerial` | a cut carried round by a turn, an attack in the air | aerial: a tucked hip to 150, and under `track` the knees do not sink |
| `kick`, `punch` | blows with a foot or a fist | kick: a straight-leg hip to 150 |
| `acrobatics` | jumps, flips, cartwheels, rolls | a tucked hip to 150 |
| `guard`, `hit_react`, `dash` | guarding, being hit, travelling | the general harness |
| `idle` | the loop the game returns to | `loop_length` hint outside 1.5 to 8 s |
| `dance` | wide, high legs on purpose | hip to 180, spread to 80 |
| `hammer_smash` | a heavy hammer | the general harness; the sword grip bands do not apply |
| `playback` | a game's record of what it showed (`godot/tametsume_record.gd`) | the general harness, plus the record's own checks |

`tametsume my.toml --kind parry` judges as another kind for a look, and `--profile file.toml`
lays a profile file over the kind (its `base = "..."` names the kind it starts from). A motion
that does one thing its kind does not, on purpose, says so in its own `[checks]` table with a
comment saying why: `off = ["foot_slide"]`, `on = [...]`, or any profile value such as
`[checks.grip.impact]`. clip.json records `kind`, `checks` and the resolved `profile`, so
`tametsume clip.json` judges a finished clip the same way.

A new kind is a new file in `profiles/` and a line in `profile::KINDS`. Change only what that
kind does differently, and write in `[basis]`, for every value you set, what it rests on: a
measurement with its source (the research notes in `research_notes/warning thresholds/`), or
reference clips of that kind (`[ref]`). Never set a value to silence one clip: when a clip warns
under its kind, look at the frames (`tametsume look`) and decide whether the clip or the limit is
wrong.

## How a katana is held and swung

Measured on three CC0 one-handed mocap cuts (`ual:sword_a/b/c`; `tametsume compare
mine.clip.json ual:sword_b`) and on kendo film (UEDA92, n=10):

- The grip changes with the phase of the cut, and `grip_off` judges each phase by its own band
  (the report's `grip.by_phase`; `look` captions each frame with its phase). `guard` before and
  after; `windup`, the top and a held gather, where the wrist cocks toward the thumb (golf pros
  24 ± 13 degrees); `swing`, racing into the blow, where it rolls through. In the held phases (guard, wind-up,
  follow-through) a wrist cocked more than 33 degrees toward the thumb tips the blade down behind
  the head or the hip: `grip_off`; `impact`, the hit and
  the two frames after, where the blade leaves the fist 20 to 70 degrees off the forearm (kendo
  30 to 50) and the wrist turns toward the little finger (golf 24 ± 9); `follow`, the follow-through
  and zanshin. The bands and what each rests on are in `profiles/default.toml`.
- The blade and handle stay outside the body line: never along the flank or under the arm
  (`blade_tucked`).
- The tip crosses the contact in one plane, between 31 degrees down and 33 up (`swings`,
  `swing_scoop`); a kendo strike lands with the tip still falling.
- Pelvis 28 to 39 cm below standing, feet 0.8 to 1.0 m apart at the widest.
- Chest yaw range 225 to 250 degrees over a cut, chest-against-hips twist peaking at 60 to 77.
- Blade span 155 to 175 degrees through the hit, in 0.1 to 0.17 s, tip 60 to 83 m/s (real kendo
  strikes reach 20 to 30 m/s; the mocap is game motion). Put the keys inside the swing, not only
  at its ends.
- Shaping the swing: `arc = "front"` on a key sends the hand and blade round in front of the
  body into it, `long` the other way round; `via` names a point the hand passes half way. `grip = <deg>`
  sets the angle the blade leaves the fist at, off the forearm. `right_knee` and
  `left_knee` aim a lunge's knees (the back knee down and in), which keeps the hips inside their
  range. `arms = "chest"` writes the hands as seen from the chest, so a deeper drop or turn
  carries them along. Keys copied from capture every frame or two play as written; set
  `[feel] leads = false` for sparser copies.

## Weight and strength

For a heavy weapon, a tired or small fighter or a robot's burden, add `[physics]` and
`[weapon] mass` (docs/motion-file.md) rather than faking the lag in the poses. Write the poses as
the motion intends; the simulation takes away what the body cannot do.

For a body that reads as having mass without giving up anime timing, add `[feel] track = 1`
(docs/motion-file.md): the trunk, head and a free arm lag, overshoot and settle as jointed masses
on springs, the knees give under each blow and come back up, while the feet, the hands on the
weapon, every hit and every held pose stay exactly as compiled. Write the poses as before; compare the clip with `track = 0` at the same
frames. If it reads floaty or mushy, lower it or stiffen a part in `[track]`.

For keys copied from capture or another clip every frame, where the feel above has little to
work with, `[feel] cartoon = 1` pushes every change of pose further from the frames alone (the
cartoon animation filter): a small wind-back before each move and a pass beyond its end that
settles. A pose held still for a few frames and then thrown somewhere creeps back against the throw as
it is held (溜め), most just before it goes. The planted feet, each hit and the clip's ends stay as written, and the push backs off
frame by frame where an arm would overreach, the blade be turned, a joint pass its range or the
handle sink into the trunk. Film it on the character (`tametsume film`) beside `cartoon = 0`.

## The face

`[[face]]` keys sit beside `[[keys]]`, on the same clock, and write an expression onto the
motion. A key is the whole face from its `t` on (anything unnamed is off), reached over `over`
seconds before it (0.08).

```toml
[[face]]
t = 0.18
set = { angry = 0.7 }
[[face]]
t = 0.31          # the hit: mouth open on the shout
over = 0.05
set = { angry = 1.0, aa = 0.8 }
[[face]]
t = 0.8
```

Names are the VRM presets (`happy angry sad relaxed surprised aa ih ou ee oh blink blinkLeft
blinkRight lookUp lookDown lookLeft lookRight`) or the model's own blend shapes, which on a
VRoid model move one part at a time (`Fcl_BRW_Angry`, `Fcl_EYE_Spread`, `Fcl_MTH_Small`, ...).
The sheet cannot show a face; check it on the character.

## Reading the report

| code | what to change |
|---|---|
| `blade_hits_body` | move the hand away from the body part named, or tilt `blade` away |
| `handle_in_body` | the butt of the handle is buried in the trunk or a leg. Hold that hand further out, or swing `blade` round so the handle passes beside the body |
| `blade_through_hand` | the blade goes through the free hand. Move `left_hand` off the path, or set `two_handed = true` if it is meant to hold on |
| `out_of_reach` | add the printed vector to that hand or foot, or move the hips |
| `blade_off` | the blade is held a few degrees off what you wrote. Matters when the point must touch something; otherwise leave it |
| `loop_seam` | the ends of a loop differ. Key the same pose at both ends |
| `limb_pop` | one joint jumps for a single frame among still ones, or flips out for one frame and straight back: the limb found another solution. The message names the joint's own levers: for an arm, turn that elbow hint about 20 degrees or move the hand; for a knee or hip, aim that knee hint, move the foot or the hips (an elbow hint does nothing for a leg), and the `try` beside it was tested on a copy. In the first frames after `after`, the cause is where the previous motion left the limb: move its `cancel` or turn its hint. Very visible in a slow or held pose |
| `weapon_in_floor` | the weapon goes under the ground. Raise the hand or turn `blade` up; weapons keep their size on a small body |
| `too_heavy` | only with `[physics]`: the body cannot carry the weapon through the motion. Give the blow more time and a wider wind-up, lighten the load, or raise `strength`. If the heaviness is the point, keep it and check the hit frame still reads |
| `blade_adjusted` | no arm can hold that `blade` there, so it was turned. Look at the direction printed: author it, or move the hand and elbow. A blade pointing below a level forearm is the usual cause |
| `left_hand_adjusted` | the second hand cannot wrap the haft. The message says where the haft is from the chest (cm to the side, cm in front) and where the blade points: bring `right_hand` toward the middle and out in front, point `blade` less across the body, or let go |
| `edge_trails` | the edge does not lead through the swing or the fast follow-through: the flat or the back cuts the air. The message names the cause. "The follow pose sends the blade back the way it came": the follow or zanshin pose points the blade back where it came from, so it rebounds off the hit; carry it on in the cut's direction and return only once slow (under 8 m/s). "The blade still faces the wind-up when the hand bursts": add a pass-through key that turns it first. No elbow hint can fix either: no wrist rolls an edge round in one frame. `look file.toml <frames> --edge` draws edge and travel |
| `flat_cut` | the blade slaps with its side or back. The edge faces where the knuckles do: let the elbow trail the swing, or change the path the hand and `blade` take through the hit. Backhand cuts with both hands are the hardest |
| `arm_in_body` | a forearm or hand passes through the head or trunk, usually while the hands cross the body. Aim that elbow hint outward, or move the hand further in front |
| `arms_cross` | the forearms pass through each other, usually with both hands carried across the body. Point the elbow hints apart, or carry the hands less far to that side |
| `raised_elbow` | an elbow above the shoulder over a low hand, judged against the chest and, outside the swing and the hit, against the ground too (a trunk pitched into a lunge hides it from the chest). Aim the elbow hint more downward, or raise the hand |
| `blink_swing` | the weapon jumps round between two frames and the arc is lost. Start the swing earlier so it takes more frames; keep the hit time |
| `hand_off_haft` | the second hand is not touching the weapon. Keep the right hand near the middle of the body and close enough for the left arm, or set `two_handed = false` there |
| `wrist_snap` | the hand whips round in one frame: spread the change over more time, or turn `blade` less between the two keys |
| `hand_jump` | a hand crosses most of an arm's length in one frame, which no professional clip does. Give the two keys more time or put the hand positions closer; changing the ease alone rarely cures it. Usually clears the `limb_snap` beside it |
| `limb_snap` | a shoulder, elbow, hip, knee or the head jumps further in one frame than any professional clip does. Give the change more frames, move less between the two keys, or replace `snap`, which puts over half the motion into the first frame of a short move. If the message says the arm rolls over, start with the elbow hint or `blade`, not the timing. If it says the weapon passes vertical, add a key between with `blade` tipped out to one side |
| `grip_inverted` | the handle's butt leaves the fist by the thumb (or, with `reversed`, under the little finger), or sticks out ahead of the forearm: the weapon is held end for end. If `length` and `handle` were swapped to carry the blade trailing, put them back and set `[weapon] reversed = true`; otherwise turn `blade` so the point leaves by the thumb, or check `[weapon] tilt` |
| `wrist_bent` | turn `blade` more across the forearm, or move the elbow |
| `foot_slide` | keep planted feet at the same position, or lift them while they move. A pitched foot whose toes still touch the floor counts as planted. The report's `foot_slide_worst` gives the one frame a foot moved most (cm, when): one skid shows where many small creeps do not |
| `weak_impact` | ease into the hit with `in`; a fast wind-up should not outrun the strike. For a punch with the free hand or a kick, name what lands it with `strike` on the hit key, or the weapon is timed instead |
| `joint_limit` | a body cannot do this; change `blade`, the hand position or the foot turn named, and do not ship it |
| `blade_hidden` | change `blade`: from above, "out to the side and up" points straight at the viewer |
| `small_silhouette` | extend arm and blade sideways at the follow-through, open the free arm |
| `stiff_hit` | drop the hips, widen the stance or step |
| `small_hit` | (hint) the hit leans under 16 degrees and drops the pelvis under 0.26 of the leg: on the game's character it reads as a few joints moving. Sink the hips, lean the trunk into the blow and step longer, the hands moving with the hips. A `try` beside it gives the deepest sink tested on a copy that brings nothing new (the hips, the front foot and the weapon hand together); film it (`tametsume film`) before and after |
| `seam_gap` | the first pose does not match the previous attack's cancel pose |
| `trunk_against` | the chest and hips turn the opposite way to the blade at the hit, taking force out of the blow. Twist them against the blow in the wind-up and with it into the hit |
| `arms_only` | the trunk adds under 10% of the hand's speed (`chain.trunk_share`; the mocap cuts 0.37 to 0.67, every accepted blow 0.18 or more). Not judged under `[float]`, where the body turns back against the blow. Put more `chest_turn` and `hips_turn` between the wind-up and the hit, and step in |
| `chain_reversed` | the hips or chest are still speeding up after the weapon has peaked. Move hip and chest turn out of the follow-through pose into the stretch before the hit |
| `missed_target` | the blow aimed with `at` cannot reach its spot from this pose, so the key was left as written. Step in or move `hips` toward the spot (the message gives the distance from the pelvis), or point the arm or leg more straight at it. A `try` beside it gives a step that lands it: the hips carried toward the spot with the front foot (the standing foot for a kick) |
| `aim_strain` | a wrist or limb that snaps or pops around a hit aimed with `at`, which the aim caused (a slapping edge, a trailing edge or an off grip at the hit keeps its own warning: those are faults wherever the blow lands): the message says how far it turned the blade and moved the hand, and the original warning. The keys around the hit were written for the blow as written: turn or move the key before it toward the aimed hit, give the swing more frames, or move `at` toward where the blow lands as written. A `try` beside it has been tested |
| `try` | a hint beside a warning: the change the tool tried on a copy that cleared that warning and brought no new one, as the line to write and the pose to write it in. Write it, compile and look: it fixes the numbers, not necessarily the picture |
| `whole_body` | the trunk carries too much or too little of the blow, or turns after the weapon. The tool tried changes on a copy and prints the values that worked (`pose`: field [now] -> [try]); write those, compile and look. If nothing worked it says what to move by hand: usually the wind-up hand further back against the chest and the follow-through's chest turn carried on less |
| `wrist_edge` | the edge leads only because the wrist is cranked round (`chain.edge_deg` second number large). Turn `blade` toward where the forearm already faces, or aim `right_elbow` so the forearm faces the travel |
| `muzzle_off` | at a pistol's hit the barrel points away from where the shot goes: where `blade` aims, or `[weapon] fires` for a game that fires along a fixed direction. Move the hand or elbow until the aim can be held, or make `blade` that direction; the report's `shots` gives the muzzle and barrel for the game to fire from |
| `turn_unwinds` | a `spin`, `flip` or `tumble` keyed past 270 is missing from a later pose, so the body winds back. Write the final value in every later pose |
| `no_tame` | under `tsume` the body never stops before a blow: it creeps from one wind-up pose into a deeper one. Key the gathered pose and hold it (`hold`, or the same pose keyed twice) for at least 3 frames, then release |
| `stiff_spine` | under `tsume` the spine stays straight: the trunk may tilt from the hips, but it reads as a post. Coil `chest_turn` (pitch and roll) 30 degrees or more away from the target in the gather and through the other way at the hit. Trunk changes move the shoulders, so re-check `out_of_reach` and the elbow hints after |
| `upright_trunk` | under `tsume` the trunk stays within 20 degrees of upright gathered and at the hit, which reads as standing. Pitch `hips_turn` and `chest_turn` forward into the blow or back into the gather |
| `end_gap` | the last frame is not where the motion named in `then` begins. Key that motion's first pose last; if it already is, the arm or blade still differs: check the elbow hint and `blade` of that key |
| `blade_tucked` | 15 cm or more of the blade or handle lies in the pocket the arms close over the trunk (beside the ribs, under the armpit, along the flank), for 2 frames or at a hit. A game owner rejected a parry for exactly this although every other check passed. Hold `right_hand` out from the body or turn `blade` away from it. Only a sheath draw keys `tuck_ok = true` |
| `grip_off` | in one phase of the cut (named first: `impact: the wrist bent 57 degrees ulnar, 2 past ...`) the blade leaves the fist at an angle to the forearm, or with a wrist bend, outside that phase's band, for 3 frames or at a hit. Turn `blade` more across the forearm or move `right_elbow`; a motion held another way on purpose says so in `[checks.grip.<phase>]` |
| `blade_close` | the blade passes within 3 cm of the head, trunk or a leg without touching it: move `right_hand` away or turn `blade` off the body there. A cut that is meant to graze past the body (a sheathe) can keep it |
| `late_hit` | (parry) the hit lands after the kind's `hit_by_s` (0.17 s, the latest game parry windows open): move the hit key earlier |
| `no_rebound` | (a blow keyed with `brace`) the weapon hand barely moves from the compress to the rebound: the blow is met and never thrown back. Drive the hips and chest up and through into the `rebound` key, the hands after them |
| `loop_length` | (hint, idle) the loop is shorter than 1.5 s (reads as panting) or longer than 8 |
| `swing_scoop` | (a warning in `katana_cut` and the kinds built on it, a hint elsewhere) the tip travels more than 45 degrees upward through the hit, so the cut reads as a scoop; mocap cuts cross between 31 down and 33 up. Bring the blade in level or from above, or write `plane = "diagonal_up"` on the hit key if a rising cut is meant |
| `name_clash` | (record) one clip name was played from two different files: a check of one says nothing of the other. Give each its own name, or rebuild what the game loads |
| `sole_in_floor` | (record) the shoe, as the game skinned it, sinks into the floor for 2 ticks or more (15 mm; a single dip is a hint). `record.at_issues` names the clip on screen and how long after the one before: a blend between two stances is the usual cause. Raise that foot or the hips there, or shorten the blend |
| `sole_slide` | (record) one point of the sole stays on the floor and moves along it: the game moved the node while the clip planted the foot, or a blend dragged it. Plant it, lift it, or move the node only while the foot is up |
| `hand_off_prop` | (record) a hand the game said holds (`rec.hold`) is off the prop as drawn, for 3 ticks or more. `record.hands` gives each hand's state and distance tick by tick. If the clip lets go there on purpose, the game should say so (`rec.release`); otherwise keep the hand on the haft through that stretch of the clip, or the blend that pulls it off |
| `late_regrip` | (record) a hand told to take hold again reaches the prop later than allowed (`rec.hold(hand, seconds)`). Bring the regrip earlier in the clip, or give it longer |
| `play_seam` | (play) where the game jumps back in a loop, a part moves more than 3 cm and twice its own largest step, or a joint turns more than 10 degrees and twice its own. Loop where the two ends already meet, or make the frame jumped back to the pose the loop ends on |
| `path_reversed` | (compare) the head, a hand or a foot moves the opposite way in the second clip for two frames: a key lost or reordered in export or import. Compare that bone's keys there |
| `path_off` | (compare) the second clip leaves the first one's path by more than 5 cm for three frames: what was played is not what was written |
| `strand_fold` | (record) a hair strand bends over at a joint (past 120 degrees, 60 past its bend at rest) after the springs: a tip flipping like a fan when the body starts or stops. Spread the spring's weight over the strands beside it and lower its pull on the tip; the sheet `<clip>.strands.png` shows the ticks round it |
| `strand_stretch` | (record) a segment of a strand longer than at rest by over 20% and 5 mm for two ticks: a spring or the skin pulls the strand apart |
| `strands_swap` | (record, hint) two neighbouring strand tips lie the other way round from at rest for two ticks: they cross over. Overlap their springs' reach so neighbours move together |
| `xray_without_wall` | (xray) with nothing in front, the see-through pass draws on the character: mask the pass by the parts that hide it, outlines and two-sided cloth included |
| `xray_gap` | (xray) behind the wall the pass leaves a part undrawn: put its material in the pass, or list it `excluded` if that is meant |
| `xray_excess` | (xray) behind the wall the pass draws past the silhouette by more than 2% of it: an outline or an effect's own mask spreads it |
| `xray_probe_failed` | (xray, error) behind the wall the pass draws nothing: it is off or the wall is missing, and the shot judged nothing |
| `xray_clock` | (xray, hint) the shot's bones and skin are of different ticks, so it is held and not judged: take the shot after both are updated |
| `effect_stale` | (record) an effect's age stands still for 3 ticks while the game runs: it is drawn frozen. Advance its clock each tick, or send `stop` where the freeze is meant |
| `eye_open_when_closed` | (face) an expression meant to shut the eyes leaves a patch of white or iris between the lids: move the closing shape with the eye, or close it further |
| `teeth_leak` | (face) teeth drawn more than 2 px from the mouth: through the lip or on the cheek at that angle |
| `face_hole` | (face) the background shows through the face: a gap between the lips or lids opening onto nothing |
| `brow_broken` | (face, hint) a brow drawn in pieces with skin between: too thin, it reads as a dotted line. Hair between the pieces is not counted |
| `off_camera` | (record) the recorded camera sees under half her joints for three ticks: a picture of where she is not. Update the camera after moving her, or send `offscreen` where she leaves on purpose |
| `prop_left_behind` | (record) the body is put somewhere in one tick and a named thing stays where it was: a top-level node the move skipped. Move it with her, or send `detach:<name>` |
| `ghost_off` | (record, hint) an afterimage appears with a hand or the prop over 5 cm from where the body's was when the body showed the same moment of the clip: it was not made from what the body showed, or not placed where the body was. `record.ghosts` gives each one's delay and distances |
| `teleport_unmarked` | (record, hint) the character was put over a metre away in one tick and the game sent no `teleport`: the soles, the swing and every world path take the jump for motion. Send `event("teleport")` in that tick if it was on purpose |
| `open_grip` | (record, hint) a hand on the prop with its fingers open: it touches the haft without holding it. Close the fingers there, or let go |

## Measuring against footage

To make a run, a dash or a blow look like a piece of reference footage, measure it instead of eyeballing it.
`python crates/tametsume/tools/footage.py match <video | pngs> <clip.json> <skel.json>` reads both from the side
frame by frame (trunk lean, head, front and rear thigh and knee, arms, hip height), aligns one step of each and gives
an RMS and a score a feature, 100 the same; `--out dir` draws the curves. Fix the lowest feature first.
`footage.py extract` turns footage into a tametsume-clip-1 for a skeleton (trunk and legs good, arms rough): use it as
the target to measure your own motion against, or to read numbers off (lean, stride, timing). A clip taken from someone
else's game is their animation: study it, don't ship it. Needs mediapipe and its pose model (the tool's docstring).
`python crates/tametsume/tools/mocap.py <file.bvh | .amc | glb:file|action> <skel.json> <out.clip.json>` retargets motion
capture (BVH, CMU ASF/AMC, a Mixamo / Rigify / UE-mannequin .glb action) onto a VRM skeleton as a tametsume-clip-1: picks
the steadiest stretch at speed and loops it in place, or takes from=/to= frames (a jump). Captured arms often come out stiff
or wide: check every frame. If a torso comes out yawed or pitched, try trunk=frame:<n> (options in its docstring).

## Judging what the game showed

A clip that passes alone can still fail in play: cut in by input, cross-faded, layered, carried
by the node, or imported at another rate. Record the game with `godot/tametsume_record.gd` and
judge the record: `tametsume record.clip.json`. Each warning comes with what was on screen
(`record.at_issues`); compare it with the same clip judged alone before blaming the clip. Give the
recorder the held prop and say when each hand holds and lets go (`rec.prop`, `rec.hold`,
`rec.release`): the record then follows the hands on the prop as drawn, through blends and
cancels, not as the clip meant them. `record.support` says which feet carry the body tick by tick (both, left,
right, none, and whether the game called it air), and each entry of `record.at_issues` which
carried at that moment: a normal change of support foot is not a fault, a warning in a tick
where neither carries and the game did not say air usually is. Name the effects and other
things that move (`rec.node`) and the face (`rec.face`): each warning then says where they were
and which expression was on, and a shield or a face that jumps in one tick shows in
`record.nodes` and `record.face`. Name the hair strands too (`rec.strand("side_l", ["Hair1_01",
...], "left")`, before the first capture): each is recorded after the springs with the bone it
hangs from, and `record.strands` gives, in the head's frame against the strand's own shape at
rest (`rec.strand_rest`, the first tick by default), the tip's distance from rest, its largest
move and jolt in one tick, the most a segment stretched, the bends at rest, and each strand's
nearest neighbour with their closest approach; it names the strands checked and the bones
missing. A tip curled from the start is its rest, not a fold. `out/<clip>.strands.png` draws the
strands round the worst moment tick by tick, from behind and the side in the head's frame and
from the side in the world. The distances are for comparing one fix with another, not limits. Where the ground is not the floor (a kerb, a step, a slope), tell the
recorder its height under her each tick it changes (`rec.ground(0.15)`): the soles, the support
feet and every check of the feet are then judged against it, never against her own height in a
jump. `record.contacts` lists, per foot, every stretch it carries weight: its ticks, how often the
lowest point of the sole changed (heel to ball), how far one point moved on the floor (all of it,
and only the steps over the slide step), how far the toe went, where the body went and turned,
heel or ball by tick, and `pivot` when the toe swept round a point that stayed put. Every
stretch of `sole_slide` is its own warning, so a fix of one is not taken for a fix of all. Give
the recorder the player's camera (`rec.camera(cam)`): `record.camera` gives, tick by tick, the
share of her joints in the picture, where the camera cut and where the body was put somewhere in
one tick; `off_camera` warns when the camera loses her for three ticks (send `offscreen` where she
leaves on purpose), and `prop_left_behind` when the body is put somewhere and a named thing
(`rec.node`) stays where it was (send `detach:<name>` if it stays on purpose). Every judged record also draws `out/<clip>.timeline.png`, the record on one clock: what the
game asked for, which clip was drawn and where in it, each event by name (`HIT` and `STOP` drawn
down through the curves), where the whole pose stood still (under 3 mm a tick) inside a stop and
outside one, and the speed of the pelvis, chest, head and each hand with its peak.
`record.timeline` gives the same in numbers. A still stretch with no stop over it is a freeze the
game did not mean; a peak after the stop began is a pose still moving in the freeze.
Afterimages, or any copy playing her clips with a delay, are named with
`rec.ghost("echo1", player, skeleton, prop)`: `record.ghosts` lays each shown stretch against the
body tick that showed the same moment of the same clip (the delay in ticks, how far the hands and
prop were at the start and at most), the timeline draws each as its own lane, and a copy that
does not match the body is the hint `ghost_off`. They are compared as drawn, before any teleport
is laid back.
A blink or a cut that puts her beside the next foe is `event("teleport")` in that tick:
the record lays everything after it (root, soles, prop, named things, strands, camera) back onto
the stretch before it, so the jump is not taken for a slide or a swing while the body's own pose
is judged as drawn; `record.teleports` lists each with how far and how much she turned, and a
named thing the game did not move with her is then left behind. Godot
imports a `.glb`'s animations at 30 fps unless told 60 (`[importer_defaults] scene={"animation/fps": 60}`),
which halves every burst; the recorder warns when it sees that.

A see-through pass (the silhouette a game draws of a character behind a wall) depends on the
game's materials, outlines and draw order, which no sheet here has. `godot/tametsume_xray.gd`
takes, at one tick from the game's camera, the frame with the pass on and off and an ID picture
with each part (body, clothing, props, outlines) in a flat colour, without a wall and with walls at
the distances asked for; `tametsume xray probe.json` judges them by the pass's own pixels (where
on and off differ), never by its colour: `xray_without_wall` where it draws with nothing in front,
`xray_gap` where a part behind the wall is not drawn, `xray_excess` where it spreads past the
silhouette, `xray_probe_failed` when behind the wall it draws nothing at all (the pass off or the
wall missing: the shot judged nothing). Parts left out on purpose are `excluded`; blended pixels
are reported apart (`faint_px`); a shot whose bones and skin are of different ticks is held.
Effects that age (`rec.age(name, seconds)` each tick) are listed in `record.effects`, and one
whose age stands still while the game runs is `effect_stale`.

The face as drawn (an eye that does not close, a brow in dashes, teeth through the lip) is
not in the bones either. `godot/tametsume_face.gd` renders, per expression and per angle round
the head bone (0, 28, -42, 72, 90, -90 ...), the frame as drawn and an ID picture of its parts by
material name (skin, sclera, iris, brow, mouth, teeth, hair), with the hair shown and hidden.
`tametsume face face.json` lays each part's edge over the frame (`<probe>.face.png`) and gives
each part's pixels and brightest patch, the brow pieces, and from the side the profile's front
edge with brow, glabella, nose tip, lips and chin; it warns `eye_open_when_closed`, `teeth_leak`,
`face_hole` and hints `brow_broken`. A wink or a fringe over one eye is `covered`. The profile
numbers are for comparing with the art, not limits.

Every report has `coverage`: the checks switched off, by whom (the kind or the motion's own
`[checks]`) and why (write the reason in `[checks.basis] off = "..."`), the checks that ran over
only part of the clip (frames in the air, a float, a loop), and what no check of one clip sees.
A report with no issues has judged only what `coverage` does not list. Before the game exists,
play the clip as it will: `tametsume play idle.toml --loop 0.3:0.75 --for 2.4 [--range a:b]
[--rate r] [--in-place]` plays the part of the take the game has, loops the part it loops, for as
long as the state lasts, tick by tick, and warns `play_seam` where a jump back moves a part more
than 3 cm and twice its own largest step; `out/<name>.play.png` draws the ticks either side of the
worst. With the game's record, `tametsume compare source.clip.json record.clip.json [--offset s]`
puts the two on one clock and traces the head, hands and feet round the pelvis: `path_reversed`
where one goes the opposite way (a key lost in export or import), `path_off` where it leaves the
source's path by over 5 cm for three frames. Fewer keys on the same path is not a warning.

## Finishing

Passing the checks means nothing is broken, not that it looks good. `silhouette_m2` in
particular is easy to raise by splaying limbs; never tune a pose to a number. Have someone who
does not know which clip is yours compare it with the motion it replaces.

Then film it on the game's own character (`tametsume film my_move.toml --model character.glb`)
and look at the hit and the frames before it. The mannequin hides how little a pose moves: on
a real body a wind-up that only raises the arms, a hit where the trunk stays upright over a
short step, or a stretch of keys copied every frame that holds still and then jumps, all read as
a few joints twitching. Push the key poses, not the feel: sink the gather and the hit (`crouch`,
`hips` lower), lean the trunk into the blow, step longer, and move the hands with the hips so
the arms keep their shape; let `--fix` turn the blade where the new reach needs it. On shipped
cuts that read well the hit leans 16 to 50 degrees, drops the pelvis 0.26 to 0.42 of the leg and
stands the feet 0.8 to 1.1 of the hips' height apart; a grounded hit that does neither of the first two is the `small_hit` hint. A pose arched back on purpose (a rising
cut's reverse C) leans little and reads big: judge it on the film, not the number. For keys
copied every frame, `[feel] cartoon = 1` puts back the wind-back, the overshoot and the gather
in the holds; it does not make a small pose large.

`tametsume other.clip.json` runs the joint-limit check and the whole report on any clip in this
format (`--length` and `--handle` say what it holds if the file does not), which is how to test a
new check against motion made by professionals before believing it. A clip.json this tool wrote keeps
whether the motion winds up, floats, and which frames are in the air, so a clip judged again is
judged as it was compiled; for a file that does not say (older ones, other tools), the output's
`assumed` lists what was taken instead (a wind-up, the floor, no float, no tsume). `ual:sword_a`, `ual:sword_b`
and `ual:sword_c` name three built-in CC0 mocap sword cuts.

To start from capture rather than a blank file, `tametsume keys capture.bvh --kind punch` (or a
`clip.json`) writes `out/<name>.keys.toml`: a key on each extreme, where the body strays more
than 2 cm (`--within`) from a straight path, every pose in plain fields. `--range a:b` keeps one
stretch; `--strike right_hand` (or `left_hand`, `right_foot`, `left_foot`) finds that part's
fastest blow (`--blows n` for more), keys it as the hit where it lands, eased `in`, and holds the
gathered pose before it `--hold` seconds (0.1) under `tsume`, so the capture's blow bursts out of
stillness. Push the gathered and hit poses further and compile as usual. `foot_turn` has no
roll: a foot the capture rolls onto its edge or pivots on its ball is written flat, and a
kick's ankle can then pass its range (`joint_limit`). The file sets `[feel] step_lift = 0`: a foot
that moves between keys is not lifted on the way, since the keys already say where it is.
A clip that holds a weapon is written with its `[weapon]` (kind, length, handle and the mount:
`tilt`, `lean`, `gap`) and, on each key, `blade`, `grip` and whether the left hand is on the haft;
the hands that hold nothing get their `wrist`. Positions are in the body the clip was made for,
so the file says how tall its pelvis stood (`authored_hips`) and another `--skeleton` is fitted to
it. clip.json now records the mount too; an older file without it, or with a profile an older
build wrote, is read with this build's defaults and its `assumed` says so. A file that gives
`grip` (the point in the hand's own frame) is read by it: the mount's `tilt` and `lean` come from
it when `weapon` does not say them, and the blade is the one the hand carries, whatever `check`
says (a game's exporter may write `check` once and leave it). How the held hand rolls about the
blade is not written: the solver lays the fingers along the forearm, so a game whose wrist bends
another way comes back with the hand turned about the haft.

`tametsume look <motion.toml | clip.json> <frame>...` draws those frames for judging a grip or a
tuck by eye: the game camera, then the weapon hand up close from the front and from her right,
each frame captioned `HIT`, `TUCK` or `GRIP` where those apply.

## Dry run

A check is worth something only if it fires on the defects people actually see. `tametsume
dryrun` tests that. It takes good motions, seeds one known defect into a copy of each in memory,
compiles the copy and reports whether the report named it.

```
tametsume dryrun motions/katana motions/anime/attack --out out/dryrun [--defect edge_off_travel]... [--kind katana_cut]
```

- Each motion is judged by its own `kind` unless `--kind` or `--profile` says otherwise.
- `dryrun.json` holds every case. `dryrun.md` holds the matrix (defect × motion), the gaps and the
  warnings on the good corpus.
- Each case that was not caught gets `gaps/<motion>__<defect>.png`. The top half is the good
  motion and the bottom half the seeded one, at the frame the defect was put in, seen from the
  game camera, three-quarter and side.

The outcomes:

- `caught`: an expected code is new as a warning or an error.
- `hint`: an expected code is new, but only as a hint.
- `other`: some other warning is new. The author is told something is wrong, but not what.
- **MISSED**: nothing new above a hint.
- `n/s`: the seed did not produce the defect on that motion, so the case proves nothing. Each
  seed measures its own defect (edge angle, wrist deviation, held frames, trunk share, slide).

Each case also gives `visible_pct`, the share of the game view that changed. A defect that
changes a lot of pixels and is still missed matters most.

Before you trust a new check, or a change to a profile:

1. Run the dry run on the shipped motions. Every case that was `caught` must stay caught.
2. The good corpus (the shipped clips and `ual:sword_a/b/c`) must keep zero false warnings.
   A warning on a good motion that is not on the `KNOWN_DEFECTS` ledger in
   `crates/tametsume/src/dryrun.rs` is a fault of the tool.
3. A defect someone has seen in a clip becomes a new entry in `DEFECTS` before it becomes a
   check. A missed defect goes on the gaps list with its picture, not straight into a new
   threshold.

The assembly checks have their own dry run. It builds a character with a katana and
accessories, then seeds a scabbard through the thigh, cloth sunk under the skin, a sleeve left
behind when the arms drop, the weapon's frame arrows left in the model, and a duplicate blade:

```
DRYRUN_OUT=out/parts cargo test --release -p tametsume-parts --test dryrun -- --ignored --nocapture
```

Measurements and a mannequin are not the final check. Play the clip on the real character,
next to the motion it replaces, at the same moments, and say honestly which ones are better.
