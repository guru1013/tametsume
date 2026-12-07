# Roadmap

## Next

Toward one command from request to game asset:

- Import a game's idle pose and weapon mounting into the motion file automatically
- Render the clip on the real character beside the motion it replaces
- Scaffold a new motion from a template (strike, guard, aerial, shot)

Judging (the weakest part today):

- Joint limits: checked against a library of professional clips (81 of 112 pass; the rest are rolls and
  dashes slightly past range). Forearm and wrist are now held in range by the solver; shoulder,
  hip and neck can still be authored out of it, and the report only says so
- Joint speed: `wrist_snap` and `limb_snap` report joints that jump further in a frame than any
  professional clip tried. The shipped examples and most motions made so far break it, shoulders
  worst (89 degrees against a reference maximum of 48). Much of it is the `snap` curve, which
  covers 59% of a five-frame move in its first frame. Open: a curve that is still sudden
  without teleporting, judged by eye against the present one
- Weapon handling: the edge now leads most cuts and `flat_cut` reports the rest (professional
  sword clips are 6 to 13 degrees off; two-handed backhands here are still 80 or more, the
  shipped `slash_b` among them). The second
  palm now stays on the haft (`hand_off_haft` reports where it cannot), though its fingers
  may lie at an angle across it. The grip point now follows the size of the hand.
  Open: games that mount a staff or pistol elsewhere in the hand than a fist does
- Elbows: `raised_elbow` reports chicken wings (no professional clip tried has one). Elbows
  here still ride higher than professional ones on average; that comes mostly from the hints
- Timing: `blink_swing` reports a weapon turning over 70 degrees in a frame (reference sword
  attacks stay under 68). Measured but not judged: their swings run about 300 degrees over 6 to
  16 frames, ours 150 to 220 over 4 to 6. Dead holds turned out not to be a problem

Motion quality:

1. Smear frames: stretch weapon and arm on the fastest frames (clip data, not shaders)
2. Preview: game-style quarter camera, onion skin, weapon path line
3. Checks: centre of mass over the support foot, silhouette readability, arm through torso
4. Read an existing animation back as key poses, to edit instead of starting over
5. Export to glTF / VRMA

## Done

- Key-pose compiler, follow-through, checks, preview, Godot playback
- Adjustable weight, anime timing by default
- Combos (`after` / `cancel`), hit-stop data, limited animation, exaggeration, moving holds
- Weapon kinds, whole-body spin, fitting to any body size, reach corrections in reports
- 52 joints: named hand shapes, collarbones that follow the arms, spine wave, toes
