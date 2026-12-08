# Roadmap

## Next

Toward one command from request to game asset:

- Import a game's idle pose and weapon mounting into the motion file automatically
- Render the clip on the real character beside the motion it replaces
- Scaffold a new motion from a template (strike, guard, aerial, shot)

Judging (the weakest part today):

- Joint limits: checked against a library of professional clips (Quaternius' CC0 animation packs; 81 of 112 pass; the rest are rolls and
  dashes slightly past range). Forearm and wrist are now held in range by the solver; shoulder,
  hip and neck can still be authored out of it, and the report only says so
- Joint speed: `wrist_snap`, `limb_snap` and `hand_jump` report motion further in a frame than any
  professional clip tried. Most motions made so far break them: hands cross up to 1.3 arm lengths
  in a frame against a reference maximum of 0.7. The cause is mostly keys that are too far apart
  in too little time; a gentler `snap` curve removes only about one case in eight. Some shoulder
  jumps are the solver switching how the arm is rolled; a price on that in the solver traded them
  for joint-limit and blade-clipping cases and was left out. So was easing the elbow over the first
  frames after a cancel: it moved the jump into the wrist on other motions. The report now says that
  such a pop is fixed in the motion cancelled out of. Open: re-time
  the shipped examples and compare them in motion, which still frames cannot do
- Arms through the body: `arm_in_body` reports a forearm or hand deep inside the head or trunk
  (no professional clip tried breaks it). Only the core of each part counts, so shallow
  overlaps pass. `arms_cross` reports forearms through each other; the two diagonal katana examples
  still do, because the poses that cleared it looked worse to blind reviewers. Arm through leg is
  not checked (professional landings overlap them by 6 cm)
- Weapon handling: the edge now leads most cuts and `flat_cut` reports the rest (professional
  sword clips are 6 to 13 degrees off; two-handed backhands are still 80 or more, so the
  shipped `slash_b` was redesigned as a rising cut instead). The second
  palm now stays on the haft (`hand_off_haft` reports where it cannot), though its fingers
  may lie at an angle across it. The grip point now follows the size of the hand.
  Open: games that mount a staff or pistol elsewhere in the hand than a fist does
- Elbows: `raised_elbow` reports chicken wings (no professional clip tried has one). Elbows
  here still ride higher than professional ones on average; that comes mostly from the hints
- The hit frame: a hit key now lands on a whole frame with the blade no longer trailing, and
  `blade_adjusted` reports a blade the arm cannot hold on that one frame. Until then the shipped
  examples froze with the blade still raised, 40 degrees or more short of the authored blow
- Pops and the floor: `limb_pop` reports a joint jumping one frame among still ones (6 of 112
  professional clips have one at 30 fps; most motions made here do, often at a knee on the hit),
  `weapon_in_floor` a weapon under the ground. `loop = true` closes cycles, and the elbow no
  longer twitches when the arm search steps 5 degrees. A foot stamping down is not counted.
  Open: a combo takes over on the previous arm solution and may roll to a better one a frame
  later (the shipped finisher's left shoulder, 28 degrees), props resting on
  a point, real prop shapes
- Timing: `blink_swing` reports a weapon turning over 70 degrees in a frame (reference sword
  attacks stay under 68). Measured but not judged: their swings run about 300 degrees over 6 to
  16 frames, ours 150 to 220 over 4 to 6. Dead holds turned out not to be a problem

Motion quality:

1. Smear frames: stretch weapon and arm on the fastest frames (clip data, not shaders)
2. Preview: game-style quarter camera, onion skin, weapon path line
3. Checks: centre of mass over the support foot, silhouette readability
4. Read an existing animation back as key poses, to edit instead of starting over
5. Try the `.vrma` output in UniVRM / three-vrm players (so far checked as glTF in Godot only)

## Done

- `.vrma` (VRM Animation) written beside every clip
- Key-pose compiler, follow-through, checks, preview, Godot playback
- Adjustable weight, anime timing by default
- Combos (`after` / `cancel`), hit-stop data, limited animation, exaggeration, moving holds
- Weapon kinds, whole-body spin, fitting to any body size, reach corrections in reports
- 52 joints: named hand shapes, collarbones that follow the arms, spine wave, toes
